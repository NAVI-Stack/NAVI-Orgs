//! Processes the app didn't start (design B2.14): exit watching and, only after the user answered
//! Yes in the close prompt, stopping a found database or a found server.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

use crate::exec::EventSink;
use crate::flow::{Event, FoundDb};
use crate::{console_interrupt, job, logger, proc};

/// Time given to `pg_ctl.exe` itself.
pub const PG_CTL_TIMEOUT_SECS: u64 = 10;
/// Wait for the postmaster to exit after `-m fast`.
pub const FOUND_DB_FAST_WAIT_SECS: u64 = 60;
/// Wait for the postmaster to exit after `-m immediate`.
pub const FOUND_DB_IMMEDIATE_WAIT_SECS: u64 = 10;
/// Worst case for stopping a found database: (10 + 60) + (10 + 10) = 90 s (R3-9).
pub const FOUND_DB_STOP_BOUND: Duration = Duration::from_secs(
    PG_CTL_TIMEOUT_SECS + FOUND_DB_FAST_WAIT_SECS + PG_CTL_TIMEOUT_SECS + FOUND_DB_IMMEDIATE_WAIT_SECS,
);

/// Wait for the Ctrl+C helper (D4-A).
pub const FOUND_SERVER_HELPER_WAIT_SECS: u64 = 5;
/// Wait for the found server to exit after Ctrl+C.
pub const FOUND_SERVER_GRACEFUL_SECS: u64 = 90;
/// Wait for the found server to exit after the forced stop.
pub const FOUND_SERVER_FORCED_WAIT_SECS: u64 = 10;
/// Worst case for stopping a found server: 5 + 90 + 10 = 105 s (R3-9).
pub const FOUND_SERVER_STOP_BOUND: Duration = Duration::from_secs(
    FOUND_SERVER_HELPER_WAIT_SECS + FOUND_SERVER_GRACEFUL_SECS + FOUND_SERVER_FORCED_WAIT_SECS,
);

#[cfg(windows)]
mod imp {
    use std::path::PathBuf;
    use std::time::Duration;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, INFINITE, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_SYNCHRONIZE,
    };

    use crate::job::RawHandle;

    /// A handle to a process the app didn't start.
    pub struct ExternalProcess {
        handle: HANDLE,
    }

    // A process handle can be used from any thread.
    unsafe impl Send for ExternalProcess {}
    unsafe impl Sync for ExternalProcess {}

    impl ExternalProcess {
        /// `OpenProcess(SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION)`; `None` when it fails
        /// (usually because the process is already gone).
        pub fn open(pid: u32) -> Option<ExternalProcess> {
            // SAFETY: plain call; the result is checked.
            let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
            if handle.is_null() {
                None
            } else {
                Some(ExternalProcess { handle })
            }
        }

        pub fn raw(&self) -> RawHandle {
            self.handle
        }

        /// Waits up to `timeout` (`None` = forever). True when the process has exited.
        pub fn wait_exit(&self, timeout: Option<Duration>) -> bool {
            let millis = match timeout {
                None => INFINITE,
                Some(timeout) => timeout.as_millis().min(u128::from(INFINITE - 1)) as u32,
            };
            // SAFETY: the handle is valid and owned by `self`.
            unsafe { WaitForSingleObject(self.handle, millis) == WAIT_OBJECT_0 }
        }

        /// The full path of the process's executable.
        pub fn image_path(&self) -> Option<PathBuf> {
            let mut buffer = vec![0u16; 32_768];
            let mut length = buffer.len() as u32;
            // SAFETY: `buffer` has `length` elements; `length` is updated to the text length.
            let ok = unsafe { QueryFullProcessImageNameW(self.handle, 0, buffer.as_mut_ptr(), &mut length) };
            if ok == 0 {
                return None;
            }
            use std::os::windows::ffi::OsStringExt;
            Some(PathBuf::from(std::ffi::OsString::from_wide(&buffer[..length as usize])))
        }
    }

    impl Drop for ExternalProcess {
        fn drop(&mut self) {
            // SAFETY: the handle is owned by this value and closed once.
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::PathBuf;
    use std::time::Duration;

    use crate::job::RawHandle;

    /// Stub: the desktop shell only inspects other processes on Windows.
    pub struct ExternalProcess;

    impl ExternalProcess {
        pub fn open(_pid: u32) -> Option<ExternalProcess> {
            None
        }

        pub fn raw(&self) -> RawHandle {
            std::ptr::null_mut()
        }

        pub fn wait_exit(&self, _timeout: Option<Duration>) -> bool {
            true
        }

        pub fn image_path(&self) -> Option<PathBuf> {
            None
        }
    }
}

pub use imp::ExternalProcess;

/// Reports `LocalExited` through `sink` when the process `pid` exits. When it can't be opened
/// (already gone) the event is reported right away.
pub fn watch_exit(pid: u32, sink: EventSink) {
    match ExternalProcess::open(pid) {
        None => {
            logger::info(format!("found server {pid} is already gone"));
            sink(Event::LocalExited(None));
        }
        Some(process) => {
            std::thread::spawn(move || {
                process.wait_exit(None);
                logger::info(format!("found server {pid} exited"));
                sink(Event::LocalExited(None));
            });
        }
    }
}

/// Runs `command`, waiting at most `timeout`. Returns the exit code, or `None` when it could not
/// start or timed out (a timed-out process is killed).
fn run_bounded(mut command: std::process::Command, timeout: Duration) -> Option<i32> {
    let mut child = match command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        Ok(child) => child,
        Err(err) => {
            logger::error(format!("could not start {command:?}: {err}"));
            return None;
        }
    };
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status.code().unwrap_or(-1)),
            Ok(None) => {}
            Err(err) => {
                logger::error(format!("waiting for a helper process failed: {err}"));
                return None;
            }
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn pg_ctl_beside(process: &ExternalProcess) -> Option<PathBuf> {
    let image = process.image_path()?;
    let candidate = image.parent()?.join("pg_ctl.exe");
    if candidate.is_file() {
        Some(candidate)
    } else {
        logger::error(format!(
            "pg_ctl.exe not found next to {}; leaving the database running",
            image.display()
        ));
        None
    }
}

/// Stops a database the app found running: `pg_ctl.exe -D <dataDir> stop -m fast -W`, then
/// `-m immediate -W`. The `pg_ctl.exe` is the sibling of the postmaster's own image. Leaves the
/// database running and logs an error when it can't be stopped. Bounded by `FOUND_DB_STOP_BOUND`.
pub fn stop_found_database(db: &FoundDb) {
    let Some(process) = ExternalProcess::open(db.pid) else {
        logger::info(format!("found database {} is already gone", db.pid));
        return;
    };
    if process.wait_exit(Some(Duration::ZERO)) {
        return;
    }
    let Some(pg_ctl) = pg_ctl_beside(&process) else {
        return;
    };
    let steps = [("fast", FOUND_DB_FAST_WAIT_SECS), ("immediate", FOUND_DB_IMMEDIATE_WAIT_SECS)];
    for (mode, wait_secs) in steps {
        let mut command = proc::hidden_command(&pg_ctl);
        command.arg("-D").arg(&db.data_dir).args(["stop", "-m", mode, "-W"]);
        let code = run_bounded(command, Duration::from_secs(PG_CTL_TIMEOUT_SECS));
        logger::info(format!("pg_ctl stop -m {mode} for database {} returned {code:?}", db.pid));
        if process.wait_exit(Some(Duration::from_secs(wait_secs))) {
            return;
        }
        logger::warn(format!("database {} still running after pg_ctl -m {mode}", db.pid));
    }
    logger::error(format!("database {} is still running; leaving it", db.pid));
}

/// Sends Ctrl+C to the console of `pid` through the helper mode of this exe (D4-A). True when
/// the helper attached and sent it.
fn interrupt_console(pid: u32) -> bool {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(err) => {
            logger::warn(format!("could not find the app's exe for the Ctrl+C helper: {err}"));
            return false;
        }
    };
    let mut command = proc::detached_command(exe);
    command.arg(console_interrupt::FLAG).arg(pid.to_string());
    run_bounded(command, Duration::from_secs(FOUND_SERVER_HELPER_WAIT_SECS)) == Some(0)
}

/// Stops a server the app found running (D4-A): Ctrl+C through the helper, wait up to 90 s, then
/// `taskkill /F /T`. A server without a console is force-stopped right away. Bounded by
/// `FOUND_SERVER_STOP_BOUND`.
pub fn stop_found_server(pid: u32) {
    let Some(process) = ExternalProcess::open(pid) else {
        logger::info(format!("found server {pid} is already gone"));
        return;
    };
    if interrupt_console(pid) {
        if process.wait_exit(Some(Duration::from_secs(FOUND_SERVER_GRACEFUL_SECS))) {
            return;
        }
        logger::warn(format!("found server {pid} did not stop after Ctrl+C; forcing it"));
    } else {
        logger::warn(format!("could not send Ctrl+C to found server {pid}; forcing it"));
    }
    if let Err(err) = job::force_kill_tree(pid) {
        logger::error(format!("taskkill for found server {pid} failed: {err}"));
    }
    if !process.wait_exit(Some(Duration::from_secs(FOUND_SERVER_FORCED_WAIT_SECS))) {
        logger::error(format!("found server {pid} is still running after a forced stop"));
    }
}

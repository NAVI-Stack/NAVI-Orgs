//! A local server the app didn't start (design B2.14, decision 20): the app only watches it, so
//! it can show "The local server stopped." if it goes away. It never stops it.

use crate::exec::EventSink;
use crate::flow::Event;
use crate::logger;

#[cfg(windows)]
mod imp {
    use std::time::Duration;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, INFINITE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    };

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

        /// Waits up to `timeout` (`None` = forever). True when the process has exited.
        pub fn wait_exit(&self, timeout: Option<Duration>) -> bool {
            let millis = match timeout {
                None => INFINITE,
                Some(timeout) => timeout.as_millis().min(u128::from(INFINITE - 1)) as u32,
            };
            // SAFETY: the handle is valid and owned by `self`.
            unsafe { WaitForSingleObject(self.handle, millis) == WAIT_OBJECT_0 }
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
    use std::time::Duration;

    /// Stub: the desktop shell only watches other processes on Windows.
    pub struct ExternalProcess;

    impl ExternalProcess {
        pub fn open(_pid: u32) -> Option<ExternalProcess> {
            None
        }

        pub fn wait_exit(&self, _timeout: Option<Duration>) -> bool {
            true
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

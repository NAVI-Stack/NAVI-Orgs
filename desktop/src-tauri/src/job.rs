//! Windows Job Object wrapper (design B2.3).
//!
//! The job has `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, so closing its handle (including when the
//! shell crashes) kills every process still in it. On other platforms the wrapper is a stub that
//! kills the children it was given.

use std::io;

use crate::proc;

/// Kills `pid` and its descendants: `%SystemRoot%\System32\taskkill.exe /F /T /PID <pid>`.
/// Used when no job is available. Returns whether taskkill reported success.
pub fn force_kill_tree(pid: u32) -> io::Result<bool> {
    #[cfg(windows)]
    {
        let status = proc::taskkill_command(pid)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()?;
        Ok(status.success())
    }
    #[cfg(not(windows))]
    {
        let status = proc::hidden_command("kill").args(["-KILL", &pid.to_string()]).status()?;
        Ok(status.success())
    }
}

#[cfg(windows)]
mod imp {
    use std::io;
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;
    use std::ptr;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation,
        JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
        TerminateJobObject, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    pub struct Job {
        handle: HANDLE,
    }

    // A job handle can be used from any thread.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        /// Creates a job that kills its processes when the last handle closes.
        pub fn new() -> io::Result<Job> {
            // SAFETY: null attributes and name are allowed; the result is checked.
            let handle = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = Job { handle };
            job.set_kill_on_close(true)?; // Drop closes the handle on error.
            Ok(job)
        }

        fn set_kill_on_close(&self, kill: bool) -> io::Result<()> {
            // SAFETY: an all-zero struct is a valid starting value for this plain C struct.
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            info.BasicLimitInformation.LimitFlags = if kill { JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE } else { 0 };
            // SAFETY: `info` is a valid struct of the stated size for the stated class.
            let ok = unsafe {
                SetInformationJobObject(
                    self.handle,
                    JobObjectExtendedLimitInformation,
                    (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
            };
            if ok == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        }

        /// Stops the job from killing its processes when its handle closes, so they outlive the
        /// app (the "stop on close" setting is off).
        pub fn release(&self) -> io::Result<()> {
            self.set_kill_on_close(false)
        }

        /// Adds `child` to the job.
        pub fn assign(&self, child: &Child) -> io::Result<()> {
            // SAFETY: both handles are valid for the duration of the call.
            let ok = unsafe { AssignProcessToJobObject(self.handle, child.as_raw_handle()) };
            if ok == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        }

        /// The number of processes currently in the job. `None` when the call fails.
        pub fn active_processes(&self) -> Option<u32> {
            // SAFETY: all-zero is valid for this plain C struct.
            let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
            // SAFETY: `info` is a valid out buffer of the stated size for the stated class.
            let ok = unsafe {
                QueryInformationJobObject(
                    self.handle,
                    JobObjectBasicAccountingInformation,
                    (&mut info as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                    std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                    ptr::null_mut(),
                )
            };
            if ok == 0 {
                None
            } else {
                Some(info.ActiveProcesses)
            }
        }

        /// Kills every process in the job.
        pub fn terminate(&self) {
            // SAFETY: the handle is valid. A failure means the job is already empty or gone.
            unsafe {
                TerminateJobObject(self.handle, 1);
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: the handle is owned by this value and closed once. KILL_ON_JOB_CLOSE kills
            // any survivors.
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::io;
    use std::process::Child;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;

    use crate::proc;

    /// Stub: remembers child pids and kills them on `terminate` and on drop (unless released).
    pub struct Job {
        pids: Mutex<Vec<u32>>,
        released: AtomicBool,
    }

    impl Job {
        pub fn new() -> io::Result<Job> {
            Ok(Job { pids: Mutex::new(Vec::new()), released: AtomicBool::new(false) })
        }

        pub fn assign(&self, child: &Child) -> io::Result<()> {
            self.pids.lock().unwrap_or_else(|e| e.into_inner()).push(child.id());
            Ok(())
        }

        pub fn release(&self) -> io::Result<()> {
            self.released.store(true, Ordering::SeqCst);
            Ok(())
        }

        pub fn active_processes(&self) -> Option<u32> {
            None
        }

        pub fn terminate(&self) {
            for pid in self.pids.lock().unwrap_or_else(|e| e.into_inner()).iter() {
                let _ = proc::hidden_command("kill").args(["-KILL", &pid.to_string()]).status();
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            if !self.released.load(Ordering::SeqCst) {
                self.terminate();
            }
        }
    }
}

pub use imp::Job;

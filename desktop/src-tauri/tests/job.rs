#[cfg(windows)]
mod windows_tests {
    use std::process::Command;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    use std::os::windows::io::AsRawHandle;
    use paperclip_desktop_lib::job::Job;

    #[test]
    fn job_contains_child_and_not_test_process_and_terminate_kills_child() {
        let mut child = Command::new("cmd").args(["/C", "ping 127.0.0.1 -n 30 > NUL"]).spawn().unwrap();
        let job = Job::new().unwrap();
        job.assign(&child).unwrap();
        assert_eq!(job.contains(child.as_raw_handle() as *mut _), Some(true));
        assert_eq!(job.contains(unsafe { GetCurrentProcess() } as *mut _), Some(false));
        job.terminate();
        let _ = child.wait();
        assert!(child.try_wait().unwrap().is_some());
    }
}

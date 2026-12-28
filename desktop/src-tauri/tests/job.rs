#[cfg(windows)]
mod windows_tests {
    use std::process::Command;
    use std::time::Duration;
    use paperclip_desktop_lib::job::Job;

    fn long_running_child() -> std::process::Child {
        Command::new("cmd").args(["/C", "ping 127.0.0.1 -n 30 > NUL"]).spawn().unwrap()
    }

    #[test]
    fn terminate_kills_an_assigned_child() {
        let mut child = long_running_child();
        let job = Job::new().unwrap();
        job.assign(&child).unwrap();
        job.terminate();
        for _ in 0..20 {
            if child.try_wait().unwrap().is_some() { return; }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("assigned child survived job termination");
    }

    #[test]
    fn release_allows_a_child_to_outlive_the_job() {
        let mut child = long_running_child();
        {
            let job = Job::new().unwrap();
            job.assign(&child).unwrap();
            job.release().unwrap();
        }
        assert!(child.try_wait().unwrap().is_none());
        child.kill().unwrap();
        let _ = child.wait();
    }

    #[test]
    fn dropping_a_job_kills_an_unreleased_child() {
        let mut child = long_running_child();
        {
            let job = Job::new().unwrap();
            job.assign(&child).unwrap();
        }
        for _ in 0..20 {
            if child.try_wait().unwrap().is_some() { return; }
            std::thread::sleep(Duration::from_millis(25));
        }
        child.kill().ok();
        let _ = child.wait();
        panic!("unreleased child survived job drop");
    }
}

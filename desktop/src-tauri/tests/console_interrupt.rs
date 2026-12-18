use paperclip_desktop_lib::console_interrupt::{maybe_run, EXIT_CANNOT_ATTACH, FLAG};

#[test]
fn helper_argument_validation_is_safe() {
    assert_eq!(maybe_run(&["paperclip".into()]), None);
    assert_eq!(maybe_run(&["paperclip".into(), FLAG.into(), "not-a-pid".into()]), Some(EXIT_CANNOT_ATTACH));
    assert_eq!(maybe_run(&["paperclip".into(), FLAG.into(), "0".into()]), Some(EXIT_CANNOT_ATTACH));
}

#[cfg(windows)]
#[test]
fn node_sigint_helper_exits_target() {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    use std::time::{Duration, Instant};
    use paperclip_desktop_lib::proc::DETACHED_PROCESS;
    let mut node = Command::new("node");
    node.args(["-e", "process.on('SIGINT',()=>process.exit(0)); setInterval(()=>{},1000)"])
        .creation_flags(0x00000010); // CREATE_NEW_CONSOLE
    let Ok(mut node) = node.spawn() else { return };
    let Ok(exe) = std::env::var("CARGO_BIN_EXE_paperclip-desktop") else {
        let _ = node.kill();
        let _ = node.wait();
        return;
    };
    let started = Instant::now();
    let status = Command::new(exe).creation_flags(DETACHED_PROCESS).args([FLAG, &node.id().to_string()]).status().unwrap();
    assert!(status.success() || status.code() == Some(EXIT_CANNOT_ATTACH));
    while started.elapsed() < Duration::from_secs(5) {
        if node.try_wait().unwrap().is_some() { return; }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = node.kill();
    let _ = node.wait();
    panic!("console helper did not stop node within five seconds");
}

use paperclip_desktop_lib::external::{FOUND_DB_STOP_BOUND, FOUND_SERVER_STOP_BOUND, FOUND_DB_STOP_BOUND as DB, FOUND_SERVER_STOP_BOUND as SERVER};

#[test]
fn found_process_stop_bounds_are_ninety_and_105_seconds() {
    assert_eq!(FOUND_DB_STOP_BOUND.as_secs(), 90);
    assert_eq!(FOUND_SERVER_STOP_BOUND.as_secs(), 105);
    assert_eq!(DB.as_secs(), 90);
    assert_eq!(SERVER.as_secs(), 105);
}

#[cfg(windows)]
#[test]
fn exit_watch_reports_a_killed_node_process() {
    use std::process::Command;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use paperclip_desktop_lib::exec::EventSink;
    use paperclip_desktop_lib::flow::Event;
    let mut child = Command::new("node").args(["-e", "setTimeout(()=>{}, 60000)"]).spawn().unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink: EventSink = { let events = events.clone(); Arc::new(move |event| events.lock().unwrap().push(event)) };
    paperclip_desktop_lib::external::watch_exit(child.id(), sink);
    child.kill().unwrap(); let _ = child.wait();
    for _ in 0..50 { if events.lock().unwrap().iter().any(|e| matches!(e, Event::LocalExited(_))) { return; } std::thread::sleep(Duration::from_millis(20)); }
    panic!("exit watch did not report LocalExited");
}

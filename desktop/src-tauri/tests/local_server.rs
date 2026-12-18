use std::time::{Duration, Instant};
use paperclip_desktop_lib::flow::Db;
use paperclip_desktop_lib::local_server::{child_env, classify_database, graceful_deadline_with, DbInfo, LauncherMsg, Ring, Timeouts, parse_launcher_line};

#[test]
fn parses_ready_found_and_rejects_invalid_launcher_lines() {
    let ready = parse_launcher_line("@@paperclip-desktop:ready {\"url\":\"http://127.0.0.1:1234\",\"database\":null}").unwrap();
    assert_eq!(ready, LauncherMsg::Ready { url: "http://127.0.0.1:1234".into(), database: None });
    let found = parse_launcher_line("@@paperclip-desktop:found {\"url\":\"https://paperclip.example\",\"pid\":42}").unwrap();
    assert_eq!(found, LauncherMsg::Found { url: "https://paperclip.example".into(), pid: 42 });
    assert!(parse_launcher_line("@@paperclip-desktop:ready nope").is_none());
    assert!(parse_launcher_line("@@paperclip-desktop:ready {\"url\":\"ftp://host\"}").is_none());
    assert!(parse_launcher_line("@@paperclip-desktop:found {\"url\":\"http://host\",\"pid\":0}").is_none());
    assert!(parse_launcher_line("@@paperclip-desktop:ready {\"url\":\"http://host\",\"database\":{\"dataDir\":\"relative\"}}").is_none());
}

#[test]
fn ring_keeps_fifty_latest_nonblank_lines() {
    let mut ring = Ring::new(2);
    ring.push("one\n"); ring.push("  \n"); ring.push("two"); ring.push("three");
    assert_eq!(ring.tail(), vec!["two", "three"]);
    assert_eq!(ring.len(), 2);
}

#[test]
fn graceful_deadline_uses_ready_or_spawn_bound() {
    let t = Timeouts { ready: Duration::from_secs(10), health: Duration::from_secs(1), health_interval: Duration::from_millis(1), graceful: Duration::from_secs(3), drain: Duration::from_secs(1) };
    let spawn = Instant::now();
    let stop = spawn + Duration::from_secs(1);
    assert_eq!(graceful_deadline_with(&t, stop, Some(spawn + Duration::from_secs(2)), spawn), spawn + Duration::from_secs(5));
    assert_eq!(graceful_deadline_with(&t, stop, None, spawn), spawn + Duration::from_secs(10));
}

#[test]
fn child_environment_removes_api_url_and_overrides_open_on_listen() {
    let (removals, overrides) = child_env(&[("PAPERCLIP_API_URL".into(), "bad".into()), ("PORT".into(), "123".into())]);
    assert!(removals.iter().any(|k| k.eq_ignore_ascii_case("PAPERCLIP_API_URL")));
    assert_eq!(overrides, vec![("PAPERCLIP_OPEN_ON_LISTEN".into(), "false".into())]);
}

#[test]
fn database_classification_tracks_job_membership() {
    let info = Some(DbInfo { data_dir: if cfg!(windows) { "C:\\data".into() } else { "/tmp/data".into() }, pid: Some(7) });
    assert_eq!(classify_database(info.clone(), |_| Some(true)), Db::App);
    assert_eq!(classify_database(info.clone(), |_| Some(false)), Db::Found { pid: 7, data_dir: info.clone().unwrap().data_dir });
    assert_eq!(classify_database(info, |_| None), Db::NotTracked);
}

#[cfg(windows)]
#[test]
fn node_stub_exiting_on_stdin_end_reports_startup_failure() {
    use std::process::Command;
    use std::sync::{Arc, Mutex};
    use tempfile::tempdir;
    use paperclip_desktop_lib::exec::EventSink;
    use paperclip_desktop_lib::flow::Event;
    use paperclip_desktop_lib::local_server::LocalServer;
    let dir = tempdir().unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink: EventSink = { let events = events.clone(); Arc::new(move |event: Event| events.lock().unwrap().push(event)) };
    let mut command = Command::new("node");
    command.args(["-e", "setTimeout(()=>process.exit(0),50)"]);
    let server = LocalServer::new(dir.path().to_path_buf(), Timeouts { ready: Duration::from_secs(2), health: Duration::from_millis(10), health_interval: Duration::from_millis(1), graceful: Duration::from_millis(10), drain: Duration::from_millis(10) });
    server.start(command, sink).unwrap();
    for _ in 0..100 {
        if events.lock().unwrap().iter().any(|e| matches!(e, Event::LocalFailed(_, _))) { return; }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("startup failure was not reported");
}

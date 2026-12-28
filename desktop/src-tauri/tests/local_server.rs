use std::time::{Duration, Instant};
use paperclip_desktop_lib::local_server::{child_env, graceful_deadline_with, LauncherMsg, Ring, Timeouts, parse_launcher_line};

#[test]
fn parses_ready_found_and_rejects_invalid_launcher_lines() {
    let ready = parse_launcher_line("@@paperclip-desktop:ready {\"url\":\"http://127.0.0.1:1234\",\"database\":null}").unwrap();
    assert_eq!(ready, LauncherMsg::Ready { url: "http://127.0.0.1:1234".into() });
    let ready_with_database = parse_launcher_line("@@paperclip-desktop:ready {\"url\":\"http://127.0.0.1:1234\",\"database\":{\"dataDir\":\"relative\"}}").unwrap();
    assert_eq!(ready_with_database, LauncherMsg::Ready { url: "http://127.0.0.1:1234".into() });
    let found = parse_launcher_line("@@paperclip-desktop:found {\"url\":\"https://paperclip.example\",\"pid\":42}").unwrap();
    assert_eq!(found, LauncherMsg::Found { url: "https://paperclip.example".into(), pid: 42 });
    assert!(parse_launcher_line("@@paperclip-desktop:ready nope").is_none());
    assert!(parse_launcher_line("@@paperclip-desktop:ready {\"url\":\"ftp://host\"}").is_none());
    assert!(parse_launcher_line("@@paperclip-desktop:found {\"url\":\"http://host\",\"pid\":0}").is_none());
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

#[cfg(windows)]
mod windows_tests {
    use super::*;
    use std::fs;
    use std::process::Command;
    use std::sync::{Arc, Mutex};
    use paperclip_desktop_lib::exec::EventSink;
    use paperclip_desktop_lib::flow::Event;
    use paperclip_desktop_lib::job::force_kill_tree;
    use paperclip_desktop_lib::local_server::LocalServer;
    use tempfile::tempdir;

    fn events() -> (Arc<Mutex<Vec<Event>>>, EventSink) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink: EventSink = {
            let events = events.clone();
            Arc::new(move |event: Event| events.lock().unwrap().push(event))
        };
        (events, sink)
    }

    fn timeouts() -> Timeouts {
        Timeouts { ready: Duration::from_secs(3), health: Duration::from_secs(2), health_interval: Duration::from_millis(20), graceful: Duration::from_secs(1), drain: Duration::from_secs(1) }
    }

    fn stub_script(split_ready: bool, ignore_detach: bool) -> String {
        let ready = if split_ready {
            r#"const line='@@paperclip-desktop:ready {\"url\":\"http://127.0.0.1:'+p+'\"}';process.stdout.write(line.slice(0,30));setTimeout(()=>process.stdout.write(line.slice(30)+'\n'),20);"#
        } else {
            r#"console.log('@@paperclip-desktop:ready {\"url\":\"http://127.0.0.1:'+p+'\"}');"#
        };
        let end = if ignore_detach {
            r#"process.stdin.on('data',d=>{if(String(d).includes('detach')) detached=true});process.stdin.on('end',()=>{if(!detached)s.close(()=>process.exit(0))});"#
        } else {
            r#"process.stdin.on('end',()=>s.close(()=>process.exit(0)));"#
        };
        let script = r#"const http=require('http');let detached=false;const s=http.createServer((q,r)=>{r.setHeader('content-type','application/json');r.end(JSON.stringify({status:'ok'}));}).listen(0,'127.0.0.1',()=>{const p=s.address().port;console.error('stderr detail');__READY__});__END__setInterval(()=>{},1000);"#;
        script.replace("__READY__", ready).replace("__END__", end)
    }

    fn wait_for_ready(events: &Arc<Mutex<Vec<Event>>>) {
        for _ in 0..150 {
            if events.lock().unwrap().iter().any(|event| matches!(event, Event::LocalReady { .. })) { return; }
            if events.lock().unwrap().iter().any(|event| matches!(event, Event::LocalFailed(_, _))) { break; }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(events.lock().unwrap().iter().any(|event| matches!(event, Event::LocalReady { .. })), "ready event was not reported: {:?}", events.lock().unwrap());
    }

    #[test]
    fn node_stub_ready_line_is_tailed_and_gracefully_stops() {
        let dir = tempdir().unwrap();
        let (events, sink) = events();
        let mut command = Command::new("node");
        command.args(["-e", &stub_script(true, false)]);
        let server = LocalServer::new(dir.path().to_path_buf(), timeouts());
        server.start(command, sink).unwrap();
        wait_for_ready(&events);
        server.stop();
        let log = fs::read_to_string(dir.path().join("local-server.log")).unwrap();
        assert!(log.contains("@@paperclip-desktop:ready"));
        assert!(log.contains("stderr detail"));
    }

    #[test]
    fn detach_keeps_stub_running_after_stdin_end() {
        let dir = tempdir().unwrap();
        let (events, sink) = events();
        let mut command = Command::new("node");
        command.args(["-e", &stub_script(false, true)]);
        let server = LocalServer::new(dir.path().to_path_buf(), timeouts());
        server.start(command, sink).unwrap();
        wait_for_ready(&events);
        let pid = server.pid().unwrap();
        server.detach();
        std::thread::sleep(Duration::from_millis(150));
        let tasklist = Command::new("tasklist").args(["/FI", &format!("PID eq {pid}")]).output().unwrap();
        assert!(String::from_utf8_lossy(&tasklist.stdout).contains(&pid.to_string()));
        force_kill_tree(pid).unwrap();
    }

    #[test]
    fn node_stub_exiting_on_stdin_end_reports_startup_failure_after_exit() {
        let dir = tempdir().unwrap();
        let (events, sink) = events();
        let mut command = Command::new("node");
        command.args(["-e", "setTimeout(()=>process.exit(0),50)"]);
        let server = LocalServer::new(dir.path().to_path_buf(), timeouts());
        server.start(command, sink).unwrap();
        for _ in 0..150 {
            if events.lock().unwrap().iter().any(|event| matches!(event, Event::LocalFailed(_, _))) { return; }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("startup failure was not reported");
    }
}

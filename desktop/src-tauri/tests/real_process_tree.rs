#[cfg(windows)]
mod windows_tests {
    use std::collections::HashSet;
    use std::path::Path;
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use paperclip_desktop_lib::exec::EventSink;
    use paperclip_desktop_lib::flow::{Event, ShutdownPlan};
    use paperclip_desktop_lib::host::run_shutdown;
    use paperclip_desktop_lib::job::force_kill_tree;
    use paperclip_desktop_lib::local_server::{launcher_command, repo_root, LocalServer, Timeouts, LOCAL_SERVER_PORT};
    use serde::Deserialize;
    use tempfile::{tempdir, TempDir};

    #[derive(Clone, Debug, Deserialize)]
    struct ProcessRecord {
        #[serde(rename = "ProcessId")]
        pid: u32,
        #[serde(rename = "ParentProcessId")]
        parent_pid: u32,
        #[serde(rename = "CommandLine")]
        command_line: Option<String>,
    }

    struct TreeCleanup {
        pid: u32,
    }

    impl Drop for TreeCleanup {
        fn drop(&mut self) {
            let _ = force_kill_tree(self.pid);
        }
    }

    fn process_snapshot() -> Vec<ProcessRecord> {
        let script = "$items=@(Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,CommandLine); $items | ConvertTo-Json -Compress";
        let output = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
            .output()
            .expect("PowerShell is required for the Windows process-tree regression");
        assert!(output.status.success(), "process query failed: {}", String::from_utf8_lossy(&output.stderr));
        let text = String::from_utf8_lossy(&output.stdout).trim_start_matches('\u{feff}').trim().to_string();
        if text.is_empty() {
            return Vec::new();
        }
        let value: serde_json::Value = serde_json::from_str(&text).expect("PowerShell returned invalid process JSON");
        match value {
            serde_json::Value::Array(items) => items
                .into_iter()
                .map(|item| serde_json::from_value(item).expect("process record was malformed"))
                .collect(),
            item => vec![serde_json::from_value(item).expect("process record was malformed")],
        }
    }

    fn process_tree(records: &[ProcessRecord], root: u32) -> Vec<ProcessRecord> {
        let mut pids = HashSet::from([root]);
        loop {
            let before = pids.len();
            for record in records {
                if pids.contains(&record.parent_pid) {
                    pids.insert(record.pid);
                }
            }
            if pids.len() == before {
                break;
            }
        }
        records.iter().filter(|record| pids.contains(&record.pid)).cloned().collect()
    }

    fn command_line(record: &ProcessRecord) -> String {
        record.command_line.as_deref().unwrap_or_default().to_ascii_lowercase()
    }

    fn wait_for_launcher(pid: u32) -> Vec<ProcessRecord> {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let records = process_snapshot();
            if let Some(root) = records.iter().find(|record| record.pid == pid) {
                if command_line(root).contains("local-server") && command_line(root).contains("launch.mjs") {
                    return process_tree(&records, pid);
                }
            }
            assert!(Instant::now() < deadline, "the local-server launcher process did not appear");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn assert_real_tree(pid: u32, home: &Path, require_postgres: bool) -> Vec<ProcessRecord> {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let records = process_snapshot();
            let tree = process_tree(&records, pid);
            let root_is_launcher = tree.iter().any(|record| record.pid == pid && command_line(record).contains("launch.mjs"));
            let has_postgres = tree.iter().any(|record| {
                let command = command_line(record);
                command.contains("postgres") || command.contains("postmaster")
            });
            if root_is_launcher && (!require_postgres || has_postgres) {
                let home_text = home.to_string_lossy().to_ascii_lowercase();
                assert!(
                    tree.iter().any(|record| command_line(record).contains(&home_text)),
                    "the real launcher tree did not contain the temporary PAPERCLIP_HOME: {tree:?}"
                );
                return tree;
            }
            assert!(Instant::now() < deadline, "real launcher tree was incomplete: {tree:?}");
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    fn assert_no_owned_processes(home: &Path) {
        let home = home.to_string_lossy().to_ascii_lowercase();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let leftovers: Vec<_> = process_snapshot()
                .into_iter()
                .filter(|record| {
                    let command = command_line(record);
                    command.contains(&home) || (command.contains("local-server") && command.contains("launch.mjs"))
                })
                .collect();
            if leftovers.is_empty() {
                return;
            }
            assert!(Instant::now() < deadline, "app-owned processes survived close: {leftovers:?}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn assert_tree_is_gone(tree: &[ProcessRecord]) {
        let pids: HashSet<_> = tree
            .iter()
            .filter(|record| {
                let command = command_line(record);
                command.contains("launch.mjs")
                    || command.contains("node")
                    || command.contains("postgres")
                    || command.contains("postmaster")
                    || command.contains("--forkchild")
            })
            .map(|record| record.pid)
            .collect();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let alive: Vec<_> = process_snapshot()
                .into_iter()
                .filter(|record| pids.contains(&record.pid))
                .collect();
            if alive.is_empty() {
                return;
            }
            assert!(Instant::now() < deadline, "app-owned processes from the stopped local-server tree survived close: {alive:?}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn assert_tree_is_alive(tree: &[ProcessRecord]) {
        let records: HashSet<_> = process_snapshot().into_iter().map(|record| record.pid).collect();
        for record in tree {
            assert!(records.contains(&record.pid), "process {} did not survive detach", record.pid);
        }
    }

    fn events() -> (Arc<Mutex<Vec<Event>>>, EventSink) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink: EventSink = {
            let events = events.clone();
            Arc::new(move |event| events.lock().unwrap().push(event))
        };
        (events, sink)
    }

    fn start_real(home: &TempDir, tag: &str) -> (LocalServer, Arc<Mutex<Vec<Event>>>) {
        let (events, sink) = events();
        let mut command = launcher_command(&repo_root()).expect("the Paperclip checkout failed launcher preflight");
        let paperclip_home = home.path().join("paperclip-home");
        std::fs::create_dir_all(&paperclip_home).unwrap();
        command
            .env("PAPERCLIP_HOME", &paperclip_home)
            .env("PAPERCLIP_INSTANCE_ID", format!("r5-{tag}-{}", std::process::id()));
        let timeouts = Timeouts {
            ready: Duration::from_secs(180),
            health: Duration::from_secs(30),
            health_interval: Duration::from_millis(200),
            graceful: Duration::from_secs(5),
            drain: Duration::from_secs(2),
        };
        let server = LocalServer::new(home.path().join("logs"), timeouts);
        server.start(command, sink).expect("the real local-server launcher did not spawn");
        (server, events)
    }

    fn wait_for_ready(events: &Arc<Mutex<Vec<Event>>>) -> String {
        let deadline = Instant::now() + Duration::from_secs(240);
        loop {
            if let Some(event) = events.lock().unwrap().iter().find_map(|event| match event {
                Event::LocalReady { url } => Some(url.clone()),
                Event::LocalFailed(reason, details) => panic!("real local server failed: {reason}; {details:?}"),
                _ => None,
            }) {
                return event;
            }
            assert!(Instant::now() < deadline, "real local server did not become ready");
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    fn wait_for_no_ready(events: &Arc<Mutex<Vec<Event>>>, duration: Duration) {
        let deadline = Instant::now() + duration;
        while Instant::now() < deadline {
            assert!(
                !events.lock().unwrap().iter().any(|event| matches!(event, Event::LocalReady { .. })),
                "the close-during-start test reached ready before the close"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn real_launcher_postgres_tree_close_variants_and_port() {
        let ready_home = tempdir().unwrap();
        let ready_pid;
        let ready_paperclip_home = ready_home.path().join("paperclip-home");
        let ready_server;
        {
            let (server, events) = start_real(&ready_home, "ready");
            ready_pid = server.pid().unwrap();
            let cleanup = TreeCleanup { pid: ready_pid };
            let url = wait_for_ready(&events);
            assert_eq!(url.parse::<url::Url>().unwrap().port_or_known_default(), Some(LOCAL_SERVER_PORT));
            let tree = assert_real_tree(ready_pid, &ready_paperclip_home, true);
            let exits = Arc::new(AtomicUsize::new(0));
            let exit_count = exits.clone();
            run_shutdown(
                &server,
                ShutdownPlan { stop_own_server: true, detach_own_server: false },
                || {
                    assert_tree_is_gone(&tree);
                    assert_no_owned_processes(&ready_paperclip_home);
                    exit_count.fetch_add(1, Ordering::SeqCst);
                },
            );
            assert_eq!(exits.load(Ordering::SeqCst), 1);
            assert_tree_is_gone(&tree);
            assert_no_owned_processes(&ready_paperclip_home);
            assert!(!tree.is_empty());
            drop(cleanup);
            ready_server = server;
        }
        drop(ready_server);

        let starting_home = tempdir().unwrap();
        let starting_paperclip_home = starting_home.path().join("paperclip-home");
        let (starting_server, starting_events) = start_real(&starting_home, "starting");
        let starting_pid = starting_server.pid().unwrap();
        let starting_cleanup = TreeCleanup { pid: starting_pid };
        let starting_tree = wait_for_launcher(starting_pid);
        wait_for_no_ready(&starting_events, Duration::from_millis(300));
        let exits = Arc::new(AtomicUsize::new(0));
        let exit_count = exits.clone();
        run_shutdown(
            &starting_server,
            ShutdownPlan { stop_own_server: true, detach_own_server: false },
            || {
                assert_tree_is_gone(&starting_tree);
                assert_no_owned_processes(&starting_paperclip_home);
                exit_count.fetch_add(1, Ordering::SeqCst);
            },
        );
        assert_eq!(exits.load(Ordering::SeqCst), 1);
        assert_tree_is_gone(&starting_tree);
        assert_no_owned_processes(&starting_paperclip_home);
        drop(starting_cleanup);
        drop(starting_server);

        let detached_home = tempdir().unwrap();
        let detached_paperclip_home = detached_home.path().join("paperclip-home");
        let (detached_server, detached_events) = start_real(&detached_home, "off");
        let detached_pid = detached_server.pid().unwrap();
        let detached_cleanup = TreeCleanup { pid: detached_pid };
        let detached_url = wait_for_ready(&detached_events);
        assert_eq!(detached_url.parse::<url::Url>().unwrap().port_or_known_default(), Some(LOCAL_SERVER_PORT));
        let detached_tree = assert_real_tree(detached_pid, &detached_paperclip_home, true);
        let exits = Arc::new(AtomicUsize::new(0));
        let exit_count = exits.clone();
        run_shutdown(
            &detached_server,
            ShutdownPlan { stop_own_server: false, detach_own_server: true },
            || {
                exit_count.fetch_add(1, Ordering::SeqCst);
            },
        );
        assert_eq!(exits.load(Ordering::SeqCst), 1);
        drop(detached_server);
        assert_tree_is_alive(&detached_tree);
        force_kill_tree(detached_pid).expect("failed to clean up the detached real process tree");
        assert_tree_is_gone(&detached_tree);
        assert_no_owned_processes(&detached_paperclip_home);
        drop(detached_cleanup);
    }
}

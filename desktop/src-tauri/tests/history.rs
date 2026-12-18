use std::fs;
use tempfile::tempdir;
use paperclip_desktop_lib::history::{History, Target, MAX_REMOTES};

fn path(dir: &std::path::Path) -> std::path::PathBuf { dir.join("servers.json") }

#[test]
fn record_last_remove_and_atomic_save() {
    let dir = tempdir().unwrap();
    let file = path(dir.path());
    let mut h = History::load(&file);
    h.record(&Target::Remote("https://one.example".into()), 1);
    h.record(&Target::Local, 2);
    assert_eq!(h.last(), Some(Target::Local));
    assert!(file.exists());
    assert!(!dir.path().join("servers.json.tmp").exists());
    assert!(h.remove("https://one.example/path"));
    assert_eq!(h.remotes(), Vec::<String>::new());
}

#[test]
fn caps_remotes_and_keeps_one_local() {
    let dir = tempdir().unwrap();
    let mut h = History::load(path(dir.path()));
    h.record(&Target::Local, 1);
    h.record(&Target::Local, 2);
    for i in 0..(MAX_REMOTES + 3) {
        h.record(&Target::Remote(format!("https://{i}.example")), i as u64 + 3);
    }
    assert_eq!(h.remotes().len(), MAX_REMOTES);
    assert!(h.has_local());
}

#[test]
fn corrupt_and_unknown_versions_are_quarantined() {
    for contents in ["{bad", r#"{"version":99,"entries":[]}"#] {
        let dir = tempdir().unwrap();
        let file = path(dir.path());
        fs::write(&file, contents).unwrap();
        let h = History::load(&file);
        assert!(h.entries().is_empty());
        assert!(dir.path().join("servers.json.invalid").exists());
    }
}

#[test]
fn invalid_remote_entries_are_dropped_on_load() {
    let dir = tempdir().unwrap();
    let file = path(dir.path());
    fs::write(&file, r#"{"version":1,"entries":[{"kind":"local","lastConnectedMs":1},{"kind":"remote","url":"ftp://bad","lastConnectedMs":2},{"kind":"remote","url":"https://ok.example/path","lastConnectedMs":3}]}"#).unwrap();
    let h = History::load(&file);
    assert!(h.has_local());
    assert_eq!(h.remotes(), vec!["https://ok.example"]);
}

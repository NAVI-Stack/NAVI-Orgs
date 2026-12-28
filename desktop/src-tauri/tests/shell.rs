use std::sync::{Arc, Mutex};

use paperclip_desktop_lib::flow::{Effect, Event, Model, Rejection, Tab};
use paperclip_desktop_lib::history::History;
use paperclip_desktop_lib::settings::{SettingsFile, SettingsPatch};
use paperclip_desktop_lib::shell::{snapshot_for, Exec, Shell};
use tempfile::tempdir;

struct FakeExec { deferred: Arc<Mutex<Vec<Effect>>> }
impl Exec for FakeExec {
    fn run_immediate(&self, effect: Effect, _model: &Model) -> Vec<Event> {
        match effect { Effect::SpawnLocal => vec![Event::LocalFailed("failed".into(), vec!["detail".into()])], _ => vec![] }
    }
    fn run_deferred(&self, effect: Effect) { self.deferred.lock().unwrap().push(effect); }
}

fn exec() -> Arc<FakeExec> { Arc::new(FakeExec { deferred: Arc::new(Mutex::new(Vec::new())) }) }

#[test]
fn dispatch_handles_followups_and_versions() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let shell = Shell::new(History::in_memory(), Arc::new(FakeExec { deferred: seen.clone() }));
    assert_eq!(shell.version(), 0);
    shell.dispatch(Event::ConnectLocal).unwrap();
    assert_eq!(shell.version(), 1);
    assert!(matches!(shell.model().local, paperclip_desktop_lib::flow::Local::Failed { .. }));
    shell.dispatch(Event::ConnectRemote("https://example.com".into())).unwrap();
    assert_eq!(shell.dispatch(Event::ConnectLocal), Err(Rejection::Busy));
}

#[test]
fn rejected_dispatch_does_not_bump_version_and_snapshot_matrix() {
    let shell = Shell::new(History::in_memory(), exec());
    shell.dispatch(Event::ConnectRemote("https://example.com".into())).unwrap();
    let version = shell.version();
    assert_eq!(shell.dispatch(Event::ConnectLocal), Err(Rejection::Busy));
    assert_eq!(shell.version(), version);
    assert!(shell.snapshot("main").is_some());
    let model = shell.model();
    assert!(snapshot_for("servers", &model).is_some());
    assert_eq!(snapshot_for("main", &paperclip_desktop_lib::flow::Model { main_on_shell: false, ..model }), None);
}

#[test]
fn persisted_settings_load_save_and_snapshot() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let settings_file = SettingsFile::at(&path);
    settings_file.save(&paperclip_desktop_lib::settings::Settings { auto_start_local: false, stop_local_on_close: true });
    let shell = Shell::with_settings(History::in_memory(), settings_file, exec());
    assert!(!shell.model().settings.auto_start_local);
    assert!(shell.model().settings.stop_local_on_close);
    assert_eq!(shell.snapshot("servers").unwrap().tab, "servers");
    assert!(!shell.snapshot("servers").unwrap().settings.auto_start_local);
    shell.dispatch(Event::UpdateSettings(SettingsPatch { auto_start_local: Some(true), stop_local_on_close: Some(false) })).unwrap();
    let saved = SettingsFile::at(&path).load();
    assert!(saved.auto_start_local);
    assert!(!saved.stop_local_on_close);
    assert_eq!(shell.snapshot("servers").unwrap().settings, saved);
    shell.dispatch(Event::SetTab(Tab::Settings)).unwrap();
    assert_eq!(shell.snapshot("servers").unwrap().tab, "settings");
}

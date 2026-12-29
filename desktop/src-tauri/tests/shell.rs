use std::sync::{Arc, Mutex};

use paperclip_desktop_lib::flow::{Effect, Event, Model, Rejection, ShutdownPlan, Tab};
use paperclip_desktop_lib::history::History;
use paperclip_desktop_lib::host::describe_plan;
use paperclip_desktop_lib::settings::{Settings, SettingsFile, SettingsPatch};
use paperclip_desktop_lib::shell::{snapshot_for, CommandError, Exec, Shell};
use tempfile::tempdir;

struct FakeExec { deferred: Arc<Mutex<Vec<Effect>>> }
impl Exec for FakeExec {
    fn run_immediate(&self, effect: Effect, _model: &Model) -> Vec<Event> {
        match effect { Effect::SpawnLocal => vec![Event::LocalFailed("failed".into(), vec!["detail".into()])], _ => vec![] }
    }
    fn run_deferred(&self, effect: Effect) { self.deferred.lock().unwrap().push(effect); }
}

struct RecordingExec { immediate: Arc<Mutex<Vec<Effect>>> }
impl Exec for RecordingExec {
    fn run_immediate(&self, effect: Effect, _model: &Model) -> Vec<Event> {
        self.immediate.lock().unwrap().push(effect);
        Vec::new()
    }

    fn run_deferred(&self, _effect: Effect) {}
}

fn exec() -> Arc<FakeExec> { Arc::new(FakeExec { deferred: Arc::new(Mutex::new(Vec::new())) }) }

#[test]
fn rejection_maps_to_the_ipc_error_kind() {
    assert_eq!(CommandError::from(Rejection::Busy).kind, "busy");
    assert_eq!(CommandError::from(Rejection::Closing).kind, "closing");
}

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

fn shell_close_effects(settings: Settings, starting: bool) -> Vec<Effect> {
    let dir = tempdir().unwrap();
    let settings_path = dir.path().join("settings.json");
    let settings_file = SettingsFile::at(&settings_path);
    if settings != Settings::default() {
        settings_file.save(&settings);
    }
    let immediate = Arc::new(Mutex::new(Vec::new()));
    let shell = Shell::with_settings(
        History::in_memory(),
        settings_file,
        Arc::new(RecordingExec { immediate: immediate.clone() }),
    );
    shell.dispatch(Event::ConnectLocal).unwrap();
    if !starting {
        shell.dispatch(Event::LocalReady { url: "http://127.0.0.1:3742".into() }).unwrap();
    }
    shell.dispatch(Event::CloseRequested).unwrap();
    let effects = immediate.lock().unwrap().clone();
    effects
}

#[test]
fn default_settings_produce_a_stop_plan_through_the_shell() {
    let expected = Effect::BeginShutdown(ShutdownPlan { stop_own_server: true, detach_own_server: false });
    for starting in [true, false] {
        assert!(shell_close_effects(Settings::default(), starting).contains(&expected));
    }
    let detached = Effect::BeginShutdown(ShutdownPlan { stop_own_server: false, detach_own_server: true });
    assert!(shell_close_effects(Settings { auto_start_local: true, stop_local_on_close: false }, true).contains(&detached));
}

#[test]
fn describe_plan_names_setting_and_defaults_have_expected_summary() {
    assert!(describe_plan(ShutdownPlan { stop_own_server: true, detach_own_server: false }).contains("stopLocalOnClose is on"));
    assert!(describe_plan(ShutdownPlan { stop_own_server: false, detach_own_server: true }).contains("stopLocalOnClose is off"));
    assert!(describe_plan(ShutdownPlan::default()).contains("no local server"));
    assert_eq!(Settings::default().summary(), "autoStartLocal=true, stopLocalOnClose=true");
}

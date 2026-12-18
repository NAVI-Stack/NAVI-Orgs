use std::sync::{Arc, Mutex};
use paperclip_desktop_lib::flow::{Effect, Event, Model, Rejection};
use paperclip_desktop_lib::history::History;
use paperclip_desktop_lib::shell::{snapshot_for, Exec, Shell};

struct FakeExec { deferred: Arc<Mutex<Vec<Effect>>> }
impl Exec for FakeExec {
    fn run_immediate(&self, effect: Effect, _model: &Model) -> Vec<Event> {
        match effect { Effect::SpawnLocal => vec![Event::LocalFailed("failed".into(), vec!["detail".into()])], _ => vec![] }
    }
    fn run_deferred(&self, effect: Effect) { self.deferred.lock().unwrap().push(effect); }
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
    let shell = Shell::new(History::in_memory(), Arc::new(FakeExec { deferred: Arc::new(Mutex::new(Vec::new())) }));
    shell.dispatch(Event::ConnectRemote("https://example.com".into())).unwrap();
    let version = shell.version();
    assert_eq!(shell.dispatch(Event::ConnectLocal), Err(Rejection::Busy));
    assert_eq!(shell.version(), version);
    assert!(shell.snapshot("main").is_some());
    let model = shell.model();
    assert!(snapshot_for("servers", &model).is_some());
    assert_eq!(snapshot_for("main", &paperclip_desktop_lib::flow::Model { main_on_shell: false, ..model }), None);
}

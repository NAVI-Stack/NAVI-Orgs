use paperclip_desktop_lib::flow::*;
use paperclip_desktop_lib::history::{History, Target};

fn h() -> History { History::in_memory() }
fn apply(m: &mut Model, e: Event) -> Vec<Effect> { paperclip_desktop_lib::flow::apply(m, e, &h()).unwrap() }

#[test]
fn launch_decisions_and_remote_connection() {
    let mut m = Model::new();
    assert!(apply(&mut m, Event::Launch(None)).is_empty());
    assert_eq!(m.view, View::Manager);
    let effects = apply(&mut m, Event::ConnectRemote("https://example.com".into()));
    assert!(effects.contains(&Effect::StartCheck(1, "https://example.com".into())));
    assert_eq!(m.view, View::Connecting(Target::Remote("https://example.com".into())));
    apply(&mut m, Event::CheckOk(1));
    assert_eq!(m.view, View::Connected);
    assert!(!m.main_on_shell);
}

#[test]
fn busy_and_closing_reject_without_mutation() {
    let mut m = Model::new();
    apply(&mut m, Event::ConnectRemote("https://one.example".into()));
    let before = m.clone();
    assert_eq!(paperclip_desktop_lib::flow::apply(&mut m, Event::ConnectLocal, &h()), Err(Rejection::Busy));
    assert_eq!(m, before);
    apply(&mut m, Event::CloseRequested);
    let before = m.clone();
    assert_eq!(paperclip_desktop_lib::flow::apply(&mut m, Event::AddServer(Ok("https://two.example".into())), &h()), Err(Rejection::Closing));
    assert_eq!(m, before);
}

#[test]
fn stale_checks_and_remove_do_not_restore_entry() {
    let mut m = Model::new();
    apply(&mut m, Event::ConnectRemote("https://example.com".into()));
    apply(&mut m, Event::Remove("https://example.com".into()));
    assert!(matches!(m.op, Some(Op { removed: true, .. })));
    apply(&mut m, Event::CheckOk(999));
    assert!(m.op.is_some());
    let effects = apply(&mut m, Event::CheckOk(1));
    assert!(!effects.contains(&Effect::Record(Target::Remote("https://example.com".into()))));
}

#[test]
fn local_start_close_and_found_database_prompt() {
    let mut m = Model::new();
    let effects = apply(&mut m, Event::ConnectLocal);
    assert!(effects.contains(&Effect::SpawnLocal));
    let mut starting = Model::new();
    apply(&mut starting, Event::ConnectLocal);
    assert!(apply(&mut starting, Event::ConnectLocal).iter().all(|e| *e != Effect::SpawnLocal));
    let close = apply(&mut starting, Event::CloseRequested);
    assert!(close.iter().any(|e| matches!(e, Effect::HideMain)));
    let mut found = Model::new();
    apply(&mut found, Event::LocalReady { url: "http://127.0.0.1:1".into(), db: Db::Found { pid: 42, data_dir: "data".into() } });
    apply(&mut found, Event::CloseRequested);
    apply(&mut found, Event::LocalExited(None));
    let effects = apply(&mut found, Event::CloseAnswer(true));
    assert!(effects.iter().any(|e| matches!(e, Effect::BeginShutdown(ShutdownPlan { found_db: Some(FoundDb { pid: 42, .. }), .. }))));
}

#[test]
fn window_and_form_lifecycle() {
    let mut m = Model::new();
    apply(&mut m, Event::AddServer(Err(paperclip_desktop_lib::server_url::InvalidUrl)));
    assert_eq!(m.form_error, Some(FormError::InvalidUrl));
    apply(&mut m, Event::ShowServers);
    assert_eq!(m.form_error, None);
    apply(&mut m, Event::ConnectLocal);
    apply(&mut m, Event::LocalReady { url: "http://127.0.0.1:1".into(), db: Db::App });
    apply(&mut m, Event::ShowServers);
    assert_eq!(m.servers_window, ServersWindow::Opening { close_on_open: false });
    apply(&mut m, Event::ShowServers);
    assert!(apply(&mut m, Event::ServersWindowOpened).contains(&Effect::CloseServersWindow) == false);
}

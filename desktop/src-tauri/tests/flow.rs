use paperclip_desktop_lib::flow::*;
use paperclip_desktop_lib::history::{History, Target};
use paperclip_desktop_lib::settings::SettingsPatch;

fn h() -> History { History::in_memory() }
fn apply(m: &mut Model, e: Event) -> Vec<Effect> { paperclip_desktop_lib::flow::apply(m, e, &h()).unwrap() }

#[test]
fn launch_defaults_and_auto_start_setting() {
    let mut local = Model::new();
    let effects = apply(&mut local, Event::Launch(Some(Target::Local)));
    assert!(effects.contains(&Effect::SpawnLocal));
    assert_eq!(local.view, View::Starting);

    let mut disabled = Model::new();
    disabled.settings.auto_start_local = false;
    let effects = apply(&mut disabled, Event::Launch(Some(Target::Local)));
    assert!(effects.is_empty());
    assert_eq!(disabled.view, View::Manager);
    assert_eq!(disabled.local, Local::Stopped);

    let mut remote = Model::new();
    remote.settings.auto_start_local = false;
    let effects = apply(&mut remote, Event::Launch(Some(Target::Remote("https://example.com".into()))));
    assert!(effects.contains(&Effect::StartCheck(1, "https://example.com".into())));
    assert!(matches!(remote.view, View::Connecting(Target::Remote(_))));

    let mut empty = Model::new();
    assert!(apply(&mut empty, Event::Launch(None)).is_empty());
    assert_eq!(empty.view, View::Manager);
}

#[test]
fn connect_local_while_starting_does_not_spawn_again() {
    let mut m = Model::new();
    let first = apply(&mut m, Event::ConnectLocal);
    assert_eq!(first, vec![Effect::SpawnLocal]);
    assert_eq!(m.local, Local::Starting);
    assert!(apply(&mut m, Event::ConnectLocal).is_empty());
    assert_eq!(m.local, Local::Starting);
    let close = apply(&mut m, Event::CloseRequested);
    assert!(close.contains(&Effect::BeginShutdown(ShutdownPlan { stop_own_server: true, detach_own_server: false })));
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
fn close_found_server_exits_without_prompt_or_shutdown() {
    let mut m = Model::new();
    apply(&mut m, Event::ConnectLocal);
    apply(&mut m, Event::LocalFound { url: "http://127.0.0.1:1".into(), pid: 42 });
    let effects = apply(&mut m, Event::CloseRequested);
    assert!(effects.contains(&Effect::HideMain));
    assert!(effects.contains(&Effect::Exit));
    assert!(!effects.iter().any(|effect| matches!(effect, Effect::BeginShutdown(_))));
}

#[test]
fn close_app_server_stops_by_default_and_can_detach() {
    let mut app_owned = Model::new();
    apply(&mut app_owned, Event::ConnectLocal);
    apply(&mut app_owned, Event::LocalReady { url: "http://127.0.0.1:1".into() });
    let effects = apply(&mut app_owned, Event::CloseRequested);
    assert!(effects.contains(&Effect::BeginShutdown(ShutdownPlan { stop_own_server: true, detach_own_server: false })));

    let mut detached = Model::new();
    detached.settings.stop_local_on_close = false;
    apply(&mut detached, Event::ConnectLocal);
    apply(&mut detached, Event::LocalReady { url: "http://127.0.0.1:1".into() });
    let effects = apply(&mut detached, Event::CloseRequested);
    assert!(effects.contains(&Effect::BeginShutdown(ShutdownPlan { stop_own_server: false, detach_own_server: true })));
}

#[test]
fn close_starting_uses_stop_or_detach_setting_and_close_is_idempotent() {
    let mut stopping = Model::new();
    apply(&mut stopping, Event::ConnectLocal);
    let effects = apply(&mut stopping, Event::CloseRequested);
    assert!(effects.contains(&Effect::HideMain));
    assert!(effects.contains(&Effect::BeginShutdown(ShutdownPlan { stop_own_server: true, detach_own_server: false })));
    assert!(apply(&mut stopping, Event::CloseRequested).is_empty());

    let mut detached = Model::new();
    detached.settings.stop_local_on_close = false;
    apply(&mut detached, Event::ConnectLocal);
    let effects = apply(&mut detached, Event::CloseRequested);
    assert!(effects.contains(&Effect::BeginShutdown(ShutdownPlan { stop_own_server: false, detach_own_server: true })));

    let mut stopped = Model::new();
    let effects = apply(&mut stopped, Event::CloseRequested);
    assert!(effects.contains(&Effect::Exit));
    assert!(!effects.iter().any(|effect| matches!(effect, Effect::BeginShutdown(_))));
}

#[test]
fn found_server_exit_returns_to_shell_recovery_view() {
    let mut m = Model::new();
    apply(&mut m, Event::ConnectLocal);
    apply(&mut m, Event::LocalFound { url: "http://127.0.0.1:1".into(), pid: 42 });
    let effects = apply(&mut m, Event::LocalExited(None));
    assert!(effects.contains(&Effect::ShowShellPage));
    assert!(m.main_on_shell);
    assert_eq!(m.current, None);
    assert_eq!(m.view, View::Unreachable { target: Target::Local, reason: FailureReason::LocalStopped });
}

#[test]
fn settings_and_tabs_update_and_ignore_after_close() {
    let mut m = Model::new();
    let effects = apply(&mut m, Event::UpdateSettings(SettingsPatch { auto_start_local: Some(false), stop_local_on_close: None }));
    assert_eq!(m.settings.auto_start_local, false);
    assert!(effects.contains(&Effect::SaveSettings(m.settings)));
    assert!(apply(&mut m, Event::UpdateSettings(SettingsPatch { auto_start_local: Some(false), stop_local_on_close: None })).is_empty());

    apply(&mut m, Event::AddServer(Err(paperclip_desktop_lib::server_url::InvalidUrl)));
    apply(&mut m, Event::ShowSettings);
    assert_eq!(m.view, View::Manager);
    assert_eq!(m.tab, Tab::Settings);
    assert_eq!(m.form_error, None);

    apply(&mut m, Event::ConnectLocal);
    apply(&mut m, Event::LocalReady { url: "http://127.0.0.1:1".into() });
    let effects = apply(&mut m, Event::ShowSettings);
    assert!(effects.contains(&Effect::OpenServersWindow));
    assert_eq!(m.tab, Tab::Settings);
    let effects = apply(&mut m, Event::ShowServers);
    assert!(effects.contains(&Effect::FocusServersWindow));
    assert_eq!(m.tab, Tab::Servers);
    apply(&mut m, Event::SetTab(Tab::Settings));
    assert_eq!(m.tab, Tab::Settings);

    apply(&mut m, Event::CloseRequested);
    let tab = m.tab;
    assert!(apply(&mut m, Event::ShowServers).is_empty());
    assert!(apply(&mut m, Event::ShowSettings).is_empty());
    assert!(apply(&mut m, Event::SetTab(Tab::Servers)).is_empty());
    assert_eq!(m.tab, tab);
}

#[test]
fn window_and_form_lifecycle() {
    let mut m = Model::new();
    apply(&mut m, Event::AddServer(Err(paperclip_desktop_lib::server_url::InvalidUrl)));
    assert_eq!(m.form_error, Some(FormError::InvalidUrl));
    apply(&mut m, Event::ShowServers);
    assert_eq!(m.form_error, None);
    apply(&mut m, Event::ConnectLocal);
    apply(&mut m, Event::LocalReady { url: "http://127.0.0.1:1".into() });
    apply(&mut m, Event::ShowServers);
    assert_eq!(m.servers_window, ServersWindow::Opening { close_on_open: false });
    apply(&mut m, Event::ShowServers);
    assert!(apply(&mut m, Event::ServersWindowOpened).is_empty());
}

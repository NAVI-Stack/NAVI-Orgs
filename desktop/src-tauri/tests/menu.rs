use paperclip_desktop_lib::flow::Event;
use paperclip_desktop_lib::menu::{event_for, event_for_args};

#[test]
fn menu_ids_map_to_their_shell_events() {
    assert_eq!(event_for("servers"), Some(Event::ShowServers));
    assert_eq!(event_for("settings"), Some(Event::ShowSettings));
    assert_eq!(event_for("unknown"), None);
}

#[test]
fn second_launch_flags_map_to_the_first_flag_only() {
    assert_eq!(event_for_args(&["exe".into(), "--servers".into()]), Some(Event::ShowServers));
    assert_eq!(event_for_args(&["exe".into(), "--settings".into()]), Some(Event::ShowSettings));
    assert_eq!(event_for_args(&["--servers".into()]), None);
    assert_eq!(event_for_args(&["exe".into()]), None);
    assert_eq!(event_for_args(&["exe".into(), "--settings".into(), "--servers".into()]), Some(Event::ShowSettings));
}

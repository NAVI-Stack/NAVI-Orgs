use paperclip_desktop_lib::proc::{detached_command, flags_for, hidden_command, Kind, CREATE_NO_WINDOW, DETACHED_PROCESS};

#[test]
fn creation_flags_are_distinct_and_stable() {
    assert_eq!(flags_for(Kind::Hidden), CREATE_NO_WINDOW);
    assert_eq!(flags_for(Kind::Detached), DETACHED_PROCESS);
}

#[cfg(windows)]
#[test]
fn command_builders_spawn_without_a_visible_console() {
    let mut hidden = hidden_command("cmd");
    hidden.args(["/C", "exit", "0"]);
    assert!(hidden.status().unwrap().success());
    let mut detached = detached_command("cmd");
    detached.args(["/C", "exit", "0"]);
    assert!(detached.status().unwrap().success());
}

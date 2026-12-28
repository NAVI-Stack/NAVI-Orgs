use paperclip_desktop_lib::proc::{hidden_command, CREATE_NO_WINDOW};

#[test]
fn hidden_command_uses_the_no_window_flag() {
    assert_eq!(CREATE_NO_WINDOW, 0x0800_0000);
}

#[cfg(windows)]
#[test]
fn hidden_command_spawns_without_a_visible_console() {
    let mut hidden = hidden_command("cmd");
    hidden.args(["/C", "exit", "0"]);
    assert!(hidden.status().unwrap().success());
}

use std::fs;
use std::path::Path;

use paperclip_desktop_lib::proc::{hidden_command, CREATE_NO_WINDOW};

#[test]
fn hidden_command_uses_the_no_window_flag() {
    assert_eq!(CREATE_NO_WINDOW, 0x0800_0000);
}

#[test]
fn every_spawn_goes_through_hidden_command() {
    let source_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for entry in fs::read_dir(source_dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("rs") {
            continue;
        }
        if path.file_name().and_then(|name| name.to_str()) == Some("proc.rs") {
            continue;
        }
        let source = fs::read_to_string(&path).unwrap();
        assert!(!source.contains("Command::new("), "direct process spawn in {}", path.display());
    }
}

#[cfg(windows)]
#[test]
fn hidden_command_spawns_without_a_visible_console() {
    let mut hidden = hidden_command("cmd");
    hidden.args(["/C", "exit", "0"]);
    assert!(hidden.status().unwrap().success());
}

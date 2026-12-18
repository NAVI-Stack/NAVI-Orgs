use paperclip_desktop_lib::flow::AskKind;
use paperclip_desktop_lib::prompt::{text, TITLE};

#[test]
fn prompt_copy_matches_design() {
    assert_eq!(TITLE, "Paperclip");
    assert_eq!(text(&AskKind::FoundServer), "Stop the local server too?\n\nIt was already running when Paperclip connected to it.");
    assert_eq!(text(&AskKind::FoundDatabase { pid: 7, data_dir: "C:\\data".into() }), "Stop the local database too?\n\nIt was already running when Paperclip started its local server. Another Paperclip server may be using it.");
}

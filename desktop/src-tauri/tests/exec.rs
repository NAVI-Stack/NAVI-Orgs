use paperclip_desktop_lib::exec::shell_page_url;

#[cfg(windows)]
#[test]
fn shell_page_url_uses_tauri_localhost_not_about_blank() {
    assert_eq!(shell_page_url(false).as_str(), "http://tauri.localhost/");
    assert_eq!(shell_page_url(true).as_str(), "https://tauri.localhost/");
    assert!(!shell_page_url(false).as_str().contains("about:blank"));
}

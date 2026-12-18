use paperclip_desktop_lib::server_url::{host_of, normalize, InvalidUrl, MAX_INPUT_LEN};

#[test]
fn normalizes_http_https_and_drops_path() {
    assert_eq!(normalize(" example.com/a?q=1 ").unwrap(), "https://example.com");
    assert_eq!(normalize("http://example.com/path").unwrap(), "http://example.com");
    assert_eq!(host_of("https://example.com:8443"), "example.com:8443");
}

#[test]
fn rejects_invalid_inputs_and_credentials() {
    for value in ["", "ftp://example.com", "https://", "https://user:pass@example.com"] {
        assert_eq!(normalize(value), Err(InvalidUrl), "{value}");
    }
    assert_eq!(normalize(&"a".repeat(MAX_INPUT_LEN + 1)), Err(InvalidUrl));
}

#[test]
fn origins_are_duplicate_keys() {
    assert_eq!(normalize("example.com/one"), normalize("https://example.com/two"));
    assert_ne!(normalize("http://example.com"), normalize("https://example.com"));
}

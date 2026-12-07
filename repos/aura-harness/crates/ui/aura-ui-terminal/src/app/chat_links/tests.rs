use super::is_openable_url;

#[test]
fn only_web_and_mail_links_open() {
    for url in [
        "https://example.com",
        "http://localhost:8080/a?b=1",
        "HTTPS://EXAMPLE.COM/",
        "mailto:dev@example.com",
        "https://x.dev/a%20b?first=1&second=2",
    ] {
        assert!(is_openable_url(url), "{url}");
    }
    for url in [
        "file:///etc/passwd",
        "/etc/passwd",
        "src/lib.rs",
        "javascript:alert(1)",
        "ssh://host",
        "vscode://file/x",
        "https://",
        "mailto:",
        "https://x.dev/a b",
        "https://x.dev/\n",
        "",
    ] {
        assert!(!is_openable_url(url), "{url:?}");
    }
}

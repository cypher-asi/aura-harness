//! Best-effort system browser launch for sign-in URLs.

/// Ask the OS to open `url`. Returns `false` when no opener could be
/// started; callers always print the URL as well.
#[must_use]
pub fn open_browser(url: &str) -> bool {
    if std::env::var_os("AURA_NO_BROWSER").is_some() {
        return false;
    }
    open_sign_in_url(url, launch)
}

fn open_sign_in_url(url: &str, open: impl FnOnce(&str) -> bool) -> bool {
    let Ok(url) = url::Url::parse(url) else {
        return false;
    };
    matches!(url.scheme(), "https" | "http") && open(url.as_str())
}

#[cfg(windows)]
fn launch(url: &str) -> bool {
    use winsafe::{co, prelude::*, HWND};

    // cmd /C start interprets '&' in OAuth queries as a command separator.
    // Pass the entire URL directly to the default browser's registered handler.
    HWND::NULL
        .ShellExecute("open", url, None, None, co::SW::SHOWNORMAL)
        .is_ok()
}

#[cfg(not(windows))]
fn launch(url: &str) -> bool {
    use std::process::{Command, Stdio};

    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    Command::new(opener)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::open_sign_in_url;

    const QUERY: &str = "response_type=code&client_id=demo\
                   &redirect_uri=http%3A%2F%2Flocalhost%3A1455%2Fauth%2Fcallback\
                   &scope=openid+profile&code_challenge=demo&code_challenge_method=S256\
                   &state=a%26b&nonce=demo&id_token_add_organizations=true\
                   &codex_cli_simplified_flow=true&originator=demo";

    #[test]
    fn passes_the_entire_oauth_query_to_the_opener() {
        let url = format!("https://example.invalid/authorize?{QUERY}");
        assert!(open_sign_in_url(&url, |received| received == url));
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "opens the default browser against a temporary loopback server"]
    async fn windows_browser_preserves_oauth_query() {
        use axum::{extract::RawQuery, routing::get, Router};
        use std::time::Duration;

        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let url = format!(
            "http://{}/authorize?{QUERY}",
            listener.local_addr().unwrap()
        );
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        let app = Router::new().route(
            "/authorize",
            get(move |RawQuery(query): RawQuery| async move {
                let _ = tx.send(query).await;
                "Aura browser test complete. No account was accessed. You can close this tab."
            }),
        );
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        assert!(super::open_browser(&url));
        let received = tokio::time::timeout(Duration::from_secs(20), rx.recv())
            .await
            .unwrap();
        assert_eq!(received.flatten().as_deref(), Some(QUERY));
    }

    #[test]
    fn does_not_open_files_or_other_protocols() {
        for url in ["file:///example", "custom:example", "invalid"] {
            assert!(!open_sign_in_url(url, |_| panic!("unexpected launch")));
        }
    }
}

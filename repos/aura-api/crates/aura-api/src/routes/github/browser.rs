//! The browser's side of connecting: `GET /v1/github/callback`, where
//! GitHub sends the user back, and `POST /v1/github/confirm`, the confirm
//! page's form. Both answer small HTML pages that load nothing, can't be
//! framed and post only to aura-api ([`page`]).

use crate::github::connect::CallbackError;
use crate::github::{GithubLink, GithubService, Pending, SealError};
use crate::state::AppState;
use axum::extract::rejection::{FormRejection, QueryRejection};
use axum::extract::{Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Form;
use serde::Deserialize;
use std::fmt::Write as _;

/// The pages' Content-Security-Policy: nothing loads, inline style
/// only, forms post to aura-api alone.
pub const PAGE_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'";

const STYLE: &str = "body{font-family:system-ui,sans-serif;max-width:40rem;margin:3rem auto;\
padding:0 1rem;line-height:1.5}button{font-size:1rem;padding:.5rem 1.5rem}code{font-size:.95em}";

/// What GitHub sends back.
#[derive(Deserialize)]
pub(in crate::routes) struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    installation_id: Option<String>,
    setup_action: Option<String>,
}

/// The confirm page's form.
#[derive(Deserialize)]
pub(in crate::routes) struct ConfirmForm {
    pending: String,
}

/// GitHub's redirect after installing or authorizing: the confirm page.
pub(in crate::routes) async fn callback(
    State(state): State<AppState>,
    query: Result<Query<CallbackQuery>, QueryRejection>,
) -> Response {
    let Some(github) = state.github.as_ref() else {
        return unavailable();
    };
    let Ok(Query(query)) = query else {
        return page(StatusCode::BAD_REQUEST, "Not a GitHub link", "<p>This link is not one GitHub sent. Run <code>/github connect</code> in Aura again.</p>");
    };
    let now = aura_zauth::unix_now();
    let connect = match github.open_state(query.state.as_deref().unwrap_or_default(), now) {
        Ok(connect) => connect,
        Err(why) => return seal_refused(why),
    };
    let Some(code) = query.code.filter(|code| !code.is_empty()) else {
        if query.setup_action.as_deref() == Some("request") {
            return page(StatusCode::OK, "Sent for approval", "<p>Your request to install the Aura app was sent to the owner for approval. Run <code>/github connect</code> again after they approve it.</p>");
        }
        return page(StatusCode::BAD_REQUEST, "No authorization", "<p>GitHub sent no authorization code. Run <code>/github connect</code> in Aura again.</p>");
    };
    let installation_id = match query.installation_id.as_deref().map(str::parse::<u64>) {
        None => None,
        Some(Ok(id)) => Some(id),
        Some(Err(_)) => {
            return page(
                StatusCode::BAD_REQUEST,
                "Not a GitHub link",
                "<p>The installation in this link is not valid.</p>",
            );
        }
    };
    match github.gather(&connect, &code, installation_id, now).await {
        Ok(pending) => confirm_page(github, &pending),
        Err(CallbackError::ForeignInstallation) => page(StatusCode::FORBIDDEN, "Not your installation", "<p>That installation of the Aura app is not one your GitHub account can see. Run <code>/github connect</code> in Aura again.</p>"),
        Err(CallbackError::Github(error)) => {
            tracing::warn!(%error, "the GitHub callback failed");
            page(StatusCode::BAD_GATEWAY, "GitHub failed", "<p>GitHub refused or didn't answer. Run <code>/github connect</code> in Aura again.</p>")
        }
    }
}

/// The confirm page's form: keep the link.
pub(in crate::routes) async fn confirm(
    State(state): State<AppState>,
    form: Result<Form<ConfirmForm>, FormRejection>,
) -> Response {
    let Some(github) = state.github.as_ref() else {
        return unavailable();
    };
    let Ok(Form(form)) = form else {
        return page(StatusCode::BAD_REQUEST, "Not a confirmation", "<p>This is not the confirm page's form. Run <code>/github connect</code> in Aura again.</p>");
    };
    let pending = match github.open_pending(&form.pending, aura_zauth::unix_now()) {
        Ok(pending) => pending,
        Err(why) => return seal_refused(why),
    };
    let link = GithubLink {
        github_user_id: pending.github_user_id,
        login: pending.login.clone(),
        linked_at_ms: crate::routes::hub::now_ms(),
        repos: pending.repos.clone(),
    };
    if let Err(error) = state.github_links.put(pending.tenant(), &link).await {
        tracing::error!(%error, "a GitHub link could not be kept");
        return page(
            StatusCode::SERVICE_UNAVAILABLE,
            "Not connected",
            "<p>The link could not be saved. Go back and press Connect again.</p>",
        );
    }
    tracing::info!(
        github_user_id = link.github_user_id,
        repos = link.repos.len(),
        "GitHub account linked"
    );
    page(
        StatusCode::OK,
        "Connected",
        &format!(
            "<p>Connected GitHub @{}. Go back to Aura.</p>",
            escape(&link.login)
        ),
    )
}

/// The page asking the user to confirm the link.
fn confirm_page(github: &GithubService, pending: &Pending) -> Response {
    let Ok(sealed) = github.seal_pending(pending) else {
        return page(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Not connected",
            "<p>The confirmation could not be made. Run <code>/github connect</code> again.</p>",
        );
    };
    let mut body = format!(
        "<h1>Connect GitHub @{} to Aura account {}?</h1>",
        escape(&pending.login),
        escape(&pending.zos_user_id)
    );
    if pending.repos.is_empty() {
        body.push_str("<p>The Aura app reaches none of your repositories yet; install it on one, then run <code>/github connect</code> again.</p>");
    } else {
        body.push_str("<p>Aura can push to these repositories while you can:</p><ul>");
        for repo in &pending.repos {
            let _ = write!(
                body,
                "<li>{} ({})</li>",
                escape(&repo.full_name),
                escape(&repo.permission)
            );
        }
        body.push_str("</ul>");
    }
    let _ = write!(
        body,
        "<form method=\"post\" action=\"/v1/github/confirm\">\
         <input type=\"hidden\" name=\"pending\" value=\"{}\">\
         <button type=\"submit\">Connect</button></form>\
         <p>Not you, or not now? Close this page.</p>",
        escape(&sealed)
    );
    page(StatusCode::OK, "Connect GitHub to Aura", &body)
}

fn seal_refused(why: SealError) -> Response {
    let text = match why {
        SealError::Bad => {
            "<p>This link is not valid. Run <code>/github connect</code> in Aura again.</p>"
        }
        SealError::Expired => {
            "<p>This link has expired. Run <code>/github connect</code> in Aura again.</p>"
        }
    };
    page(StatusCode::BAD_REQUEST, "Link not valid", text)
}

fn unavailable() -> Response {
    page(
        StatusCode::SERVICE_UNAVAILABLE,
        "GitHub unavailable",
        "<p>GitHub isn't set up on this server.</p>",
    )
}

/// An HTML page of `body` (already escaped), titled `title`, with the
/// headers every page carries.
#[must_use]
pub fn page(status: StatusCode, title: &str, body: &str) -> Response {
    let html = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width\">\
         <title>{} · Aura</title><style>{STYLE}</style></head><body><main>{body}</main></body></html>",
        escape(title)
    );
    let headers = [
        (
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/html; charset=utf-8"),
        ),
        (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        (
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(PAGE_CSP),
        ),
        (header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY")),
        (
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ),
        (
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        ),
    ];
    (status, headers, html).into_response()
}

/// `text` safe in HTML text and attribute values.
#[must_use]
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_is_escaped() {
        assert_eq!(
            escape(r#"<a href="x">'&'</a>"#),
            "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;"
        );
    }

    #[test]
    fn a_page_cant_be_framed_or_cached_and_loads_nothing() {
        let response = page(StatusCode::OK, "<t>", "<p>hi</p>");
        let headers = response.headers();
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        assert_eq!(headers[header::CONTENT_SECURITY_POLICY], PAGE_CSP);
        assert_eq!(headers[header::X_FRAME_OPTIONS], "DENY");
        assert!(headers[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/html"));
    }
}

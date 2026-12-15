//! Resolve a user-clicked queue destination by GitHub object identity. The
//! recorded slug and branch are intentionally not inputs, even as a fallback.

use super::{client, gh, Api};
use crate::event_loop::LoopState;
use aura_ui::{events::ChannelCommand, UiCommand};
use serde_json::{json, Value};

const QUERY: &str = "query($id:ID!) { node(id:$id) { id __typename ... on Commit { url } ... on PullRequest { url } } }";

pub(in crate::event_loop) fn resolve_queue_page(state: &LoopState<'_>, request: String) {
    let commands = state.commands.clone();
    tokio::spawn(async move {
        let url = resolve(&request).await;
        let reply = ChannelCommand::QueuePage { request, url };
        let _ = commands.send(UiCommand::Channel(reply)).await;
    });
}

async fn resolve(request: &str) -> Option<String> {
    let (kind, id) = request.strip_prefix("aura-github:")?.split_once(':')?;
    if !matches!(kind, "pr" | "commit")
        || id.len() > 256
        || id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_+/=".contains(&b))
    {
        return None;
    }
    let body = if let Some(token) = Api::from_env().token {
        client()
            .ok()?
            .post("https://api.github.com/graphql")
            .bearer_auth(token)
            .json(&json!({"query": QUERY, "variables": {"id": id}}))
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?
            .json::<Value>()
            .await
            .ok()?
    } else {
        let body = gh(&[
            "api",
            "graphql",
            "--hostname",
            "github.com",
            "-f",
            &format!("query={QUERY}"),
            "-f",
            &format!("id={id}"),
        ])
        .await
        .ok()?;
        serde_json::from_str(&body).ok()?
    };
    verified_url(&body, id, kind)
}

/// Even the answer from the provider must describe the requested object,
/// not a repository home page, sign-in page, mutable ref, or other host.
fn verified_url(body: &Value, id: &str, kind: &str) -> Option<String> {
    let node = body.pointer("/data/node")?;
    let url = node.get("url")?.as_str()?;
    let parts: Vec<_> = url
        .strip_prefix("https://github.com/")?
        .split('/')
        .collect();
    let [owner, repo, path, key] = parts.as_slice() else {
        return None;
    };
    let part = |s: &str| {
        !s.is_empty()
            && s != "."
            && s != ".."
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    let matches = match (kind, node.get("__typename")?.as_str()?, *path) {
        ("pr", "PullRequest", "pull") => {
            key.parse::<u64>().is_ok_and(|n| n > 0) && key.bytes().all(|b| b.is_ascii_digit())
        }
        ("commit", "Commit", "commit") => {
            key.len() == 40 && key.bytes().all(|b| b.is_ascii_hexdigit())
        }
        _ => false,
    };
    (node.get("id")?.as_str()? == id && matches && part(owner) && part(repo))
        .then(|| url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_page_of_the_recorded_object_only() {
        let url = "https://github.com/new/slug/pull/42";
        let mut answer =
            json!({"data":{"node":{"id":"PR_recorded","__typename":"PullRequest","url":url}}});
        assert_eq!(
            verified_url(&answer, "PR_recorded", "pr").as_deref(),
            Some(url)
        );
        assert_eq!(verified_url(&answer, "PR_rebound", "pr"), None);
        assert_eq!(verified_url(&answer, "PR_recorded", "commit"), None);
        for bad in [
            "https://evil.example/o/r/pull/42",
            "https://github.com/../r/pull/42",
            "https://github.com/o/r/tree/recycled",
        ] {
            answer["data"]["node"]["url"] = json!(bad);
            assert_eq!(verified_url(&answer, "PR_recorded", "pr"), None);
        }
        assert_eq!(
            verified_url(&json!({"data":{"node":null}}), "deleted", "commit"),
            None
        );
    }
}

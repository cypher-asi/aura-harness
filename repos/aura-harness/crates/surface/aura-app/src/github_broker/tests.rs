//! aura-api's refusals as the broker's errors, and its answers as tokens.

use super::*;
use aura_engine_cloud::github::RepoRef;
use serde_json::json;

fn refused(status: u16, code: &str, detail: serde_json::Value) -> HubApiError {
    HubApiError::Refused {
        status,
        code: code.to_string(),
        message: format!("{code} said"),
        detail,
    }
}

#[test]
fn githubs_own_refusals_map_by_code() {
    for asker in [Asker::User, Asker::CloudHub] {
        assert_eq!(
            refusal(&refused(404, codes::NOT_CONNECTED, json!({})), asker),
            BrokerError::NotConnected
        );
        let detail = json!({"install_url": "https://github.com/apps/aura/installations/new"});
        assert_eq!(
            refusal(&refused(404, codes::NOT_INSTALLED, detail), asker),
            BrokerError::NotInstalled {
                install_url: Some("https://github.com/apps/aura/installations/new".into())
            }
        );
        assert_eq!(
            refusal(&refused(404, codes::NOT_INSTALLED, json!({})), asker),
            BrokerError::NotInstalled { install_url: None }
        );
        assert_eq!(
            refusal(&refused(403, codes::NO_ACCESS, json!({})), asker),
            BrokerError::NoAccess {
                message: "GITHUB_NO_ACCESS said".into()
            }
        );
        assert!(matches!(
            refusal(&refused(503, codes::UNAVAILABLE, json!({})), asker),
            BrokerError::Unavailable { message } if message.contains("no GitHub App")
        ));
    }
}

#[test]
fn a_cloud_hub_without_the_github_scope_is_told_where_to_renew_it() {
    let error = refused(403, "INSUFFICIENT_SCOPE", json!({}));
    assert!(matches!(
        refusal(&error, Asker::CloudHub),
        BrokerError::Unavailable { message }
            if message.contains("Renew cloud hub access") && message.contains("right-click")
    ));
    let not_live = refused(401, "HUB_GRANT_NOT_LIVE", json!({}));
    assert!(matches!(
        refusal(&not_live, Asker::CloudHub),
        BrokerError::Unavailable { message } if message.contains("grant it again")
    ));
    for code in ["HUB_UNAUTHORIZED", "HUB_TOKENS_UNAVAILABLE"] {
        let status = if code == "HUB_UNAUTHORIZED" { 401 } else { 503 };
        assert!(matches!(
            refusal(&refused(status, code, json!({})), Asker::CloudHub),
            BrokerError::Unavailable { .. }
        ));
    }
}

#[test]
fn a_refused_sign_in_asks_the_user_to_sign_in_again() {
    let error = refused(401, "UNAUTHORIZED", json!({}));
    assert!(matches!(
        refusal(&error, Asker::User),
        BrokerError::Unavailable { message } if message.contains("aura login")
    ));
}

#[test]
fn transport_and_other_failures_are_failed() {
    for error in [
        HubApiError::Transport("/v1/github/token: timed out".into()),
        HubApiError::Malformed("the GitHub token: missing field".into()),
        refused(502, codes::GITHUB_ERROR, json!({})),
        refused(400, codes::INVALID, json!({})),
    ] {
        assert!(
            matches!(refusal(&error, Asker::User), BrokerError::Failed { .. }),
            "{error}"
        );
    }
}

#[test]
fn an_ask_and_its_token_cross_the_wire_unchanged() {
    let ask = BrokerAsk {
        repo: RepoRef::from_full_name("o/r").unwrap(),
        repository_id: Some(7),
        access: BrokerAccess::Land,
    };
    assert_eq!(
        token_ask(&ask),
        TokenAsk {
            repo: "o/r".into(),
            repository_id: Some(7),
            access: TokenAccess::Land,
        }
    );
    let token = broker_token(MintedToken {
        token: "ghs_secret".into(),
        expires_at_ms: 9,
        repository_id: 7,
        full_name: "o/r".into(),
        workflows: true,
        statuses: false,
    });
    assert_eq!(token.token.as_str(), "ghs_secret");
    assert_eq!((token.repository_id, token.workflows), (7, true));
    assert!(!format!("{token:?}").contains("ghs_secret"));
}

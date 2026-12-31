//! Explicit, read-only provider checks. Ordinary updates use the local plan book.
use super::LoopState;
use aura_auth::{AuthManager, CredentialResolver, ProviderKind};
use aura_core_types::{Plan, PlanUsage};
use aura_ui::UiCommand;
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

/// Publish changes on agent/model switches and on the local timer. No HTTP.
pub(super) async fn sync(
    state: &mut LoopState<'_>,
    readings: &mut Vec<aura_ui::events::PlanUsageView>,
) {
    let next = state.models.usage_views(&state.active.to_hex());
    if *readings != next {
        *readings = next;
        let _ = state
            .commands
            .send(UiCommand::SetPlanUsage(readings.clone()))
            .await;
    }
}

pub(super) fn refresh(state: &LoopState<'_>, link_id: String) {
    let auth = Arc::clone(&state.auth);
    let commands = state.commands.clone();
    tokio::spawn(async move {
        let result = tokio::time::timeout(Duration::from_secs(20), check(&auth, &link_id)).await;
        let ok = matches!(result, Ok(Some(())));
        let _ = commands
            .send(UiCommand::PlanUsageChecked { link_id, ok })
            .await;
    });
}

async fn check(auth: &AuthManager, id: &str) -> Option<()> {
    let owner = auth.owner();
    let link = auth.vault().link_by_id(&owner, id)?;
    let url = match link.provider {
        ProviderKind::Chatgpt => "https://chatgpt.com/backend-api/wham/usage",
        ProviderKind::Claude => "https://api.anthropic.com/api/oauth/usage",
        _ => return None,
    };
    let credential = auth.account_credential(link.provider, id).await.ok()?;
    if auth.owner() != owner || credential.provider != link.provider {
        return None;
    }
    let body = fetch(url, &credential).await?;
    let now = aura_core_types::time::now_ms() / 1000;
    let readings = parse(link.provider, &body, now);
    if readings.is_empty()
        || auth.owner() != owner
        || auth.vault().link_by_id(&owner, id)?.created_at != link.created_at
    {
        return None;
    }
    crate::harness::plan_book().observe(id, &readings, now);
    Some(())
}

async fn fetch(url: &str, credential: &aura_core_auth::InferenceCredential) -> Option<Value> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .ok()?;
    let mut request = client
        .get(url)
        .bearer_auth(&credential.bearer)
        .header("Accept", "application/json");
    for (key, value) in &credential.headers {
        if (credential.provider == ProviderKind::Chatgpt
            && key.eq_ignore_ascii_case("chatgpt-account-id"))
            || (credential.provider == ProviderKind::Claude
                && key.eq_ignore_ascii_case("anthropic-beta"))
        {
            request = request.header(key.as_str(), value.as_str());
        }
    }
    let reply = request.send().await.ok()?;
    if !reply.status().is_success() {
        return None;
    }
    reply.json::<Value>().await.ok()
}

fn parse(provider: ProviderKind, body: &Value, now: u64) -> Vec<PlanUsage> {
    let mut readings = Vec::new();
    match provider {
        ProviderKind::Chatgpt => {
            for key in ["primary_window", "secondary_window"] {
                let value = &body["rate_limit"][key];
                let name = match value["limit_window_seconds"].as_u64() {
                    Some(s) if s > 0 && s.is_multiple_of(60) => {
                        aura_model::plan_usage::window_name(s / 60)
                    }
                    Some(s) if s > 0 => format!("{s}s"),
                    _ => key.trim_end_matches("_window").to_string(),
                };
                let reset = value["reset_at"]
                    .as_u64()
                    .or_else(|| now.checked_add(value["reset_after_seconds"].as_u64()?));
                if let Some(percent) = value["used_percent"].as_f64() {
                    readings.push(reading(Plan::Chatgpt, &name, percent, reset));
                }
            }
        }
        ProviderKind::Claude => {
            for (key, name) in [
                ("five_hour", "5h"),
                ("seven_day", "7d"),
                ("seven_day_opus", "7d_opus"),
                ("seven_day_sonnet", "7d_sonnet"),
            ] {
                let value = &body[key];
                let reset = value["resets_at"]
                    .as_str()
                    .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                    .and_then(|d| u64::try_from(d.timestamp()).ok());
                if let Some(percent) = value["utilization"].as_f64() {
                    readings.push(reading(Plan::Claude, name, percent, reset));
                }
            }
        }
        _ => {}
    }
    readings
        .retain(|r| r.used.is_finite() && r.used >= 0.0 && r.resets_at.is_none_or(|end| end > now));
    readings
}

fn reading(plan: Plan, window: &str, percent: f64, resets_at: Option<u64>) -> PlanUsage {
    PlanUsage {
        plan,
        account: None,
        window: window.into(),
        used: percent / 100.0,
        resets_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn refresh_uses_a_get_for_one_account_and_does_not_follow_redirects() {
        use axum::{http::HeaderMap, response::Redirect, routing::get, Json, Router};
        let app = Router::new()
            .route(
                "/usage",
                get(|headers: HeaderMap| async move {
                    assert_eq!(headers["authorization"], "Bearer fixture");
                    assert_eq!(headers["chatgpt-account-id"], "example");
                    assert!(!headers.contains_key("anthropic-beta"));
                    Json(json!({"rate_limit":{"primary_window":{"used_percent":32}}}))
                }),
            )
            .route("/redirect", get(|| async { Redirect::temporary("/usage") }));
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let credential = aura_core_auth::InferenceCredential {
            provider: ProviderKind::Chatgpt,
            bearer: "fixture".into(),
            headers: vec![
                ("ChatGPT-Account-ID".into(), "example".into()),
                ("anthropic-beta".into(), "omit".into()),
            ],
            system_preamble: None,
        };
        let reply = fetch(&format!("{url}/usage"), &credential).await.unwrap();
        assert_eq!(
            parse(ProviderKind::Chatgpt, &reply, 0),
            [reading(Plan::Chatgpt, "primary", 32.0, None)]
        );
        assert!(fetch(&format!("{url}/redirect"), &credential)
            .await
            .is_none());
        assert!(fetch(&format!("{url}/unavailable"), &credential)
            .await
            .is_none());
        server.abort();
    }

    #[test]
    fn reads_provider_windows_without_treating_missing_data_as_zero() {
        let gpt = json!({"rate_limit":{
            "primary_window":{"used_percent":64, "limit_window_seconds":18000,"reset_after_seconds":20},
            "secondary_window":{"used_percent":20,"limit_window_seconds":604800,"reset_at":900}
        }});
        let readings = parse(ProviderKind::Chatgpt, &gpt, 100);
        assert_eq!(
            readings,
            [
                reading(Plan::Chatgpt, "5h", 64.0, Some(120)),
                reading(Plan::Chatgpt, "7d", 20.0, Some(900))
            ]
        );
        let custom = json!({"rate_limit":{"primary_window":{"used_percent":12,"limit_window_seconds":5400}}});
        assert_eq!(parse(ProviderKind::Chatgpt, &custom, 100)[0].window, "90m");
        let weekly = json!({"five_hour": null, "seven_day":{"utilization":78}});
        assert_eq!(
            parse(ProviderKind::Claude, &weekly, 100),
            [reading(Plan::Claude, "7d", 78.0, None)]
        );
        let claude = json!({"five_hour":{"utilization":0,"resets_at":"1970-01-01T00:05:00Z"},"seven_day":null,"seven_day_opus":{"utilization":26}});
        assert_eq!(
            parse(ProviderKind::Claude, &claude, 100),
            [
                reading(Plan::Claude, "5h", 0.0, Some(300)),
                reading(Plan::Claude, "7d_opus", 26.0, None)
            ]
        );
        assert!(parse(ProviderKind::Chatgpt, &json!({}), 100).is_empty());
    }
}

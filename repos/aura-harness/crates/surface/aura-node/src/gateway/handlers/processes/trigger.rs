//! Build a process chat request before recording a run. A Gateway JWT is
//! optional, but its presence always requires the first-turn model check.

use crate::cloud_node::CloudNode;
use crate::gateway::session::WsContext;
use crate::gateway::RouterState;
use aura_core_protocol::{ModelSelection, RuntimeRequest, RuntimeRequestType};
use aura_model::model_catalog::{backend_for, ModelBackend};
use aura_store_db::ProcessRecord;
use axum::http::{header::AUTHORIZATION, HeaderMap, StatusCode};
use std::sync::Arc;

const GATEWAY_TOKEN: &str = "x-aura-gateway-token";
// Must match the disposable task in aura-engine-cloud/hub/turn/first_turn/task.rs.
const PROMPT: &str = "Reply with READY only. Do not use tools or change anything.";

pub(super) fn request(
    cloud: &CloudNode,
    headers: &HeaderMap,
    process: &ProcessRecord,
) -> Result<RuntimeRequest, StatusCode> {
    let model = process
        .config
        .as_ref()
        .and_then(|c| c.get("model"))
        .and_then(|v| v.as_str())
        .filter(|m| !m.trim().is_empty());
    let auth_jwt = if headers.contains_key(GATEWAY_TOKEN) {
        authorize(cloud, headers)?;
        if !is_probe(process) || !model.is_some_and(is_gateway_model) {
            return Err(StatusCode::FORBIDDEN);
        }
        Some(gateway_token(headers)?.to_owned())
    } else {
        None
    };
    Ok(RuntimeRequest {
        r#type: RuntimeRequestType::Chat {
            conversation_messages: Vec::new(),
        },
        agent_identity: Default::default(),
        model: ModelSelection {
            id: Some(model.map_or_else(default_model_id, str::to_owned)),
            ..Default::default()
        },
        workspace: Default::default(),
        project: None,
        agent_permissions: Default::default(),
        tool_permissions: None,
        agent_capabilities: Default::default(),
        auth_jwt,
        user_id: format!("process:{}", process.id),
        mode: None,
    })
}

fn authorize(cloud: &CloudNode, headers: &HeaderMap) -> Result<(), StatusCode> {
    if !cloud.enabled() {
        return Err(StatusCode::FORBIDDEN);
    }
    if headers.get_all(AUTHORIZATION).iter().count() > 1 {
        return Err(StatusCode::BAD_REQUEST);
    }
    // This gate checks the bearer, expiry, Agent role, canonical VM hash
    // and matching owner tag. Seeding also permits legacy agents; we don't.
    let id = cloud.node_id();
    cloud.authorize(headers, "/v1/workspace/seed")?;
    if !id.as_deref().is_some_and(|s| s.starts_with("aura-vm-")) || cloud.node_id() != id {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(())
}

pub(super) fn is_probe(process: &ProcessRecord) -> bool {
    !process.enabled
        && process.prompt == PROMPT
        && process
            .name
            .strip_prefix("readiness-")
            .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok_and(|uuid| uuid.to_string() == id))
}

fn is_gateway_model(model: &str) -> bool {
    backend_for(model) == ModelBackend::Router
        && model != "gate"
        && model.len() <= 128
        && model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Require one bare compact JWT, not a list or another bearer header.
/// The Gateway verifies its signature, audience and lifetime.
fn gateway_token(headers: &HeaderMap) -> Result<&str, StatusCode> {
    let mut values = headers.get_all(GATEWAY_TOKEN).iter();
    let token = values
        .next()
        .and_then(|v| v.to_str().ok())
        .ok_or(StatusCode::BAD_REQUEST)?;
    let mut parts = token.split('.');
    let valid = (0..3).all(|_| {
        parts.next().is_some_and(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
    });
    if values.next().is_some() || !valid || parts.next().is_some() {
        return Err(StatusCode::BAD_REQUEST);
    }
    if aura_auth_kit::bearer::check_bearer(headers, token).is_ok() {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(token)
}

/// Chat bootstrap registers the session identity, including auth, with
/// its scheduler. Keep that registry and the attachable run private and
/// leave no hub, domain, automation or background memory calls to inherit it.
pub(super) fn context(state: &RouterState, readiness: bool) -> WsContext {
    let mut ctx = WsContext::from_state(state, None);
    if readiness {
        ctx.chat_runs = Default::default();
        ctx.scheduler = Arc::new(aura_engine::scheduler::Scheduler::new(
            ctx.store.clone(),
            ctx.provider.clone(),
            vec![],
            vec![],
            ctx.workspace_base.clone(),
            None,
        ));
        ctx.agent_host = aura_engine::AgentHost::new(
            ctx.store.clone(),
            ctx.scheduler.clone(),
            aura_engine::AgentHostConfig {
                max_depth: 0,
                max_running: 0,
            },
        );
        ctx.sessions = None;
        ctx.hub_calls = None;
        ctx.aura_os_server_url = None;
        ctx.domain_api = None;
        ctx.automaton_controller = None;
        ctx.memory_manager = None;
        ctx.skill_manager = None;
        ctx.previews = None;
    }
    ctx
}

/// The readiness client needs a failure code, never raw provider text.
pub(super) fn safe_error(error: &str) -> String {
    use aura_agent::{ERROR_INSUFFICIENT_CREDITS, ERROR_LIMIT_REACHED, ERROR_UNAUTHORIZED};
    let code = error.split_once(": ").map_or("", |(code, _)| code);
    match code {
        ERROR_UNAUTHORIZED
        | ERROR_INSUFFICIENT_CREDITS
        | ERROR_LIMIT_REACHED
        | "rate_limit"
        | "missing_model"
        | "llm_error"
        | "output_limit"
        | "disk_full"
        | "kernel_error"
        | "turn_error"
        | "internal_error" => format!("{code}: readiness task failed"),
        _ => "readiness task failed".into(),
    }
}

/// Headerless runs retain the provider factory's default model resolution.
fn default_model_id() -> String {
    std::env::var("AURA_DEFAULT_MODEL")
        .or_else(|_| std::env::var("AURA_ANTHROPIC_MODEL"))
        .ok()
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| aura_model::ENV_FALLBACK_MODEL.to_string())
}

#[cfg(test)]
mod tests;

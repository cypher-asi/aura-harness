//! Inbound (client → server) wire messages and their payloads.
//!
//! [`InboundMessage`] is the top-level enum sent from a websocket
//! client into the harness. Each variant carries one of the payload
//! structs defined in this module.
//!
//! Phase A note: the `SessionInit` first-frame contract was deleted
//! when `POST /v1/run` + `WS /stream/:run_id` replaced the legacy
//! `WS /stream` handshake. The WS now opens against a run id that
//! already exists, so `InboundMessage` no longer carries a
//! session-init variant — all session configuration ships on
//! [`crate::RuntimeRequest`] over HTTP instead.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[cfg(feature = "typescript")]
use ts_rs::TS;

use crate::common::{ToolApprovalDecision, ToolApprovalRemember};

/// Top-level inbound message envelope.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(feature = "typescript", derive(TS), ts(export))]
pub enum InboundMessage {
    /// Send a user message for processing.
    UserMessage(UserMessage),
    /// Give the turn under way more to read, which its agent loop takes
    /// before its next model call. With no turn under way it is dropped:
    /// it never starts one.
    TurnInput(TurnInput),
    /// Cancel the current turn.
    Cancel,
    /// Respond to an approval request.
    ApprovalResponse(ApprovalResponse),
    /// Respond to a live tool approval prompt.
    ToolApprovalResponse(ToolApprovalResponse),
    /// Request image or 3D generation.
    GenerationRequest(GenerationRequest),
}

/// A prior conversation message used to hydrate session history.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(TS), ts(export))]
pub struct ConversationMessage {
    pub role: String,
    pub content: String,
}

/// Keyword-driven classifier spec shipped on
/// [`crate::AgentCapabilities`].
///
/// Matches the JSON shape that
/// `aura-exec-tools::IntentClassifier::from_profile_json` deserializes,
/// extended with `tool_domains` so the harness can answer "which
/// domain does this tool belong to?" without hard-coding the
/// mapping in its binary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(TS), ts(export))]
pub struct IntentClassifierSpec {
    /// Domain names that are always visible (tier-1). Snake-case
    /// strings like `"project"`, `"agent"`, `"execution"`,
    /// `"monitoring"`.
    pub tier1_domains: Vec<String>,
    /// Keyword rules that expand the visible domain set tier-2 on
    /// demand.
    pub classifier_rules: Vec<IntentClassifierRule>,
    /// Mapping from tool name → domain. Any tool whose domain is
    /// in the resolved visible set is kept on a turn.
    #[serde(default)]
    pub tool_domains: HashMap<String, String>,
}

/// One keyword → domain rule for [`IntentClassifierSpec`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(TS), ts(export))]
pub struct IntentClassifierRule {
    pub domain: String,
    pub keywords: Vec<String>,
}

/// Per-session model overrides applied on top of the harness's
/// env-default router config.
///
/// All LLM traffic flows through aura-gateway (the AURA proxy) using
/// a per-request JWT; there is no direct-provider path, so this
/// struct only carries knobs that still mean something for proxy
/// routing: model name, fallback model, prompt-caching toggle.
/// `None` on a field means "leave the harness default unchanged".
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(TS), ts(export))]
pub struct SessionModelOverrides {
    /// Optional default model for this session.
    #[serde(default)]
    pub default_model: Option<String>,
    /// Optional fallback model used on 429/529 retries.
    #[serde(default)]
    pub fallback_model: Option<String>,
    /// Optional override for whether Anthropic prompt-caching
    /// directives should be attached.
    #[serde(default)]
    pub prompt_caching_enabled: Option<bool>,
    /// Optional stable cache key forwarded to aura-gateway for
    /// OpenAI-family prompt caching (`prompt_cache_key` in the
    /// OpenAI API).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_cache_key: Option<String>,
    /// Optional retention hint paired with [`Self::prompt_cache_key`].
    /// Wire values are `"in_memory"` (default, ~5–10 min) or
    /// `"24h"` (extended retention on newer OpenAI models).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_cache_retention: Option<String>,
}

/// OpenAI rejects `prompt_cache_key` strings longer than 64 chars
/// (`Invalid 'prompt_cache_key': string too long`). This is the single
/// canonical limit shared by every layer that produces a cache key.
pub const MAX_PROMPT_CACHE_KEY_LEN: usize = 64;

/// Clamp a `prompt_cache_key` to OpenAI's 64-char limit.
///
/// Short keys pass through untouched. Long keys keep their namespace
/// prefix (the segment before the first `:`) and gain a stable blake3
/// digest, so caching stays deterministic per identity while never
/// exceeding the provider limit. Hashing (rather than truncating) avoids
/// collisions between distinct long identities that share a prefix.
///
/// This is the unified implementation used on both the harness side
/// (final outbound chokepoint in the model provider) and the aura-os
/// side (`SessionModelOverrides` construction); keep the two repos'
/// copies byte-identical.
#[must_use]
pub fn clamp_prompt_cache_key(key: String) -> String {
    if key.len() <= MAX_PROMPT_CACHE_KEY_LEN {
        return key;
    }
    let hash = blake3::hash(key.as_bytes()).to_hex();
    let digest = &hash[..32];
    let prefix = key.split(':').next().unwrap_or("");
    let max_prefix = MAX_PROMPT_CACHE_KEY_LEN - digest.len() - 1;
    let prefix: String = prefix.chars().take(max_prefix).collect();
    format!("{prefix}:{digest}")
}

/// Payload for `user_message`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(TS), ts(export))]
pub struct UserMessage {
    pub content: String,
    /// Optional list of tool names the user wants prioritized for
    /// this message. When set, the agent loop will filter tools and
    /// set `tool_choice` on the first iteration to explicitly
    /// direct the model toward these tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_hints: Option<Vec<String>>,
    /// Optional image, text and file attachments (base64-encoded).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<MessageAttachment>>,
    /// Who the message is from, as the hub says; `None` from callers that
    /// don't say, which the node records with no origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<crate::MessageOrigin>,
}

/// Payload for `turn_input`: text for the turn under way, as the model
/// is to see it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(TS), ts(export))]
pub struct TurnInput {
    pub content: String,
    /// Who the text is from, as the hub says ([`UserMessage::origin`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<crate::MessageOrigin>,
    /// The text is urgent, a message of the user (not a notice or
    /// another agent's follow-up): stop the turn's model call under way
    /// and cut short the foreground commands its tool calls run, so the
    /// model reads the text at once instead of after them. A node that
    /// predates the field ignores it.
    #[serde(default)]
    pub stop_commands: bool,
}

/// A user-supplied attachment (image or file) sent with a message.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(TS), ts(export))]
pub struct MessageAttachment {
    /// `"image"`, `"text"` or `"file"`. An `image` goes to the model as
    /// an image; a `text` is inlined in the message; a `file` (or an
    /// `image` with an `upload_id`) is written to the agent's workspace
    /// under `.aura/uploads/<upload_id>/<name>` and the message says where.
    #[serde(rename = "type")]
    pub type_: String,
    /// MIME type (e.g. `"image/png"`).
    pub media_type: String,
    /// Base64-encoded payload.
    pub data: String,
    /// Optional filename.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// URL to fetch content from (e.g. S3). When set, `data` may be
    /// empty and the consumer should fetch the content from this
    /// URL instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    /// The upload the attachment belongs to (`<unix-ms>-<6 hex>`), when
    /// it should be kept in the agent's workspace. Attachments of one
    /// message share it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upload_id: Option<String>,
    /// Number of its chip in the message's text (`[file 2]`), if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<u32>,
    /// Its size in bytes when the file went to the node ahead of the
    /// message, in parts ([`crate::cloud::UPLOAD_PART_PATH`]): `data` is
    /// then empty, and the node takes the file it received under this
    /// `upload_id` and `name`. Files have no size limit, and a message's
    /// frame does, so only a small attachment travels in `data`. `None`
    /// for one that does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
}

impl std::fmt::Debug for MessageAttachment {
    // The data is megabytes of base64; logging it would bury everything else.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MessageAttachment")
            .field("type_", &self.type_)
            .field("media_type", &self.media_type)
            .field("data_len", &self.data.len())
            .field("name", &self.name)
            .field("source_url", &self.source_url)
            .field("upload_id", &self.upload_id)
            .field("label", &self.label)
            .field("bytes", &self.bytes)
            .finish()
    }
}

/// Payload for `approval_response`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(TS), ts(export))]
pub struct ApprovalResponse {
    pub tool_use_id: String,
    pub approved: bool,
}

/// Payload for `tool_approval_response`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(TS), ts(export))]
pub struct ToolApprovalResponse {
    pub request_id: String,
    pub decision: ToolApprovalDecision,
    pub remember: ToolApprovalRemember,
}

/// Payload for `generation_request`.
///
/// Fields are mode-dependent:
/// - `mode == "image"`: uses `prompt` (required), `model`, `size`, `quality`, `images`, `is_iteration`
/// - `mode == "3d"`:    uses `image_url` (required), `prompt` (optional hint), `model`
///
/// Both modes accept `project_id` for artifact storage. 3D
/// generation also accepts `parent_id` to link a generated model to
/// a source image artifact.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(TS), ts(export))]
pub struct GenerationRequest {
    pub mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    /// Image generation: quality tier (`auto` / `low` / `medium` / `high`
    /// for GPT Image models). The router validates per model and ignores
    /// unsupported values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_iteration: Option<bool>,
    /// Video generation: aspect ratio (e.g. "16:9", "9:16").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<String>,
    /// Video generation: duration in seconds (4, 6, or 8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<u8>,
    /// Video generation: resolution (e.g. "720p", "1080p", "4k").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    /// Video generation: whether to generate audio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generate_audio: Option<bool>,
}

#[cfg(test)]
mod prompt_cache_key_tests {
    use super::{clamp_prompt_cache_key, MAX_PROMPT_CACHE_KEY_LEN};

    #[test]
    fn passes_short_keys_through_untouched() {
        let key = "instance:9f8c-123".to_string();
        assert_eq!(clamp_prompt_cache_key(key.clone()), key);
    }

    #[test]
    fn shortens_long_keys_to_the_limit() {
        let long = format!("agent:{}", "a".repeat(150));
        let clamped = clamp_prompt_cache_key(long);
        assert!(clamped.len() <= MAX_PROMPT_CACHE_KEY_LEN);
        assert!(clamped.starts_with("agent:"));
    }

    #[test]
    fn is_deterministic_for_the_same_input() {
        let long = format!("devloop:{}", "b".repeat(200));
        assert_eq!(
            clamp_prompt_cache_key(long.clone()),
            clamp_prompt_cache_key(long)
        );
    }

    #[test]
    fn distinguishes_distinct_long_keys() {
        let a = clamp_prompt_cache_key(format!("agent:{}", "a".repeat(150)));
        let b = clamp_prompt_cache_key(format!("agent:{}", "b".repeat(150)));
        assert_ne!(a, b);
    }
}

#[cfg(test)]
mod turn_input_tests {
    use super::TurnInput;

    #[test]
    fn input_without_stop_commands_reads_as_not_stopping() {
        let json = serde_json::json!({ "content": "rebase first" });
        let input: TurnInput = serde_json::from_value(json).unwrap();
        assert!(!input.stop_commands);
    }

    #[test]
    fn stop_commands_round_trips() {
        let input = TurnInput {
            content: "stop and commit".into(),
            origin: Some(crate::MessageOrigin::User),
            stop_commands: true,
        };
        let json = serde_json::to_value(&input).unwrap();
        assert_eq!(json["stop_commands"], serde_json::json!(true));
        assert_eq!(serde_json::from_value::<TurnInput>(json).unwrap(), input);
    }
}

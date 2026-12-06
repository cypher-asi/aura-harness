//! What a model call used, as a node tells the hub following its turn
//! while the turn runs ([`super::PROGRESS_MODEL_CALL`]), so a cloud
//! agent's tokens and cost are counted call by call rather than only
//! when the turn ends.

use serde::{Deserialize, Serialize};

use super::DebugEvent;

/// One completed model call's usage: the `message` of a
/// [`super::PROGRESS_MODEL_CALL`] progress frame, as JSON.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelCallNotice {
    /// The model that answered, as its provider named it
    #[serde(default)]
    pub model: String,
    /// The model id the call asked for, route prefix included, which
    /// decides how it is priced
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
    /// Prompt tokens as the endpoint reported them
    #[serde(default)]
    pub input_tokens: u64,
    /// Output tokens
    #[serde(default)]
    pub output_tokens: u64,
    /// Prompt tokens written to the cache
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_creation_input_tokens: Option<u64>,
    /// Prompt tokens read from the cache
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_input_tokens: Option<u64>,
}

impl ModelCallNotice {
    /// The notice of a completed call; `None` for any other debug event
    /// and for a call with no model named.
    #[must_use]
    pub fn from_debug(event: &DebugEvent) -> Option<Self> {
        let DebugEvent::LlmCall {
            model,
            route,
            input_tokens,
            output_tokens,
            cache_creation_input_tokens,
            cache_read_input_tokens,
            ..
        } = event
        else {
            return None;
        };
        (!model.is_empty()).then(|| Self {
            model: model.clone(),
            route: route.clone(),
            input_tokens: *input_tokens,
            output_tokens: *output_tokens,
            cache_creation_input_tokens: *cache_creation_input_tokens,
            cache_read_input_tokens: *cache_read_input_tokens,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn llm_call(model: &str) -> DebugEvent {
        DebugEvent::LlmCall {
            timestamp: chrono::Utc::now(),
            provider: "anthropic".into(),
            model: model.into(),
            route: Some("claude-sonnet-4-5".into()),
            input_tokens: 1_200,
            output_tokens: 80,
            cache_creation_input_tokens: Some(30),
            cache_read_input_tokens: None,
            duration_ms: 900,
            task_id: None,
            agent_instance_id: None,
            provider_request_id: None,
            message_id: None,
        }
    }

    #[test]
    fn a_call_becomes_a_notice_that_round_trips_through_json() {
        let notice = ModelCallNotice::from_debug(&llm_call("claude-sonnet-4-5")).expect("a call");
        assert_eq!(
            (notice.input_tokens, notice.output_tokens),
            (1_200, 80),
            "{notice:?}"
        );
        assert_eq!(notice.cache_creation_input_tokens, Some(30));
        let json = serde_json::to_string(&notice).expect("json");
        assert!(!json.contains("cache_read"), "none is left out: {json}");
        assert_eq!(
            serde_json::from_str::<ModelCallNotice>(&json).ok(),
            Some(notice)
        );
    }

    #[test]
    fn unnamed_calls_and_other_events_make_no_notice() {
        assert_eq!(ModelCallNotice::from_debug(&llm_call("")), None);
        let iteration = DebugEvent::Iteration {
            timestamp: chrono::Utc::now(),
            index: 0,
            tool_calls: 0,
            duration_ms: 1,
            task_id: None,
        };
        assert_eq!(ModelCallNotice::from_debug(&iteration), None);
    }
}

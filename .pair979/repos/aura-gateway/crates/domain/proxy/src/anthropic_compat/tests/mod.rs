use super::{
    anthropic_request_to_openai_responses, anthropic_request_to_responses, extract_last_user_text,
    extract_response_text, openai_responses_to_anthropic, request_to_upstream,
    response_from_upstream, validate_request,
};
use crate::providers::Provider;
use serde_json::{json, Value};

mod chat;
mod controls;
mod responses;

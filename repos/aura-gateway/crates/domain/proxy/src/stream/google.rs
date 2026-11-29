//! Google Gemini SSE -> Anthropic `/v1/messages` events.

use super::*;

/// Translates a Google Gemini `streamGenerateContent?alt=sse` stream into
/// Anthropic-style `/v1/messages` events.
///
/// Each Gemini SSE `data:` line carries a full `GenerateContentResponse`
/// chunk: `candidates[0].content.parts` holds incremental `text` (and, for
/// tool use, a complete `functionCall`), `usageMetadata` is cumulative, and
/// `finishReason` lands on the final chunk. We map text onto a single
/// Anthropic text block and each function call onto its own `tool_use`
/// block.
pub(super) struct GoogleStream {
    requested_model: String,
    buffer: String,
    pub(super) usage: StreamUsage,
    message_started: bool,
    text_block_open: bool,
    text_block_index: Option<usize>,
    next_index: usize,
    saw_tool_call: bool,
    pending_finish_reason: Option<String>,
    pub(super) finalized: bool,
    pub(super) terminal_error: bool,
}

impl GoogleStream {
    pub(super) fn new(requested_model: &str) -> Self {
        Self {
            requested_model: requested_model.to_string(),
            buffer: String::new(),
            usage: StreamUsage {
                model: Some(requested_model.to_string()),
                ..StreamUsage::default()
            },
            message_started: false,
            text_block_open: false,
            text_block_index: None,
            next_index: 0,
            saw_tool_call: false,
            pending_finish_reason: None,
            finalized: false,
            terminal_error: false,
        }
    }

    pub(super) fn feed(&mut self, bytes: Bytes, output: &mut VecDeque<Bytes>) {
        let text = String::from_utf8_lossy(&bytes);
        self.buffer.push_str(&text);

        while let Some((event, delimiter_len)) = next_sse_event(&self.buffer) {
            let event_str = self.buffer[..event].to_string();
            self.buffer = self.buffer[event + delimiter_len..].to_string();
            self.process_event(&event_str, output);
        }
    }

    pub(super) fn finish(&mut self, output: &mut VecDeque<Bytes>) -> StreamUsage {
        if self.pending_finish_reason.is_some() {
            self.finish_message(output);
        }
        let mut usage = self.usage.clone();
        usage.completed = self.finalized && !self.terminal_error;
        usage
    }

    fn process_event(&mut self, event_str: &str, output: &mut VecDeque<Bytes>) {
        let mut data_lines = Vec::new();
        for line in event_str.lines() {
            let line = line.trim_end_matches('\r');
            if let Some(data) = line.strip_prefix("data: ") {
                data_lines.push(data.to_string());
            } else if let Some(data) = line.strip_prefix("data:") {
                data_lines.push(data.trim().to_string());
            }
        }
        if data_lines.is_empty() {
            return;
        }
        let data = data_lines.join("\n");
        if data == "[DONE]" {
            self.finish_message(output);
            return;
        }
        let Ok(chunk) = serde_json::from_str::<Value>(&data) else {
            output.push_back(anthropic_sse(
                "error",
                json!({
                    "type": "error",
                    "error": { "message": "malformed Google SSE JSON" }
                }),
            ));
            self.terminal_error = true;
            self.finalized = true;
            return;
        };

        if let Some(model) = chunk.get("modelVersion").and_then(Value::as_str) {
            self.usage.model = Some(model.to_string());
        }
        if let Some(usage) = chunk.get("usageMetadata") {
            let (input_tokens, output_tokens, cache_read) =
                crate::google_compat::extract_usage(usage);
            if input_tokens > 0 {
                self.usage.input_tokens = input_tokens;
            }
            if output_tokens > 0 {
                self.usage.output_tokens = output_tokens;
            }
            if let Some(cache_read) = cache_read {
                self.usage.cache_read_input_tokens = cache_read;
            }
        }

        let parts = chunk
            .pointer("/candidates/0/content/parts")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if !parts.is_empty() {
            self.ensure_message_started(output);
        }
        for part in &parts {
            if let Some(text) = part.get("text").and_then(Value::as_str) {
                if !text.is_empty() {
                    self.emit_text_delta(text, output);
                }
            } else if let Some(function_call) = part.get("functionCall") {
                self.emit_function_call(function_call, output);
            }
        }

        if let Some(reason) = chunk
            .pointer("/candidates/0/finishReason")
            .and_then(Value::as_str)
        {
            self.pending_finish_reason = Some(reason.to_string());
        }
    }

    fn ensure_message_started(&mut self, output: &mut VecDeque<Bytes>) {
        if self.message_started {
            return;
        }
        self.message_started = true;
        output.push_back(anthropic_sse(
            "message_start",
            json!({
                "type": "message_start",
                "message": {
                    "id": format!("msg_{}", Uuid::new_v4().simple()),
                    "type": "message",
                    "role": "assistant",
                    "content": [],
                    "model": self.requested_model,
                    "stop_reason": Value::Null,
                    "stop_sequence": Value::Null,
                    "usage": { "input_tokens": self.usage.input_tokens }
                }
            }),
        ));
    }

    fn emit_text_delta(&mut self, text: &str, output: &mut VecDeque<Bytes>) {
        if !self.text_block_open {
            let index = self.next_index;
            self.next_index += 1;
            self.text_block_index = Some(index);
            self.text_block_open = true;
            output.push_back(anthropic_sse(
                "content_block_start",
                json!({
                    "type": "content_block_start",
                    "index": index,
                    "content_block": { "type": "text", "text": "" }
                }),
            ));
        }
        if let Some(index) = self.text_block_index {
            output.push_back(anthropic_sse(
                "content_block_delta",
                json!({
                    "type": "content_block_delta",
                    "index": index,
                    "delta": { "type": "text_delta", "text": text }
                }),
            ));
        }
    }

    fn emit_function_call(&mut self, function_call: &Value, output: &mut VecDeque<Bytes>) {
        // Close any open text block so tool blocks get a fresh index.
        if self.text_block_open {
            if let Some(index) = self.text_block_index.take() {
                output.push_back(anthropic_sse(
                    "content_block_stop",
                    json!({ "type": "content_block_stop", "index": index }),
                ));
            }
            self.text_block_open = false;
        }

        self.saw_tool_call = true;
        let index = self.next_index;
        self.next_index += 1;
        let name = function_call
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let args = function_call
            .get("args")
            .cloned()
            .unwrap_or_else(|| json!({}));

        output.push_back(anthropic_sse(
            "content_block_start",
            json!({
                "type": "content_block_start",
                "index": index,
                "content_block": {
                    "type": "tool_use",
                    "id": format!("toolu_{}", Uuid::new_v4().simple()),
                    "name": name,
                    "input": {},
                }
            }),
        ));
        // Gemini delivers the complete arguments object in a single chunk, so
        // emit it as one input_json_delta and immediately close the block.
        output.push_back(anthropic_sse(
            "content_block_delta",
            json!({
                "type": "content_block_delta",
                "index": index,
                "delta": {
                    "type": "input_json_delta",
                    "partial_json": args.to_string(),
                }
            }),
        ));
        output.push_back(anthropic_sse(
            "content_block_stop",
            json!({ "type": "content_block_stop", "index": index }),
        ));
    }

    fn finish_message(&mut self, output: &mut VecDeque<Bytes>) {
        if self.finalized || !self.message_started {
            return;
        }
        if self.text_block_open {
            if let Some(index) = self.text_block_index.take() {
                output.push_back(anthropic_sse(
                    "content_block_stop",
                    json!({ "type": "content_block_stop", "index": index }),
                ));
            }
            self.text_block_open = false;
        }

        let stop_reason = crate::google_compat::map_finish_reason(
            self.pending_finish_reason.as_deref(),
            self.saw_tool_call,
        );
        output.push_back(anthropic_sse(
            "message_delta",
            json!({
                "type": "message_delta",
                "delta": {
                    "stop_reason": stop_reason,
                    "stop_sequence": Value::Null,
                },
                "usage": { "output_tokens": self.usage.output_tokens }
            }),
        ));
        output.push_back(anthropic_sse(
            "message_stop",
            json!({ "type": "message_stop" }),
        ));
        self.finalized = true;
    }
}

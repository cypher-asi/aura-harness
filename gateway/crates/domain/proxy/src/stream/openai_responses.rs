//! OpenAI / xAI Responses API SSE -> Anthropic `/v1/messages` events.

use super::*;

/// Translates an OpenAI **Responses API** (`/v1/responses`) SSE stream into
/// Anthropic-style `/v1/messages` events.
///
/// The Responses stream is a sequence of typed events
/// (`response.output_item.added`, `response.output_text.delta`,
/// `response.function_call_arguments.delta`, `response.output_item.done`,
/// `response.completed`, ...). We map them onto the same Anthropic content
/// block lifecycle the chat-completions adapter emits, assigning a
/// contiguous Anthropic `index` per emitted block (reasoning items are
/// skipped, so they never occupy a client-visible index).
pub(super) struct OpenAiResponsesStream {
    requested_model: String,
    buffer: String,
    pub(super) usage: StreamUsage,
    message_id: Option<String>,
    message_started: bool,
    blocks: BTreeMap<usize, ResponsesBlock>,
    next_index: usize,
    saw_tool_call: bool,
    incomplete_max_tokens: bool,
    pub(super) finalized: bool,
    pub(super) terminal_error: bool,
}

#[derive(Default)]
struct ResponsesBlock {
    anthropic_index: usize,
    is_tool: bool,
    started: bool,
    stopped: bool,
    tool_id: String,
    tool_name: String,
    pending_args: String,
}

impl OpenAiResponsesStream {
    pub(super) fn new(requested_model: &str) -> Self {
        Self {
            requested_model: requested_model.to_string(),
            buffer: String::new(),
            usage: StreamUsage {
                model: Some(requested_model.to_string()),
                ..StreamUsage::default()
            },
            message_id: None,
            message_started: false,
            blocks: BTreeMap::new(),
            next_index: 0,
            saw_tool_call: false,
            incomplete_max_tokens: false,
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

    pub(super) fn finish(&mut self, _output: &mut VecDeque<Bytes>) -> StreamUsage {
        let mut usage = self.usage.clone();
        usage.completed = self.finalized && !self.terminal_error;
        usage
    }

    fn process_event(&mut self, event_str: &str, output: &mut VecDeque<Bytes>) {
        // Responses streams carry both `event:` and `data:` lines; the data
        // JSON repeats the event name in its `type` field, so we parse the
        // JSON and branch on `type` (ignoring the `event:` line).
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
        let Ok(event) = serde_json::from_str::<Value>(&data) else {
            output.push_back(anthropic_sse(
                "error",
                json!({
                    "type": "error",
                    "error": { "message": "malformed OpenAI Responses SSE JSON" }
                }),
            ));
            self.terminal_error = true;
            self.finalized = true;
            return;
        };

        match event.get("type").and_then(Value::as_str) {
            Some("response.created") | Some("response.in_progress") => {
                if let Some(id) = event.pointer("/response/id").and_then(Value::as_str) {
                    self.message_id.get_or_insert_with(|| id.to_string());
                }
                if let Some(model) = event.pointer("/response/model").and_then(Value::as_str) {
                    self.usage.model = Some(model.to_string());
                }
            }
            Some("response.output_item.added") => {
                self.on_output_item_added(&event, output);
            }
            Some("response.output_text.delta") => {
                self.on_output_text_delta(&event, output);
            }
            Some("response.function_call_arguments.delta") => {
                self.on_function_args_delta(&event, output);
            }
            Some("response.output_item.done") => {
                self.on_output_item_done(&event, output);
            }
            Some("response.completed") | Some("response.incomplete") => {
                self.capture_response_usage(&event);
                self.finish_message(output);
            }
            Some("response.failed") | Some("error") => {
                let message = event
                    .pointer("/response/error/message")
                    .and_then(Value::as_str)
                    .or_else(|| event.pointer("/error/message").and_then(Value::as_str))
                    .or_else(|| event.get("message").and_then(Value::as_str))
                    .unwrap_or("OpenAI Responses stream error");
                output.push_back(anthropic_sse(
                    "error",
                    json!({
                        "type": "error",
                        "error": { "message": message }
                    }),
                ));
                self.terminal_error = true;
                self.finalized = true;
            }
            _ => {}
        }
    }

    fn on_output_item_added(&mut self, event: &Value, output: &mut VecDeque<Bytes>) {
        let Some(output_index) = event.get("output_index").and_then(Value::as_u64) else {
            return;
        };
        let output_index = output_index as usize;
        let item = event.get("item").unwrap_or(&Value::Null);
        match item.get("type").and_then(Value::as_str) {
            Some("function_call") => {
                self.ensure_message_started(output);
                self.saw_tool_call = true;
                let anthropic_index = self.next_index;
                self.next_index += 1;
                let tool_id = item
                    .get("call_id")
                    .and_then(Value::as_str)
                    .or_else(|| item.get("id").and_then(Value::as_str))
                    .unwrap_or_default()
                    .to_string();
                let tool_name = item
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let mut block = ResponsesBlock {
                    anthropic_index,
                    is_tool: true,
                    tool_id,
                    tool_name,
                    ..ResponsesBlock::default()
                };
                if !block.tool_name.is_empty() {
                    Self::emit_tool_start(&block, output);
                    block.started = true;
                }
                self.blocks.insert(output_index, block);
            }
            // Text (`message`) and `reasoning` items defer: text blocks start
            // on the first text delta; reasoning items are dropped.
            _ => {}
        }
    }

    fn on_output_text_delta(&mut self, event: &Value, output: &mut VecDeque<Bytes>) {
        let Some(delta) = event.get("delta").and_then(Value::as_str) else {
            return;
        };
        if delta.is_empty() {
            return;
        }
        let Some(output_index) = event.get("output_index").and_then(Value::as_u64) else {
            return;
        };
        let output_index = output_index as usize;
        self.ensure_message_started(output);

        if !self.blocks.contains_key(&output_index) {
            let anthropic_index = self.next_index;
            self.next_index += 1;
            self.blocks.insert(
                output_index,
                ResponsesBlock {
                    anthropic_index,
                    is_tool: false,
                    started: true,
                    ..ResponsesBlock::default()
                },
            );
            output.push_back(anthropic_sse(
                "content_block_start",
                json!({
                    "type": "content_block_start",
                    "index": anthropic_index,
                    "content_block": { "type": "text", "text": "" }
                }),
            ));
        }

        let index = self.blocks.get(&output_index).map(|b| b.anthropic_index);
        if let Some(index) = index {
            output.push_back(anthropic_sse(
                "content_block_delta",
                json!({
                    "type": "content_block_delta",
                    "index": index,
                    "delta": { "type": "text_delta", "text": delta }
                }),
            ));
        }
    }

    fn on_function_args_delta(&mut self, event: &Value, output: &mut VecDeque<Bytes>) {
        let Some(delta) = event.get("delta").and_then(Value::as_str) else {
            return;
        };
        let Some(output_index) = event.get("output_index").and_then(Value::as_u64) else {
            return;
        };
        let output_index = output_index as usize;
        if let Some(block) = self.blocks.get_mut(&output_index) {
            if block.started {
                let index = block.anthropic_index;
                output.push_back(anthropic_sse(
                    "content_block_delta",
                    json!({
                        "type": "content_block_delta",
                        "index": index,
                        "delta": { "type": "input_json_delta", "partial_json": delta }
                    }),
                ));
            } else {
                block.pending_args.push_str(delta);
            }
        }
    }

    fn on_output_item_done(&mut self, event: &Value, output: &mut VecDeque<Bytes>) {
        let Some(output_index) = event.get("output_index").and_then(Value::as_u64) else {
            return;
        };
        let output_index = output_index as usize;
        let item_name = event
            .pointer("/item/name")
            .and_then(Value::as_str)
            .map(str::to_string);
        let Some(block) = self.blocks.get_mut(&output_index) else {
            return;
        };

        // A tool block whose name only arrived on the `done` item: open it now
        // and flush any buffered argument fragments before closing.
        if block.is_tool && !block.started {
            if let Some(name) = item_name {
                if block.tool_name.is_empty() {
                    block.tool_name = name;
                }
            }
            Self::emit_tool_start(block, output);
            block.started = true;
            if !block.pending_args.is_empty() {
                let index = block.anthropic_index;
                let pending = std::mem::take(&mut block.pending_args);
                output.push_back(anthropic_sse(
                    "content_block_delta",
                    json!({
                        "type": "content_block_delta",
                        "index": index,
                        "delta": { "type": "input_json_delta", "partial_json": pending }
                    }),
                ));
            }
        }

        if block.started && !block.stopped {
            let index = block.anthropic_index;
            output.push_back(anthropic_sse(
                "content_block_stop",
                json!({ "type": "content_block_stop", "index": index }),
            ));
            block.stopped = true;
        }
    }

    fn capture_response_usage(&mut self, event: &Value) {
        if let Some(model) = event.pointer("/response/model").and_then(Value::as_str) {
            self.usage.model = Some(model.to_string());
        }
        if let Some(usage) = event.pointer("/response/usage") {
            self.usage.input_tokens = usage
                .get("input_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(self.usage.input_tokens);
            self.usage.output_tokens = usage
                .get("output_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(self.usage.output_tokens);
            self.usage.cache_creation_input_tokens = usage
                .pointer("/input_tokens_details/cache_write_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(self.usage.cache_creation_input_tokens);
            self.usage.cache_read_input_tokens = usage
                .pointer("/input_tokens_details/cached_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(self.usage.cache_read_input_tokens);
            if let Some(ticks) = usage.get("cost_in_usd_ticks").and_then(Value::as_u64) {
                self.usage.provider_reported_cost_cents =
                    billing::marked_up_cost_cents_from_usd_ticks(ticks);
                self.usage.provider_reported_cost_microusd =
                    billing::provider_cost_microusd_from_usd_ticks(ticks);
            }
        }
        if event
            .pointer("/response/incomplete_details/reason")
            .and_then(Value::as_str)
            == Some("max_output_tokens")
        {
            self.incomplete_max_tokens = true;
        }
    }

    fn emit_tool_start(block: &ResponsesBlock, output: &mut VecDeque<Bytes>) {
        output.push_back(anthropic_sse(
            "content_block_start",
            json!({
                "type": "content_block_start",
                "index": block.anthropic_index,
                "content_block": {
                    "type": "tool_use",
                    "id": block.tool_id,
                    "name": block.tool_name,
                    "input": {},
                }
            }),
        ));
    }

    fn ensure_message_started(&mut self, output: &mut VecDeque<Bytes>) {
        if self.message_started {
            return;
        }
        self.message_started = true;
        let message_id = self
            .message_id
            .clone()
            .unwrap_or_else(|| format!("msg_{}", Uuid::new_v4().simple()));
        output.push_back(anthropic_sse(
            "message_start",
            json!({
                "type": "message_start",
                "message": {
                    "id": message_id,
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

    fn finish_message(&mut self, output: &mut VecDeque<Bytes>) {
        if self.finalized || !self.message_started {
            return;
        }

        for block in self.blocks.values_mut() {
            if block.started && !block.stopped {
                output.push_back(anthropic_sse(
                    "content_block_stop",
                    json!({ "type": "content_block_stop", "index": block.anthropic_index }),
                ));
                block.stopped = true;
            }
        }

        let stop_reason = if self.saw_tool_call {
            "tool_use"
        } else if self.incomplete_max_tokens {
            "max_tokens"
        } else {
            "end_turn"
        };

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

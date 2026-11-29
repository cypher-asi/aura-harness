//! OpenAI chat-completions SSE -> Anthropic `/v1/messages` events.

use super::*;

pub(super) struct OpenAiCompatStream {
    requested_model: String,
    buffer: String,
    pub(super) usage: StreamUsage,
    message_id: Option<String>,
    message_started: bool,
    preserve_reasoning_content: bool,
    thinking_block_index: Option<usize>,
    thinking_block_open: bool,
    text_block_index: Option<usize>,
    text_block_open: bool,
    tool_blocks: BTreeMap<usize, ToolBlockState>,
    pending_stop_reason: Option<String>,
    pub(super) finalized: bool,
    pub(super) terminal_error: bool,
}

#[derive(Default)]
struct ToolBlockState {
    content_index: usize,
    id: String,
    name: String,
    started: bool,
    pending_json: String,
    stopped: bool,
}

impl OpenAiCompatStream {
    pub(super) fn new(requested_model: &str, preserve_reasoning_content: bool) -> Self {
        Self {
            requested_model: requested_model.to_string(),
            buffer: String::new(),
            usage: StreamUsage {
                model: Some(requested_model.to_string()),
                ..StreamUsage::default()
            },
            message_id: None,
            message_started: false,
            preserve_reasoning_content,
            thinking_block_index: None,
            thinking_block_open: false,
            text_block_index: None,
            text_block_open: false,
            tool_blocks: BTreeMap::new(),
            pending_stop_reason: None,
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
        if self.pending_stop_reason.is_some() {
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
                    "error": {
                        "message": "malformed OpenAI SSE JSON"
                    }
                }),
            ));
            self.terminal_error = true;
            self.finalized = true;
            return;
        };

        if let Some(id) = chunk.get("id").and_then(Value::as_str) {
            self.message_id.get_or_insert_with(|| id.to_string());
        }

        if let Some(model) = chunk.get("model").and_then(Value::as_str) {
            self.usage.model = Some(model.to_string());
        }

        if let Some(usage) = chunk.get("usage").and_then(Value::as_object) {
            self.usage.input_tokens = usage
                .get("prompt_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(self.usage.input_tokens);
            self.usage.output_tokens = usage
                .get("completion_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(self.usage.output_tokens);
            self.usage.cache_creation_input_tokens = usage
                .get("prompt_cache_miss_tokens")
                .and_then(Value::as_u64)
                .or_else(|| {
                    usage
                        .get("prompt_tokens_details")
                        .and_then(|details| details.get("cache_write_tokens"))
                        .and_then(Value::as_u64)
                })
                .or_else(|| {
                    usage
                        .get("cache_creation_input_tokens")
                        .and_then(Value::as_u64)
                })
                .unwrap_or(self.usage.cache_creation_input_tokens);
            self.usage.cache_read_input_tokens = usage
                .get("prompt_cache_hit_tokens")
                .and_then(Value::as_u64)
                .or_else(|| usage.get("cached_tokens").and_then(Value::as_u64))
                .or_else(|| {
                    usage
                        .get("prompt_tokens_details")
                        .and_then(|details| details.get("cached_tokens"))
                        .and_then(Value::as_u64)
                })
                .or_else(|| usage.get("cache_read_input_tokens").and_then(Value::as_u64))
                .unwrap_or(self.usage.cache_read_input_tokens);
            if let Some(ticks) = usage.get("cost_in_usd_ticks").and_then(Value::as_u64) {
                self.usage.provider_reported_cost_cents =
                    billing::marked_up_cost_cents_from_usd_ticks(ticks);
                self.usage.provider_reported_cost_microusd =
                    billing::provider_cost_microusd_from_usd_ticks(ticks);
            }
            if self.pending_stop_reason.is_some() {
                self.finish_message(output);
            }
        }

        let Some(choices) = chunk.get("choices").and_then(Value::as_array) else {
            return;
        };

        if !choices.is_empty() {
            self.ensure_message_started(output);
        }

        for choice in choices {
            if let Some(delta) = choice.get("delta").and_then(Value::as_object) {
                if self.preserve_reasoning_content {
                    if let Some(reasoning) = delta.get("reasoning_content").and_then(Value::as_str)
                    {
                        if !reasoning.is_empty() {
                            self.ensure_thinking_block_started(output);
                            if let Some(index) = self.thinking_block_index {
                                output.push_back(anthropic_sse(
                                    "content_block_delta",
                                    json!({
                                        "type": "content_block_delta",
                                        "index": index,
                                        "delta": {
                                            "type": "thinking_delta",
                                            "thinking": reasoning,
                                        }
                                    }),
                                ));
                            }
                        }
                    }
                }
                if let Some(content) = delta.get("content").and_then(Value::as_str) {
                    if !content.is_empty() {
                        self.ensure_text_block_started(output);
                        if let Some(index) = self.text_block_index {
                            output.push_back(anthropic_sse(
                                "content_block_delta",
                                json!({
                                    "type": "content_block_delta",
                                    "index": index,
                                    "delta": {
                                        "type": "text_delta",
                                        "text": content,
                                    }
                                }),
                            ));
                        }
                    }
                }

                if let Some(tool_calls) = delta.get("tool_calls").and_then(Value::as_array) {
                    self.stop_thinking_block(output);
                    for tool_call in tool_calls {
                        self.process_tool_call_delta(tool_call, output);
                    }
                }
            }

            if let Some(finish_reason) = choice.get("finish_reason").and_then(Value::as_str) {
                self.pending_stop_reason = Some(finish_reason.to_string());
                if self.usage.output_tokens > 0 || finish_reason == "tool_calls" {
                    self.finish_message(output);
                }
            }
        }
    }

    fn process_tool_call_delta(&mut self, tool_call: &Value, output: &mut VecDeque<Bytes>) {
        let tool_index = tool_call.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
        let content_index = self.tool_content_index(tool_index);
        let state = self
            .tool_blocks
            .entry(tool_index)
            .or_insert_with(|| ToolBlockState {
                content_index,
                ..ToolBlockState::default()
            });

        if let Some(id) = tool_call.get("id").and_then(Value::as_str) {
            state.id = id.to_string();
        }

        if let Some(name) = tool_call.pointer("/function/name").and_then(Value::as_str) {
            if state.name.is_empty() {
                state.name = name.to_string();
            } else if !name.is_empty() && !state.name.ends_with(name) {
                state.name.push_str(name);
            }
        }

        if !state.started && !state.id.is_empty() && !state.name.is_empty() {
            output.push_back(anthropic_sse(
                "content_block_start",
                json!({
                    "type": "content_block_start",
                    "index": state.content_index,
                    "content_block": {
                        "type": "tool_use",
                        "id": state.id,
                        "name": state.name,
                        "input": {},
                    }
                }),
            ));
            state.started = true;

            if !state.pending_json.is_empty() {
                output.push_back(anthropic_sse(
                    "content_block_delta",
                    json!({
                        "type": "content_block_delta",
                        "index": state.content_index,
                        "delta": {
                            "type": "input_json_delta",
                            "partial_json": state.pending_json,
                        }
                    }),
                ));
                state.pending_json.clear();
            }
        }

        if let Some(arguments) = tool_call
            .pointer("/function/arguments")
            .and_then(Value::as_str)
        {
            if state.started {
                output.push_back(anthropic_sse(
                    "content_block_delta",
                    json!({
                        "type": "content_block_delta",
                        "index": state.content_index,
                        "delta": {
                            "type": "input_json_delta",
                            "partial_json": arguments,
                        }
                    }),
                ));
            } else {
                state.pending_json.push_str(arguments);
            }
        }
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
                    "usage": {
                        "input_tokens": self.usage.input_tokens,
                    }
                }
            }),
        ));
    }

    fn ensure_text_block_started(&mut self, output: &mut VecDeque<Bytes>) {
        if self.text_block_open {
            return;
        }
        self.stop_thinking_block(output);

        let index = if let Some(index) = self.text_block_index {
            index
        } else {
            self.tool_blocks
                .values()
                .map(|state| state.content_index)
                .chain(self.thinking_block_index)
                .max()
                .map_or(0, |index| index + 1)
        };

        self.text_block_index = Some(index);
        self.text_block_open = true;
        output.push_back(anthropic_sse(
            "content_block_start",
            json!({
                "type": "content_block_start",
                "index": index,
                "content_block": {
                    "type": "text",
                    "text": "",
                }
            }),
        ));
    }

    fn ensure_thinking_block_started(&mut self, output: &mut VecDeque<Bytes>) {
        if self.thinking_block_open {
            return;
        }
        let index = self.thinking_block_index.unwrap_or_else(|| {
            self.tool_blocks
                .values()
                .map(|state| state.content_index)
                .chain(self.text_block_index)
                .max()
                .map_or(0, |index| index + 1)
        });
        self.thinking_block_index = Some(index);
        self.thinking_block_open = true;
        output.push_back(anthropic_sse(
            "content_block_start",
            json!({
                "type": "content_block_start",
                "index": index,
                "content_block": {
                    "type": "thinking",
                    "thinking": "",
                    "signature": "moonshot",
                }
            }),
        ));
    }

    fn stop_thinking_block(&mut self, output: &mut VecDeque<Bytes>) {
        if !self.thinking_block_open {
            return;
        }
        if let Some(index) = self.thinking_block_index {
            output.push_back(anthropic_sse(
                "content_block_stop",
                json!({
                    "type": "content_block_stop",
                    "index": index,
                }),
            ));
        }
        self.thinking_block_open = false;
    }

    fn tool_content_index(&self, tool_index: usize) -> usize {
        let preceding_blocks = usize::from(self.thinking_block_index.is_some())
            + usize::from(self.text_block_index.is_some());
        tool_index + preceding_blocks
    }

    fn finish_message(&mut self, output: &mut VecDeque<Bytes>) {
        if self.finalized || !self.message_started {
            return;
        }

        self.stop_thinking_block(output);

        if self.text_block_open {
            if let Some(index) = self.text_block_index {
                output.push_back(anthropic_sse(
                    "content_block_stop",
                    json!({
                        "type": "content_block_stop",
                        "index": index,
                    }),
                ));
            }
            self.text_block_open = false;
        }

        for state in self.tool_blocks.values_mut() {
            if state.started && !state.stopped {
                output.push_back(anthropic_sse(
                    "content_block_stop",
                    json!({
                        "type": "content_block_stop",
                        "index": state.content_index,
                    }),
                ));
                state.stopped = true;
            }
        }

        output.push_back(anthropic_sse(
            "message_delta",
            json!({
                "type": "message_delta",
                "delta": {
                    "stop_reason": map_openai_finish_reason(self.pending_stop_reason.as_deref()),
                    "stop_sequence": Value::Null,
                },
                "usage": {
                    "output_tokens": self.usage.output_tokens,
                }
            }),
        ));
        output.push_back(anthropic_sse(
            "message_stop",
            json!({
                "type": "message_stop",
            }),
        ));
        self.finalized = true;
    }
}

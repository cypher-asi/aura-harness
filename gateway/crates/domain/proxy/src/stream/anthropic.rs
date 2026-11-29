//! Anthropic SSE passthrough and billing-usage parser.

use super::*;

pub(super) struct AnthropicPassthrough {
    pub(super) parser: SseParser,
}

impl AnthropicPassthrough {
    pub(super) fn feed(&mut self, bytes: Bytes, output: &mut VecDeque<Bytes>) {
        self.parser.feed(&bytes);
        output.push_back(bytes);
    }

    pub(super) fn finish(&mut self, _output: &mut VecDeque<Bytes>) -> StreamUsage {
        self.parser.finalize()
    }
}

/// Parses Anthropic SSE lines to extract billing-relevant data.
pub(super) struct SseParser {
    buffer: String,
    current_event: Option<String>,
    usage: StreamUsage,
    completed: bool,
    pub(super) terminal_error: bool,
}

impl SseParser {
    pub(super) fn new() -> Self {
        Self {
            buffer: String::new(),
            current_event: None,
            usage: StreamUsage::default(),
            completed: false,
            terminal_error: false,
        }
    }

    fn feed(&mut self, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes);
        self.buffer.push_str(&text);

        while let Some(newline_pos) = self.buffer.find('\n') {
            let line = self.buffer[..newline_pos]
                .trim_end_matches('\r')
                .to_string();
            self.buffer = self.buffer[newline_pos + 1..].to_string();
            self.process_line(&line);
        }
    }

    fn process_line(&mut self, line: &str) {
        if let Some(event_type) = line.strip_prefix("event: ") {
            self.current_event = Some(event_type.to_string());
        } else if let Some(data) = line.strip_prefix("data: ") {
            if let Some(ref event_type) = self.current_event.clone() {
                self.process_event(event_type, data);
            }
        } else if line.is_empty() {
            self.current_event = None;
        }
    }

    fn process_event(&mut self, event_type: &str, data: &str) {
        match event_type {
            "message_start" => {
                if let Ok(value) = serde_json::from_str::<serde_json::Value>(data) {
                    if let Some(usage) = value.pointer("/message/usage") {
                        capture_anthropic_usage(&mut self.usage, usage);
                    }
                    if let Some(model) = value.pointer("/message/model").and_then(|v| v.as_str()) {
                        self.usage.model = Some(model.to_string());
                    }
                }
            }
            "message_delta" => {
                if let Ok(value) = serde_json::from_str::<serde_json::Value>(data) {
                    if let Some(usage) = value.get("usage") {
                        capture_anthropic_usage(&mut self.usage, usage);
                    }
                }
            }
            "message_stop" => {
                self.completed = true;
            }
            "error" => {
                self.terminal_error = true;
            }
            _ => {}
        }
    }

    pub(super) fn finalize(&self) -> StreamUsage {
        let mut usage = self.usage.clone();
        usage.completed = self.completed;
        usage
    }
}

fn capture_anthropic_usage(target: &mut StreamUsage, usage: &Value) {
    if let Some(n) = usage.get("input_tokens").and_then(Value::as_u64) {
        target.input_tokens = n;
    }
    if let Some(n) = usage.get("output_tokens").and_then(Value::as_u64) {
        target.output_tokens = n;
    }
    if let Some(n) = usage
        .get("cache_creation_input_tokens")
        .and_then(Value::as_u64)
    {
        target.cache_creation_input_tokens = n;
    }
    if let Some(n) = usage
        .pointer("/cache_creation/ephemeral_5m_input_tokens")
        .and_then(Value::as_u64)
    {
        target.cache_creation_5m_input_tokens = n;
    }
    if let Some(n) = usage
        .pointer("/cache_creation/ephemeral_1h_input_tokens")
        .and_then(Value::as_u64)
    {
        target.cache_creation_1h_input_tokens = n;
    }
    if let Some(n) = usage.get("cache_read_input_tokens").and_then(Value::as_u64) {
        target.cache_read_input_tokens = n;
    }
    if let Some(n) = usage
        .pointer("/server_tool_use/web_search_requests")
        .and_then(Value::as_u64)
    {
        target.web_search_requests = n;
    }
    if let Some(n) = usage
        .pointer("/server_tool_use/web_fetch_requests")
        .and_then(Value::as_u64)
    {
        target.web_fetch_requests = n;
    }
    if let Some(n) = usage
        .pointer("/server_tool_use/code_execution_requests")
        .and_then(Value::as_u64)
    {
        target.code_execution_requests = n;
    }
    if let Some(value) = usage.get("service_tier").and_then(Value::as_str) {
        target.service_tier = Some(value.to_string());
    }
    if let Some(value) = usage.get("inference_geo").and_then(Value::as_str) {
        target.inference_geo = Some(value.to_string());
    }
    if let Some(value) = usage.get("speed").and_then(Value::as_str) {
        target.speed = Some(value.to_string());
    }
}

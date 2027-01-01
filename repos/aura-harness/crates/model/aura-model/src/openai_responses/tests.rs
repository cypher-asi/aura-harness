use super::*;
use crate::{
    Message, ModelRequestKind, Role, StopReason, ToolChoice, ToolDefinition, ToolResultContent,
};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn tool() -> ToolDefinition {
    ToolDefinition {
        name: "read_file".into(),
        description: "Read a file".into(),
        input_schema: json!({"type": "object", "properties": {"path": {"type": "string"}}}),
        cache_control: None,
        eager_input_streaming: None,
    }
}

fn request(messages: Vec<Message>) -> ModelRequest {
    let mut builder = ModelRequest::builder("gpt-5.4", "be helpful")
        .request_kind(ModelRequestKind::Chat)
        .auth_token(Some("chatgpt-token".to_string()))
        .tools(vec![tool()]);
    for message in messages {
        builder = builder.message(message);
    }
    builder.try_build().expect("valid request")
}

fn reasoning_signature() -> String {
    encode_reasoning(
        ResponsesPlan::Chatgpt,
        &[json!({
            "type": "reasoning",
            "id": "rs_1",
            "summary": [],
            "encrypted_content": "opaque",
        })],
    )
    .unwrap()
}

/// A tool-loop turn: user prompt, assistant reasoning + text + tool call,
/// then the tool result and a follow-up user text.
fn tool_loop_request() -> ModelRequest {
    let assistant = Message {
        role: Role::Assistant,
        content: vec![
            ContentBlock::Thinking {
                thinking: "(reasoning)".into(),
                signature: Some(reasoning_signature()),
            },
            ContentBlock::Thinking {
                thinking: "claude thought".into(),
                signature: Some("anthropic-sig".into()),
            },
            ContentBlock::Text {
                text: "Reading.".into(),
            },
            ContentBlock::ToolUse {
                id: "call_1".into(),
                name: "read_file".into(),
                input: json!({"path": "a.rs"}),
            },
        ],
    };
    let results = Message {
        role: Role::User,
        content: vec![
            ContentBlock::ToolResult {
                tool_use_id: "call_1".into(),
                content: ToolResultContent::Text("fn main() {}".into()),
                is_error: false,
            },
            ContentBlock::Text {
                text: "thanks".into(),
            },
        ],
    };
    let mut req = request(vec![Message::user("read a.rs"), assistant, results]);
    req.tool_choice = ToolChoice::Auto;
    req
}

#[test]
fn body_follows_chatgpt_contract() {
    let body = convert::request_body(&tool_loop_request(), ResponsesPlan::Chatgpt);

    assert_eq!(body["model"], "gpt-5.4");
    assert_eq!(body["instructions"], "be helpful");
    assert_eq!(body["store"], false);
    assert_eq!(body["stream"], true);
    assert_eq!(body["include"], json!(["reasoning.encrypted_content"]));
    for rejected in [
        "max_output_tokens",
        "temperature",
        "top_p",
        "previous_response_id",
    ] {
        assert!(body.get(rejected).is_none(), "{rejected} must be omitted");
    }
    assert_eq!(body["tools"][0]["type"], "function");
    assert_eq!(body["tools"][0]["name"], "read_file");
    assert_eq!(body["tools"][0]["parameters"]["type"], "object");
}

#[test]
fn assign_wire_keeps_optional_selectors_and_enums() {
    let schema = json!({
        "type": "object",
        "properties": {
            "agent": {"type": "string", "enum": ["researcher"]},
            "to": {"type": "string"},
            "subject": {"type": "string"},
            "prompt": {"type": "string"},
            "placement": {"type": "string", "enum": ["local", "cloud"]}
        },
        "required": ["subject", "prompt"]
    });
    let req = ModelRequest::builder("gpt-5.4", "system")
        .tools(vec![ToolDefinition::new(
            "assign",
            "Assign work",
            schema.clone(),
        )])
        .try_build()
        .unwrap();
    let body = convert::request_body(&req, ResponsesPlan::Chatgpt);
    let function = &body["tools"][0];
    assert_eq!(function["strict"], false);
    assert_eq!(function["parameters"], schema);
}

#[test]
fn body_input_maps_history_to_responses_items() {
    let body = convert::request_body(&tool_loop_request(), ResponsesPlan::Chatgpt);

    let input = body["input"].as_array().unwrap();
    let kinds: Vec<&str> = input
        .iter()
        .map(|i| i.get("type").and_then(Value::as_str).unwrap_or("user"))
        .collect();
    assert_eq!(
        kinds,
        [
            "user",
            "reasoning",
            "message",
            "function_call",
            "function_call_output",
            "user"
        ]
    );
    assert_eq!(input[1]["encrypted_content"], "opaque");
    assert!(input[3].get("namespace").is_none());
    assert_eq!(input[3]["name"], "read_file");
    assert_eq!(input[3]["arguments"], r#"{"path":"a.rs"}"#);
    assert_eq!(input[4]["call_id"], "call_1");
    assert_eq!(input[4]["output"], "fn main() {}");
}

#[test]
fn reasoning_signatures_are_recognised() {
    let ours = ContentBlock::Thinking {
        thinking: String::new(),
        signature: Some(reasoning_signature()),
    };
    let theirs = ContentBlock::Thinking {
        thinking: String::new(),
        signature: Some("sig".into()),
    };
    assert!(is_openai_reasoning(&ours));
    assert!(!is_openai_reasoning(&theirs));
    assert_eq!(
        reasoning_items(ResponsesPlan::Chatgpt, &reasoning_signature())
            .unwrap()
            .len(),
        1
    );
}

fn sse(events: &[Value]) -> String {
    events
        .iter()
        .map(|e| {
            format!(
                "event: {}\r\ndata: {e}\r\n\r\n",
                e["type"].as_str().unwrap()
            )
        })
        .collect()
}

fn tool_turn_events() -> Vec<Value> {
    vec![
        json!({"type": "response.created", "response": {"id": "resp_1", "model": "gpt-5.4"}}),
        json!({"type": "response.output_item.done", "output_index": 0, "item": {
            "type": "reasoning", "id": "rs_1", "encrypted_content": "opaque",
            "summary": [{"type": "summary_text", "text": "Need the file."}]}}),
        json!({"type": "response.output_item.added", "output_index": 1, "item": {"type": "message"}}),
        json!({"type": "response.output_text.delta", "output_index": 1, "delta": "Let me "}),
        json!({"type": "response.output_text.delta", "output_index": 1, "delta": "look."}),
        json!({"type": "response.output_item.done", "output_index": 1, "item": {"type": "message"}}),
        json!({"type": "response.output_item.added", "output_index": 2, "item": {
            "type": "function_call", "call_id": "call_9", "name": "read_file"}}),
        json!({"type": "response.function_call_arguments.delta", "output_index": 2, "delta": "{\"path\":"}),
        json!({"type": "response.function_call_arguments.delta", "output_index": 2, "delta": "\"a.rs\"}"}),
        json!({"type": "response.output_item.done", "output_index": 2, "item": {
            "type": "function_call", "call_id": "call_9", "name": "read_file", "arguments": "{\"path\":\"a.rs\"}"}}),
        json!({"type": "response.completed", "response": {"id": "resp_1", "model": "gpt-5.4",
            "usage": {"input_tokens": 120, "output_tokens": 30, "input_tokens_details": {"cached_tokens": 100}}}}),
    ]
}

fn accumulate(events: &[StreamEvent]) -> ModelResponse {
    let mut acc = StreamAccumulator::new();
    for event in events {
        acc.process(event);
    }
    acc.into_response(0, 1).expect("complete response")
}

#[test]
fn decoder_builds_text_tool_and_reasoning() {
    let mut decoder = Decoder::new("gpt-5.4", ResponsesPlan::Chatgpt);
    let events: Vec<StreamEvent> = tool_turn_events()
        .iter()
        .flat_map(|e| decoder.event(e))
        .collect();
    assert!(decoder.finished());
    let response = accumulate(&events);

    assert_eq!(response.stop_reason, StopReason::ToolUse);
    assert_eq!(response.usage.input_tokens, 120);
    assert_eq!(response.usage.output_tokens, 30);
    assert_eq!(response.usage.cache_read_input_tokens, Some(100));
    let blocks = &response.message.content;
    assert!(
        matches!(&blocks[0], ContentBlock::Thinking { thinking, .. } if thinking == "Need the file.")
    );
    assert!(is_openai_reasoning(&blocks[0]));
    assert!(matches!(&blocks[1], ContentBlock::Text { text } if text == "Let me look."));
    assert!(matches!(&blocks[2], ContentBlock::ToolUse { id, input, .. }
        if id == "call_9" && input == &json!({"path": "a.rs"})));
}

#[test]
fn json_response_object_is_accepted() {
    let body = json!({
        "id": "resp_2", "model": "gpt-5.4",
        "output": [{"type": "message", "content": [{"type": "output_text", "text": "hello"}]}],
        "usage": {"input_tokens": 5, "output_tokens": 1},
    });
    let response =
        accumulate(&Decoder::new("gpt-5.4", ResponsesPlan::Chatgpt).response_object(&body));
    assert_eq!(response.stop_reason, StopReason::EndTurn);
    assert_eq!(response.message.text_content(), "hello");
}

#[test]
fn failed_and_truncated_streams_surface_errors() {
    let mut decoder = Decoder::new("gpt-5.4", ResponsesPlan::Chatgpt);
    let events = decoder.event(&json!({"type": "response.failed",
        "response": {"error": {"message": "usage limit reached"}}}));
    assert!(
        matches!(&events[0], StreamEvent::Error { message, .. } if message == "usage limit reached")
    );

    let mut acc = StreamAccumulator::new();
    let mut decoder = Decoder::new("gpt-5.4", ResponsesPlan::Chatgpt);
    for event in &tool_turn_events()[..4] {
        for e in decoder.event(event) {
            acc.process(&e);
        }
    }
    assert!(!decoder.finished());
}

async fn serve_once(response: String) -> (std::net::SocketAddr, tokio::task::JoinHandle<String>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut raw = Vec::new();
        let mut buf = vec![0u8; 65536];
        loop {
            let n = socket.read(&mut buf).await.unwrap();
            raw.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&raw);
            if let Some(header_end) = text.find("\r\n\r\n") {
                let length = text[..header_end]
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|v| v.trim().parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                if raw.len() >= header_end + 4 + length {
                    break;
                }
            }
        }
        socket.write_all(response.as_bytes()).await.unwrap();
        String::from_utf8_lossy(&raw).to_string()
    });
    (addr, handle)
}

#[tokio::test]
async fn streams_over_http_with_bearer() {
    let body = sse(&tool_turn_events());
    let (addr, server) = serve_once(format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nx-request-id: req_7\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    ))
    .await;
    let provider = OpenAiResponsesProvider::new(format!("http://{addr}/v1")).unwrap();
    let response = provider
        .complete(request(vec![Message::user("hi")]))
        .await
        .unwrap();
    assert_eq!(response.stop_reason, StopReason::ToolUse);
    assert_eq!(response.trace.provider_request_id.as_deref(), Some("req_7"));

    let raw = server.await.unwrap();
    let lower = raw.to_ascii_lowercase();
    assert!(lower.starts_with("post /v1/responses"));
    assert!(lower.contains("authorization: bearer chatgpt-token"));
    assert!(lower.contains("accept: text/event-stream"));
    assert!(raw.contains(r#""store":false"#));
}

#[tokio::test]
async fn plan_usage_headers_reach_the_response_trace() {
    let body = sse(&tool_turn_events());
    let (addr, _server) = serve_once(format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
         x-codex-primary-used-percent: 12.5\r\nx-codex-primary-window-minutes: 300\r\n\
         x-codex-primary-reset-at: 1704069000\r\nx-codex-secondary-used-percent: 40\r\n\
         x-codex-secondary-window-minutes: 10080\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    ))
    .await;
    let provider = OpenAiResponsesProvider::new(format!("http://{addr}/v1")).unwrap();
    let response = provider
        .complete(request(vec![Message::user("hi")]))
        .await
        .unwrap();
    let windows: Vec<(&str, f64, Option<u64>)> = response
        .trace
        .plan_usage
        .iter()
        .map(|w| (w.window.as_str(), w.used, w.resets_at))
        .collect();
    assert_eq!(
        windows,
        [("5h", 0.125, Some(1_704_069_000)), ("7d", 0.4, None)]
    );
    assert!(response
        .trace
        .plan_usage
        .iter()
        .all(|w| w.plan == crate::Plan::Chatgpt));
}

#[tokio::test]
async fn json_responses_carry_request_id_and_plan_usage() {
    let body = json!({
        "id": "resp_2", "model": "gpt-5.4",
        "output": [{"type": "message", "content": [{"type": "output_text", "text": "hello"}]}],
        "usage": {"input_tokens": 5, "output_tokens": 1},
    })
    .to_string();
    let (addr, _server) = serve_once(format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nx-request-id: req_9\r\n\
         x-codex-primary-used-percent: 1\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    ))
    .await;
    let provider = OpenAiResponsesProvider::new(format!("http://{addr}/v1")).unwrap();
    let response = provider
        .complete(request(vec![Message::user("hi")]))
        .await
        .unwrap();
    assert_eq!(response.trace.provider_request_id.as_deref(), Some("req_9"));
    assert_eq!(response.trace.plan_usage.len(), 1);
    assert_eq!(response.trace.plan_usage[0].window, "primary");
}

#[tokio::test]
async fn http_errors_are_classified() {
    let body = r#"{"error":{"message":"token expired"}}"#;
    let (addr, _server) = serve_once(format!(
        "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    ))
    .await;
    let provider = OpenAiResponsesProvider::new(format!("http://{addr}/v1")).unwrap();
    let err = provider
        .complete(request(vec![Message::user("hi")]))
        .await
        .unwrap_err();
    assert!(
        matches!(err, ReasonerError::Api { status: 401, ref message } if message.contains("token expired"))
    );
}

#[tokio::test]
async fn grok_limits_and_reasoning_are_provider_specific() {
    let body = r#"{"error":{"type":"usage_limit_reached","message":"busy"}}"#;
    let (addr, server) = serve_once(format!(
        "HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )).await;
    let provider =
        OpenAiResponsesProvider::for_plan(format!("http://{addr}/v1"), ResponsesPlan::Grok)
            .unwrap();
    let mut request = tool_loop_request();
    let version = ("x-grok-client-version".into(), "1.0.13".into());
    request.extra_headers.push(version);
    let err = provider.complete(request).await.unwrap_err();
    let ReasonerError::LimitReached(limit) = err else {
        panic!("expected a Grok limit")
    };
    assert_eq!(limit.plan, Some(crate::Plan::Grok));
    assert!(limit.message.starts_with("Grok:"));
    let sent = server.await.unwrap();
    assert!(!sent.contains("rs_1"));
    assert!(sent.contains("x-grok-client-version: 1.0.13"));
    let sig = encode_reasoning(ResponsesPlan::Grok, &[json!({"type":"reasoning"})]).unwrap();
    assert!(reasoning_items(ResponsesPlan::Grok, &sig).is_some());
    assert!(reasoning_items(ResponsesPlan::Chatgpt, &sig).is_none());
}

fn salted(salt: Option<&str>, preamble: Option<&str>) -> Value {
    let mut req = request(vec![Message::user("hi")]);
    req.cache_salt = salt.map(str::to_string);
    req.system_preamble = preamble.map(str::to_string);
    convert::request_body(&req, ResponsesPlan::Chatgpt)
}

#[test]
fn no_salt_sends_the_body_as_without_the_field() {
    for preamble in [None, Some("You are Codex.")] {
        let mut unsalted = ModelRequest::builder("gpt-5.4", "be helpful")
            .request_kind(ModelRequestKind::Chat)
            .auth_token(Some("chatgpt-token".to_string()))
            .tools(vec![tool()])
            .message(Message::user("hi"))
            .try_build()
            .unwrap();
        unsalted.system_preamble = preamble.map(str::to_string);
        assert_eq!(
            salted(None, preamble),
            convert::request_body(&unsalted, ResponsesPlan::Chatgpt)
        );
    }
    assert_eq!(salted(None, None)["tools"][0]["description"], "Read a file");
}

#[test]
fn salt_scopes_the_tools_and_instructions() {
    let a = salted(Some("x:A"), None);
    let b = salted(Some("x:B"), None);

    assert_ne!(a["tools"], b["tools"]);
    assert_eq!(
        a["tools"][0]["description"],
        "Read a file\n\n[cache scope: x:A]"
    );
    assert_ne!(a["instructions"], b["instructions"]);
    assert_eq!(a["instructions"], "[cache scope: x:A]\n\nbe helpful");
    assert_eq!(b["instructions"], "[cache scope: x:B]\n\nbe helpful");
    assert_eq!(a["input"], b["input"]);
}

#[test]
fn salt_follows_the_required_preamble() {
    let a = salted(Some("x:A"), Some("You are Codex."));
    assert_eq!(
        a["instructions"],
        "You are Codex.\n\n[cache scope: x:A]\n\nbe helpful"
    );

    let mut req = request(vec![Message::user("hi")]);
    req.system = String::new();
    req.cache_salt = Some("x:B".into());
    assert_eq!(
        convert::request_body(&req, ResponsesPlan::Chatgpt)["instructions"],
        "[cache scope: x:B]"
    );
    req.system_preamble = Some("You are Codex.".into());
    assert_eq!(
        convert::request_body(&req, ResponsesPlan::Chatgpt)["instructions"],
        "You are Codex.\n\n[cache scope: x:B]"
    );
}

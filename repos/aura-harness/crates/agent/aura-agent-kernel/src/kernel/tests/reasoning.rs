use super::*;

#[tokio::test]
async fn test_reason_records_and_returns_response() {
    let (kernel, _db, _ws) = create_new_kernel();
    let request = ModelRequest::builder("test-model", "system prompt")
        .message(aura_model::Message::user("hello"))
        .try_build()
        .unwrap();
    let result = kernel.reason(request).await.unwrap();
    assert_eq!(result.entry.seq, 1);
    assert!(!result.response.message.content.is_empty());
}

/// Invariant §3 strict: when `Kernel::reason` fails because the
/// provider returned `Err`, the kernel MUST still append a
/// `Reasoning` record entry describing the failure. Drop the entry
/// and every downstream audit goes blind to the attempt.
#[tokio::test]
async fn reason_sync_error_records_failed() {
    let db_dir = TempDir::new().unwrap();
    let ws_dir = TempDir::new().unwrap();
    let agent_id = AgentId::generate();
    let store: Arc<dyn Store> = Arc::new(RocksStore::open(db_dir.path(), false).unwrap());
    let provider: Arc<dyn ModelProvider + Send + Sync> =
        Arc::new(MockProvider::new().with_failure());
    let executor = ExecutorRouter::new();
    let config = KernelConfig {
        workspace_base: ws_dir.path().to_path_buf(),
        ..KernelConfig::default()
    };
    let kernel = Kernel::new(store.clone(), provider, executor, config, agent_id).unwrap();

    let request = ModelRequest::builder("test-model", "system")
        .message(aura_model::Message::user("hello"))
        .purpose(aura_model::ModelCallPurpose::Criteria)
        .try_build()
        .unwrap();
    let err = kernel
        .reason(request)
        .await
        .expect_err("failing provider should propagate");
    assert!(matches!(err, crate::KernelError::Reasoner(_)));

    let entries = store.scan_record(agent_id, 1, 10).unwrap();
    assert_eq!(
        entries.len(),
        1,
        "reason() error path must still write exactly one Reasoning entry"
    );
    assert_eq!(entries[0].tx.tx_type, TransactionType::Reasoning);
    let payload: serde_json::Value = serde_json::from_slice(&entries[0].tx.payload).unwrap();
    assert_eq!(
        payload.get("stop_reason").and_then(|v| v.as_str()),
        Some("Error"),
        "payload must carry stop_reason=Error; got {payload}"
    );
    assert!(
        payload.get("error").and_then(|v| v.as_str()).is_some(),
        "payload must carry an error string; got {payload}"
    );
    assert_eq!(payload["model"], "test-model");
    assert_eq!(payload["purpose"], "criteria");
    assert_eq!(payload["error_detail"]["kind"], "internal");
    assert_eq!(
        payload["error_detail"]["summary"],
        "The model call failed: Mock provider configured to fail"
    );
    assert_eq!(payload["attempts"], 1);
    assert!(payload["duration_ms"].is_u64());
}

/// Answers nothing: announces one retry after a 529, then hangs.
struct OverloadedThenSilent;

#[async_trait::async_trait]
impl ModelProvider for OverloadedThenSilent {
    fn name(&self) -> &'static str {
        "overloaded-then-silent"
    }

    async fn complete(
        &self,
        _request: ModelRequest,
    ) -> Result<aura_model::ModelResponse, aura_model::ReasonerError> {
        aura_model::emit_retry(aura_model::RetryInfo {
            reason: "overloaded_529".to_string(),
            attempt: 2,
            wait_ms: 1_000,
            provider: "anthropic".to_string(),
            model: "test-model".to_string(),
            status: Some(529),
            message: Some("Overloaded".to_string()),
            plan_fallback: None,
            plan_switch: None,
        });
        std::future::pending().await
    }

    async fn health_check(&self) -> bool {
        true
    }
}

/// A call that times out after its provider retried records the retry
/// it was waiting on, and the caller's own observer still sees it.
#[tokio::test]
async fn a_timed_out_call_records_the_retry_it_was_waiting_on() {
    let db_dir = TempDir::new().unwrap();
    let ws_dir = TempDir::new().unwrap();
    let agent_id = AgentId::generate();
    let store: Arc<dyn Store> = Arc::new(RocksStore::open(db_dir.path(), false).unwrap());
    let config = KernelConfig {
        workspace_base: ws_dir.path().to_path_buf(),
        proposal_timeout_ms: 1_000,
        ..KernelConfig::default()
    };
    let provider = Arc::new(OverloadedThenSilent);
    let kernel = Kernel::new(
        store.clone(),
        provider,
        ExecutorRouter::new(),
        config,
        agent_id,
    )
    .unwrap();
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let outer: aura_model::RetryObserver = {
        let seen = Arc::clone(&seen);
        Arc::new(move |info: aura_model::RetryInfo| seen.lock().unwrap().push(info.reason))
    };
    let request = ModelRequest::builder("test-model", "system")
        .message(aura_model::Message::user("hello"))
        .try_build()
        .unwrap();
    let err = aura_model::DEBUG_RETRY_OBSERVER
        .scope(outer, kernel.reason(request))
        .await
        .expect_err("a silent provider times out");
    assert!(matches!(err, crate::KernelError::Timeout(_)));
    assert_eq!(*seen.lock().unwrap(), ["overloaded_529"]);

    let entries = store.scan_record(agent_id, 1, 10).unwrap();
    let payload = reasoning_payload(&entries[0]);
    assert_eq!(payload["stage"], "complete_timeout");
    assert_eq!(payload["attempts"], 2);
    assert_eq!(payload["error_detail"]["kind"], "timeout");
    assert_eq!(
        payload["error_detail"]["summary"],
        "The model did not answer within 1s; it was retrying after a 529 overload (attempt 2)."
    );
}

/// Invariant §3 strict: the streaming handshake error path must
/// also record a `Reasoning` entry. A stream never materialized so
/// the finalize-on-drop seam in `ReasonStreamHandle` cannot catch
/// this; the kernel itself has to emit the record entry.
#[tokio::test]
async fn reason_streaming_handshake_error_records_failed() {
    let db_dir = TempDir::new().unwrap();
    let ws_dir = TempDir::new().unwrap();
    let agent_id = AgentId::generate();
    let store: Arc<dyn Store> = Arc::new(RocksStore::open(db_dir.path(), false).unwrap());
    let provider: Arc<dyn ModelProvider + Send + Sync> =
        Arc::new(MockProvider::new().with_failure());
    let executor = ExecutorRouter::new();
    let config = KernelConfig {
        workspace_base: ws_dir.path().to_path_buf(),
        ..KernelConfig::default()
    };
    let kernel = Kernel::new(store.clone(), provider, executor, config, agent_id).unwrap();

    let request = ModelRequest::builder("test-model", "system")
        .message(aura_model::Message::user("hello"))
        .try_build()
        .unwrap();
    let err = kernel
        .reason_streaming(request)
        .await
        .err()
        .expect("failing handshake should error");
    assert!(matches!(err, crate::KernelError::Reasoner(_)));

    let entries = store.scan_record(agent_id, 1, 10).unwrap();
    assert_eq!(
        entries.len(),
        1,
        "reason_streaming() handshake error must still write exactly one Reasoning entry"
    );
    assert_eq!(entries[0].tx.tx_type, TransactionType::Reasoning);
    let payload: serde_json::Value = serde_json::from_slice(&entries[0].tx.payload).unwrap();
    assert_eq!(
        payload.get("stop_reason").and_then(|v| v.as_str()),
        Some("Error")
    );
    assert_eq!(
        payload.get("stage").and_then(|v| v.as_str()),
        Some("streaming_handshake")
    );
}

/// Who paid for a call is read off the requested model id's route
/// prefix, so every `Reasoning` entry records it as `route`, whatever
/// model name the upstream echoed back.
#[tokio::test]
async fn reasoning_entries_record_the_requested_route() {
    let route = "openrouter/anthropic/claude-sonnet-4.6";
    let request = || {
        ModelRequest::builder(route, "system")
            .message(aura_model::Message::user("hello"))
            .try_build()
            .unwrap()
    };
    let (kernel, _db, _ws) = create_new_kernel();
    let done = kernel.reason(request()).await.unwrap();
    assert_eq!(reasoning_payload(&done.entry)["route"], route);

    let (handle, _stream) = kernel.reason_streaming(request()).await.unwrap();
    let entry = handle
        .record_completed(
            "anthropic/claude-4.6-sonnet-20260101",
            aura_model::StopReason::EndTurn,
            &aura_model::Usage::default(),
            &[],
            "",
            None,
        )
        .unwrap();
    let payload = reasoning_payload(&entry);
    assert_eq!(payload["route"], route);
    assert_eq!(payload["model"], "anthropic/claude-4.6-sonnet-20260101");

    let (handle, _stream) = kernel.reason_streaming(request()).await.unwrap();
    let detail = aura_model::ErrorReport::stream("overloaded_error: Overloaded", Some("req_7"));
    let failed = handle
        .record_failed("overloaded_error: Overloaded", &detail)
        .unwrap();
    let payload = reasoning_payload(&failed);
    assert_eq!(payload["route"], route);
    assert_eq!(payload["stage"], "stream");
    assert_eq!(payload["error"], "overloaded_error: Overloaded");
    assert_eq!(payload["error_detail"]["kind"], "overloaded");
    assert_eq!(payload["error_detail"]["request_id"], "req_7");
}

/// The reply's footer shows the thinking level a turn ran at, so every
/// completed model call records the level its request asked for.
#[tokio::test]
async fn reason_records_the_requested_thinking_effort() {
    let (kernel, _db, _ws) = create_new_kernel();
    let high = kernel
        .reason(request_with_effort(Some(aura_model::ThinkingEffort::High)))
        .await
        .unwrap();
    assert_eq!(reasoning_payload(&high.entry)["thinking_effort"], "high");

    let off = kernel
        .reason(request_with_effort(Some(aura_model::ThinkingEffort::Off)))
        .await
        .unwrap();
    assert_eq!(reasoning_payload(&off.entry)["thinking_effort"], "off");

    let unset = kernel.reason(request_with_effort(None)).await.unwrap();
    assert!(
        reasoning_payload(&unset.entry)
            .get("thinking_effort")
            .is_none(),
        "a request that left the level to the provider records none"
    );
}

#[tokio::test]
async fn reason_streaming_records_the_requested_thinking_effort() {
    let (kernel, _db, _ws) = create_new_kernel();
    let (handle, _stream) = kernel
        .reason_streaming(request_with_effort(Some(aura_model::ThinkingEffort::XHigh)))
        .await
        .unwrap();
    let entry = handle
        .record_completed(
            "test-model",
            aura_model::StopReason::EndTurn,
            &aura_model::Usage::default(),
            &[],
            "",
            None,
        )
        .unwrap();
    assert_eq!(reasoning_payload(&entry)["thinking_effort"], "xhigh");

    let (handle, _stream) = kernel
        .reason_streaming(request_with_effort(None))
        .await
        .unwrap();
    let entry = handle
        .record_completed(
            "test-model",
            aura_model::StopReason::EndTurn,
            &aura_model::Usage::default(),
            &[],
            "",
            None,
        )
        .unwrap();
    assert!(reasoning_payload(&entry).get("thinking_effort").is_none());
}

#[tokio::test]
async fn test_sequence_across_process_and_reason() {
    let (kernel, _db, _ws) = create_new_kernel();

    let tx = Transaction::user_prompt(kernel.agent_id, "prompt");
    let r1 = kernel.process_direct(tx).await.unwrap();
    assert_eq!(r1.entry.seq, 1);

    let request = ModelRequest::builder("test-model", "system")
        .message(aura_model::Message::user("test"))
        .try_build()
        .unwrap();
    let r2 = kernel.reason(request).await.unwrap();
    assert_eq!(r2.entry.seq, 2);

    let tx2 = Transaction::new_chained(
        kernel.agent_id,
        TransactionType::AgentMsg,
        "response".as_bytes().to_vec(),
        None,
    );
    let r3 = kernel.process_direct(tx2).await.unwrap();
    assert_eq!(r3.entry.seq, 3);
}

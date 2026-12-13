use super::chatgpt::fetch_chatgpt_models_from;
use super::*;
use crate::model_catalog::ModelTier;
use async_trait::async_trait;
use aura_core_auth::{AuthError, CHATGPT_ACCOUNT_HEADER, CODEX_CLIENT_VERSION};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Answer one HTTP request with `body` as JSON; the handle yields the
/// lowercased raw request.
async fn serve_json_once(
    body: &'static str,
) -> (std::net::SocketAddr, tokio::task::JoinHandle<String>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = vec![0u8; 8192];
        let n = socket.read(&mut buf).await.unwrap();
        socket
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase()
    });
    (addr, server)
}

struct Linked;

#[async_trait]
impl CredentialResolver for Linked {
    async fn inference_credential(
        &self,
        provider: ProviderKind,
    ) -> Result<InferenceCredential, AuthError> {
        let header = match provider {
            ProviderKind::Chatgpt => (CHATGPT_ACCOUNT_HEADER.into(), "acct-1".into()),
            _ => ("anthropic-beta".into(), "oauth-2025-04-20".into()),
        };
        Ok(InferenceCredential {
            provider,
            bearer: "plan-token".into(),
            headers: vec![header],
            system_preamble: None,
        })
    }
}

#[tokio::test]
async fn lists_plan_models_with_the_plan_credential() {
    let body = r#"{"data":[
        {"type":"model","id":"claude-opus-5-5","display_name":"Claude Opus 5.5"},
        {"type":"model","id":"claude-sonnet-5","display_name":""}
    ],"has_more":false,"last_id":"claude-sonnet-5"}"#;
    let (addr, server) = serve_json_once(body).await;

    let models = fetch_claude_models_from(&Linked, &format!("http://{addr}"))
        .await
        .unwrap();
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].id, "claude/claude-opus-5-5");
    assert_eq!(models[0].label, "Claude Opus 5.5");
    assert_eq!(models[1].label, "claude-sonnet-5");
    assert_eq!(models[1].backend, ModelBackend::Claude);

    let raw = server.await.unwrap();
    assert!(raw.starts_with("get /v1/models?limit=1000"));
    assert!(raw.contains("authorization: bearer plan-token"));
    assert!(raw.contains("anthropic-beta: oauth-2025-04-20"));
}

#[tokio::test]
async fn lists_the_chatgpt_models_codex_offers_in_its_order() {
    // Shaped like Codex 0.177's catalog, which first lists GPT-6.3 Astra.
    let body = r#"{"models":[
        {"slug":"gpt-6-luna","display_name":"GPT-6 Luna","visibility":"list","priority":9,
         "context_window":272000,"shell_type":"shell_command"},
        {"slug":"codex-auto-review","display_name":"Auto review","visibility":"hide","priority":1},
        {"slug":"gpt-6.2-astra","display_name":"GPT-6.2 Astra","visibility":"list","priority":3,
         "context_window":272000,"max_context_window":1050000,
         "supported_reasoning_levels":[{"effort":"high","description":"Deeper"}]},
        {"slug":"gpt-6.3-astra","display_name":"GPT-6.3-Astra","visibility":"list","priority":0,
         "context_window":272000,"max_context_window":872000,
         "minimal_client_version":"0.177.0","input_modalities":["text","image","audio"]},
        {"slug":"gpt-6.2-sol","display_name":"","visibility":"list","priority":4,
         "context_window":null,"max_context_window":400000},
        {"slug":"gpt-5.4","display_name":"GPT-5.4","visibility":"none","priority":5}
    ]}"#;
    let (addr, server) = serve_json_once(body).await;

    let base = format!("http://{addr}/backend-api/codex/");
    let models = fetch_chatgpt_models_from(&Linked, &base).await.unwrap();
    let ids: Vec<&str> = models.iter().map(|(o, _)| o.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "chatgpt/gpt-6.3-astra",
            "chatgpt/gpt-6.2-astra",
            "chatgpt/gpt-6.2-sol",
            "chatgpt/gpt-6-luna"
        ]
    );
    let (newest, newest_info) = &models[0];
    assert_eq!(newest.label, "GPT-6.3-Astra");
    assert_eq!(newest.tier, ModelTier::Frontier);
    assert_eq!(newest_info.context_window, Some(272_000));
    let (astra, astra_info) = &models[1];
    assert_eq!(astra.label, "GPT-6.2 Astra");
    assert_eq!(astra.backend, ModelBackend::Chatgpt);
    assert_eq!(astra.tier, ModelTier::Frontier);
    assert!(astra.installed);
    assert_eq!(astra_info.context_window, Some(272_000));
    assert_eq!((astra_info.max_output, astra_info.price), (None, None));
    let (sol, sol_info) = &models[2];
    assert_eq!(sol.label, "gpt-6.2-sol");
    assert_eq!(sol_info.context_window, Some(400_000));

    let raw = server.await.unwrap();
    let request_line = format!(
        "get /backend-api/codex/models?client_version={} ",
        aura_core_auth::codex_client_version()
    );
    assert!(raw.starts_with(&request_line), "{raw}");
    assert!(raw.contains("authorization: bearer plan-token"));
    assert!(raw.contains("chatgpt-account-id: acct-1"));
}

/// The backend leaves out models that need a newer Codex than the client
/// names, so the list must ask as a Codex that GPT-6.3 Astra accepts.
#[test]
fn the_chatgpt_list_asks_as_a_codex_that_lists_gpt_6_3_astra() {
    let numbers =
        |version: &str| -> Vec<u32> { version.split('.').map(|n| n.parse().unwrap()).collect() };
    assert!(numbers(CODEX_CLIENT_VERSION) >= numbers("0.177.0"));
}

#[tokio::test]
async fn lists_tool_capable_openrouter_models_with_limits_and_prices() {
    let body = r#"{"data":[
        {"id":"anthropic/claude-sonnet-4.6","name":"Anthropic: Claude Sonnet 4.6",
         "context_length":200000,
         "pricing":{"prompt":"0.000003","completion":"0.000015",
                    "input_cache_read":"0.0000003","input_cache_write":"0.00000375"},
         "top_provider":{"max_completion_tokens":64000},
         "supported_parameters":["tools","reasoning"]},
        {"id":"some/no-tools","name":"No Tools","supported_parameters":["temperature"]},
        {"id":"meta-llama/llama-4:free","pricing":{"prompt":"-1","completion":"0"},
         "supported_parameters":["tools"]}
    ]}"#;
    let (addr, server) = serve_json_once(body).await;

    let models = fetch_openrouter_models_from(&Linked, &format!("http://{addr}/"))
        .await
        .unwrap();
    assert_eq!(models.len(), 2);
    let (option, info) = &models[0];
    assert_eq!(option.id, "openrouter/anthropic/claude-sonnet-4.6");
    assert_eq!(option.label, "Anthropic: Claude Sonnet 4.6");
    assert_eq!(option.backend, ModelBackend::OpenRouter);
    assert!(option.installed);
    assert_eq!(info.context_window, Some(200_000));
    assert_eq!(info.max_output, Some(64_000));
    let price = info.price.unwrap();
    assert!((price.input - 3.0).abs() < 1e-9);
    assert!((price.output - 15.0).abs() < 1e-9);
    assert!((price.cache_read - 0.3).abs() < 1e-9);
    assert!((price.cache_write - 3.75).abs() < 1e-9);

    let (free, free_info) = &models[1];
    assert_eq!(free.id, "openrouter/meta-llama/llama-4:free");
    assert_eq!(free.label, "meta-llama/llama-4:free");
    assert_eq!(free_info.context_window, None);
    assert_eq!(free_info.max_output, None);
    assert_eq!(free_info.price, None);

    let raw = server.await.unwrap();
    assert!(raw.starts_with("get /v1/models "));
    assert!(raw.contains("authorization: bearer plan-token"));
    assert!(raw.contains("anthropic-beta: oauth-2025-04-20"));
}

#[test]
fn openrouter_cache_prices_default_to_the_prompt_price() {
    let pricing = OpenRouterPricing {
        prompt: Some("0.000002".into()),
        completion: Some("0.000008".into()),
        input_cache_read: None,
        input_cache_write: Some("garbage".into()),
    };
    let price = openrouter_price(&pricing).unwrap();
    assert!((price.cache_read - 2.0).abs() < 1e-9);
    assert!((price.cache_write - 2.0).abs() < 1e-9);
}

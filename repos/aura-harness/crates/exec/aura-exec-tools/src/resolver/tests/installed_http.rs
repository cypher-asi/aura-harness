use super::*;

#[tokio::test]
async fn installed_tool_executes_via_http_callback() {
    let (_cat, resolver) = make_catalog_and_resolver();
    let endpoint = spawn_single_response_server(
        Some("Bearer test-token"),
        "200 OK",
        r#"{"ok":true,"title":"Aura OS"}"#,
    );
    let resolver = resolver.with_installed_tools(vec![InstalledToolDefinition {
        name: "brave_search_web".into(),
        description: "Search the web".into(),
        input_schema: serde_json::json!({"type":"object"}),
        endpoint,
        auth: ToolAuth::Bearer {
            token: "test-token".into(),
        },
        timeout_ms: Some(5_000),
        namespace: Some("aura_org_tools".into()),
        required_integration: None,
        runtime_execution: None,
        metadata: std::collections::HashMap::new(),
    }]);
    let (ctx, _dir) = test_context();

    let tc = ToolCall::new(
        "brave_search_web",
        serde_json::json!({"query":"aura os","count":1}),
    );
    let action = Action::delegate_tool(&tc).unwrap();
    let effect = resolver.execute(&ctx, &action).await.unwrap();
    assert_eq!(effect.status, EffectStatus::Committed);
    let result: ToolResult = serde_json::from_slice(&effect.payload).unwrap();
    assert!(result.ok, "installed tool should succeed");
    let stdout = std::str::from_utf8(&result.stdout).unwrap();
    assert!(stdout.contains("\"Aura OS\""), "stdout was: {stdout}");
}

#[tokio::test]
async fn installed_tool_http_failure_returns_failed_effect() {
    let (_cat, resolver) = make_catalog_and_resolver();
    let endpoint = spawn_single_response_server(None, "404 Not Found", r#"{"error":"missing"}"#);
    let resolver = resolver.with_installed_tools(vec![InstalledToolDefinition {
        name: "brave_search_web".into(),
        description: "Search the web".into(),
        input_schema: serde_json::json!({"type":"object"}),
        endpoint,
        auth: ToolAuth::None,
        timeout_ms: Some(5_000),
        namespace: Some("aura_org_tools".into()),
        required_integration: None,
        runtime_execution: None,
        metadata: std::collections::HashMap::new(),
    }]);
    let (ctx, _dir) = test_context();

    let tc = ToolCall::new("brave_search_web", serde_json::json!({"query":"aura os"}));
    let action = Action::delegate_tool(&tc).unwrap();
    let effect = resolver.execute(&ctx, &action).await.unwrap();
    assert_eq!(effect.status, EffectStatus::Failed);
    let result: ToolResult = serde_json::from_slice(&effect.payload).unwrap();
    let stderr = std::str::from_utf8(&result.stderr).unwrap();
    assert!(
        stderr.contains("returned status 404"),
        "stderr was: {stderr}"
    );
}

fn plain_tool(endpoint: &str) -> InstalledToolDefinition {
    InstalledToolDefinition {
        name: "org_tool".into(),
        description: "An org tool".into(),
        input_schema: serde_json::json!({"type":"object"}),
        endpoint: endpoint.into(),
        auth: ToolAuth::None,
        timeout_ms: Some(5_000),
        namespace: Some("aura_org_tools".into()),
        required_integration: None,
        runtime_execution: None,
        metadata: std::collections::HashMap::new(),
    }
}

/// Runs `tool` on `resolver` and returns its failure text.
async fn failure_of(resolver: ToolResolver, tool: InstalledToolDefinition) -> String {
    let tc = ToolCall::new(tool.name.as_str(), serde_json::json!({}));
    let resolver = resolver.with_installed_tools(vec![tool]);
    let (ctx, _dir) = test_context();
    let action = Action::delegate_tool(&tc).unwrap();
    let effect = resolver.execute(&ctx, &action).await.unwrap();
    assert_eq!(effect.status, EffectStatus::Failed);
    let result: ToolResult = serde_json::from_slice(&effect.payload).unwrap();
    String::from_utf8_lossy(&result.stderr).into_owned()
}

#[tokio::test]
async fn installed_tool_refuses_private_endpoints_by_default() {
    for endpoint in [
        "http://127.0.0.1:9/tool",
        "http://169.254.169.254/latest/meta-data",
        "http://[::ffff:10.0.0.1]/tool",
        "http://localhost:8080/tool",
    ] {
        let (_cat, resolver) = make_catalog_and_resolver_with(Default::default());
        let stderr = failure_of(resolver, plain_tool(endpoint)).await;
        assert!(
            stderr.contains("is a local or private address"),
            "{endpoint}: {stderr}"
        );
    }
}

#[tokio::test]
async fn runtime_provider_base_url_is_guarded_too() {
    let (_cat, resolver) = make_catalog_and_resolver_with(Default::default());
    let mut tool = plain_tool("http://unused.local");
    tool.name = "github_list_repos".into();
    tool.runtime_execution = Some(provider_runtime(
        "github",
        "http://10.0.0.7".into(),
        runtime_integration(
            "github-default",
            InstalledToolRuntimeAuth::AuthorizationBearer {
                token: "gh-test".into(),
            },
        ),
    ));
    let stderr = failure_of(resolver, tool).await;
    assert!(
        stderr.contains("`10.0.0.7` is a local or private address"),
        "{stderr}"
    );
}

#[tokio::test]
async fn installed_tool_reaches_a_configured_private_origin() {
    let endpoint = spawn_single_response_server(None, "200 OK", r#"{"ok":true}"#);
    let port = endpoint.rsplit(':').next().unwrap();
    let access = net_guard::PrivateAccess::origins([format!("http://localhost:{port}").as_str()]);
    let (_cat, resolver) = make_catalog_and_resolver_with(access);
    let resolver = resolver.with_installed_tools(vec![plain_tool(&endpoint)]);
    let (ctx, _dir) = test_context();
    let tc = ToolCall::new("org_tool", serde_json::json!({}));
    let action = Action::delegate_tool(&tc).unwrap();
    let effect = resolver.execute(&ctx, &action).await.unwrap();
    assert_eq!(effect.status, EffectStatus::Committed);
}

#[tokio::test]
async fn installed_tool_executes_via_runtime_provider_path() {
    let (_cat, resolver) = make_catalog_and_resolver();
    let endpoint = spawn_single_response_server(
        Some("Bearer gh-test"),
        "200 OK",
        r#"[{"name":"aura","full_name":"cypher-asi/aura","private":false,"html_url":"https://github.com/cypher-asi/aura","default_branch":"main","description":"Aura"}]"#,
    );
    let resolver = resolver.with_installed_tools(vec![InstalledToolDefinition {
        name: "github_list_repos".into(),
        description: "List GitHub repos".into(),
        input_schema: serde_json::json!({"type":"object"}),
        endpoint: "http://unused.local".into(),
        auth: ToolAuth::None,
        timeout_ms: Some(5_000),
        namespace: Some("aura_org_tools".into()),
        required_integration: None,
        runtime_execution: Some(InstalledToolRuntimeExecution::AppProvider(
            InstalledToolRuntimeProviderExecution {
                provider: "github".into(),
                base_url: endpoint,
                static_headers: std::collections::HashMap::new(),
                integrations: vec![InstalledToolRuntimeIntegration {
                    integration_id: "github-default".into(),
                    base_url: None,
                    auth: InstalledToolRuntimeAuth::AuthorizationBearer {
                        token: "gh-test".into(),
                    },
                    provider_config: std::collections::HashMap::new(),
                }],
            },
        )),
        metadata: std::collections::HashMap::new(),
    }]);
    let (ctx, _dir) = test_context();

    let tc = ToolCall::new("github_list_repos", serde_json::json!({}));
    let action = Action::delegate_tool(&tc).unwrap();
    let effect = resolver.execute(&ctx, &action).await.unwrap();
    assert_eq!(effect.status, EffectStatus::Committed);
    let result: ToolResult = serde_json::from_slice(&effect.payload).unwrap();
    assert!(result.ok, "runtime-installed tool should succeed");
    let stdout = std::str::from_utf8(&result.stdout).unwrap();
    assert!(
        stdout.contains("\"cypher-asi/aura\""),
        "stdout was: {stdout}"
    );
}

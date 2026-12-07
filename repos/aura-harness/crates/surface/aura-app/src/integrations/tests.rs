use super::*;
use async_trait::async_trait;
use aura_engine_integrations::{
    Access, AuthKind, HealthReport, Integration, IntegrationContext, IntegrationError, KeyAuth,
    Manifest, MemorySecrets, ToolEffect, ToolSpec,
};
use aura_exec_tools::ToolConfig;
use aura_ui::events::IntegrationAction;

/// A connected-by-key integration with one tool, `echo`.
struct Echo(Manifest);

impl Echo {
    fn new() -> Self {
        let mut manifest = Manifest::new(IntegrationId::new("echo-svc").unwrap(), "Echo");
        manifest.auth = AuthKind::ApiKey(KeyAuth {
            label: "Key".to_string(),
            env: Vec::new(),
            hint: String::new(),
        });
        manifest.tools = vec![ToolSpec {
            name: "say".to_string(),
            description: "Say it".to_string(),
            input_schema: serde_json::json!({"type": "object"}),
            effect: ToolEffect::Read,
            timeout: None,
            on_node: None,
        }];
        Self(manifest)
    }
}

#[async_trait]
impl Integration for Echo {
    fn manifest(&self) -> &Manifest {
        &self.0
    }

    async fn health(&self, _ctx: &IntegrationContext) -> Result<HealthReport, IntegrationError> {
        Ok(HealthReport::new("ok"))
    }
}

pub(super) fn service(secrets: Arc<MemorySecrets>) -> Integrations {
    let mut registry = Registry::new(secrets);
    registry.add(Arc::new(Echo::new())).unwrap();
    Integrations::with_registry(registry, BuiltinOptions::default())
}

fn has(service: &Integrations, agent: &str, tool: &str) -> bool {
    let mut executor = ToolExecutor::new(ToolConfig::default());
    service.register_tools(&mut executor, agent, None);
    executor.has_tool(tool)
}

#[tokio::test]
async fn the_built_ins_are_listed_after_the_service_own_integrations() {
    let service = service(Arc::default());
    let ids: Vec<&str> = service
        .registry()
        .list()
        .iter()
        .map(|m| m.id.as_str())
        .collect();
    assert_eq!(
        ids,
        [
            "echo-svc",
            "github",
            "boxd",
            "runpod",
            "render-network",
            "render-hosting",
            "vercel",
            "heroku"
        ]
    );
}

fn offered(service: &Integrations, agent: &str) -> Vec<String> {
    service
        .tool_definitions(agent, None)
        .into_iter()
        .map(|definition| definition.name)
        .collect()
}

#[tokio::test]
async fn a_connected_integrations_tools_reach_allowed_agents_only() {
    let service = service(Arc::default());
    service.refresh().await;
    assert!(offered(&service, "agent-a").is_empty(), "not connected yet");
    // Registered anyway, so connecting later needs no new kernel; the
    // call itself is refused until then.
    assert!(has(&service, "agent-a", "echo_svc_say"));
    let early = service
        .registry()
        .call("echo-svc", "say", serde_json::json!({}), ("agent-a", None))
        .await;
    assert!(early.is_err());

    let registry = service.registry();
    registry
        .connect("echo-svc", Secret::new("k"))
        .await
        .unwrap();
    service.refresh().await;
    assert_eq!(offered(&service, "agent-a"), ["echo_svc_say"]);

    registry
        .set_access(
            "echo-svc",
            Access::Only {
                agents: vec!["agent-b".to_string()],
                channels: Vec::new(),
            },
        )
        .await
        .unwrap();
    assert!(!has(&service, "agent-a", "echo_svc_say"));
    assert!(has(&service, "agent-b", "echo_svc_say"));
    assert!(offered(&service, "agent-a").is_empty());
    assert_eq!(offered(&service, "agent-b"), ["echo_svc_say"]);
}

#[tokio::test]
async fn a_stored_github_token_is_kept_for_the_repo_tab() {
    let secrets = Arc::new(MemorySecrets::default());
    let github = IntegrationId::new("github").unwrap();
    secrets.put(&github, &Secret::new("ghp_stored")).unwrap();
    let service = service(secrets);
    assert_eq!(service.github_token(), None, "not read before a refresh");
    service.refresh().await;
    if std::env::var_os("GH_TOKEN").is_none() && std::env::var_os("GITHUB_TOKEN").is_none() {
        assert_eq!(service.github_token().as_deref(), Some("ghp_stored"));
    }
}

#[tokio::test]
async fn the_panel_shows_each_actions_result_and_a_failure_as_failed() {
    use aura_ui::events::IntegrationState;
    let service = service(Arc::default());
    let connect = IntegrationAction::Connect {
        secret: "k".to_string(),
    };
    let note = service.run("echo-svc", connect).await.unwrap();
    assert!(note.0, "{note:?}");
    service.note("echo-svc".to_string(), note);
    let configure = IntegrationAction::Configure {
        key: "console_url".to_string(),
        value: "not a url".to_string(),
    };
    let failed = service.run("boxd", configure).await.unwrap();
    assert!(!failed.0);
    service.note("boxd".to_string(), failed);

    let panel = service.panel().await;
    let echo = panel.iter().find(|view| view.id == "echo-svc").unwrap();
    assert_eq!(echo.state, IntegrationState::Connected);
    let said = echo.note.as_ref().map(|note| (note.text.as_str(), note.ok));
    assert_eq!(said, Some(("connected: ok", true)));
    assert_eq!(echo.tools, ["echo_svc_say"]);
    assert!(echo.stored);
    let boxd = panel.iter().find(|view| view.id == "boxd").unwrap();
    assert_eq!(boxd.state, IntegrationState::Failed);
    assert_eq!(boxd.takes_key.as_deref(), Some("API key"));
    let github = panel.iter().find(|view| view.id == "github").unwrap();
    assert_eq!(github.login.as_deref(), Some("gh auth login"));
    let keys: Vec<&str> = github.config.iter().map(|f| f.key.as_str()).collect();
    assert_eq!(
        keys,
        ["commit_credit"],
        "the unset API URL override is hidden"
    );
    assert_eq!(
        boxd.config.len(),
        0,
        "a rejected value is not saved, so still hidden"
    );
    let set = IntegrationAction::Configure {
        key: "api_url".to_string(),
        value: "https://ghe.example.com/api/v3".to_string(),
    };
    assert!(service.run("github", set).await.unwrap().0);
    let panel = service.panel().await;
    let github = panel.iter().find(|view| view.id == "github").unwrap();
    assert_eq!(github.config.len(), 2, "shown once set");
    let runpod = panel.iter().find(|view| view.id == "runpod").unwrap();
    assert_eq!(runpod.takes_key.as_deref(), Some("API key"));
    assert_eq!(runpod.tools.len(), 10);
    assert!(runpod.tools.iter().any(|tool| tool == "runpod_create_pod"));
}

#[tokio::test]
async fn render_network_takes_an_access_token_and_offers_only_the_estimate() {
    let panel = service(Arc::default()).panel().await;
    let render = panel.iter().find(|view| view.id == "render-network");
    let render = render.unwrap();
    assert_eq!(render.takes_key.as_deref(), Some("Access token"));
    assert_eq!(render.tools, ["render_network_estimate"]);
}

#[tokio::test]
async fn each_note_is_numbered_after_the_last_even_when_it_says_the_same() {
    let service = service(Arc::default());
    service.note("echo-svc".to_string(), (true, "ok".to_string()));
    service.note("boxd".to_string(), (false, "boxd answered 401".to_string()));
    service.note("echo-svc".to_string(), (true, "ok".to_string()));
    let panel = service.panel().await;
    let note = |id: &str| {
        let view = panel.iter().find(|view| view.id == id).unwrap();
        view.note.as_ref().map(|note| (note.ok, note.seq))
    };
    assert_eq!(note("boxd"), Some((false, 2)));
    assert_eq!(note("echo-svc"), Some((true, 3)));
    assert_eq!(note("github"), None, "no action yet");
}

#[test]
fn runpod_reads_are_invocations_and_the_rest_network_calls() {
    let classes = service(Arc::default()).tool_classes();
    assert_eq!(classes["runpod_list_pods"], ToolModeClass::Invoke);
    assert_eq!(classes["runpod_balance"], ToolModeClass::Invoke);
    assert_eq!(classes["echo_svc_say"], ToolModeClass::Invoke);
    for risky in [
        "runpod_create_pod",
        "runpod_pod_action",
        "runpod_run_job",
        "runpod_terminate_pod",
    ] {
        assert_eq!(classes[risky], ToolModeClass::Network, "{risky}");
    }
}

/// The service over a registry whose settings live in `file`.
fn service_on(file: &std::path::Path, secrets: Arc<MemorySecrets>) -> Integrations {
    let mut registry = Registry::new(secrets)
        .with_settings_file(file.to_path_buf())
        .unwrap();
    registry.add(Arc::new(Echo::new())).unwrap();
    Integrations::with_registry(registry, BuiltinOptions::default())
}

fn set(key: &str, value: &str) -> aura_ui::events::IntegrationFieldValue {
    aura_ui::events::IntegrationFieldValue {
        key: key.to_string(),
        value: value.to_string(),
    }
}

fn save(config: Vec<aura_ui::events::IntegrationFieldValue>) -> IntegrationAction {
    IntegrationAction::Save {
        changes: aura_ui::events::IntegrationChanges {
            config,
            credentials: None,
        },
    }
}

/// Setting `key` of integration `id` as the panel shows it.
async fn shown(service: &Integrations, id: &str, key: &str) -> Option<String> {
    let panel = service.panel().await;
    let view = panel.iter().find(|view| view.id == id)?;
    let field = view.config.iter().find(|field| field.key == key)?;
    field.value.clone()
}

#[tokio::test]
async fn a_save_persists_its_settings_for_the_next_run() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.json");
    let service = service_on(&file, Arc::default());
    let changes = vec![set("max_hourly_usd", "3.5"), set("max_gpu_count", "2")];
    let said = service.run("runpod", save(changes)).await.unwrap();
    assert_eq!(said, (true, "saved".to_string()));

    let again = service_on(&file, Arc::default());
    let value = shown(&again, "runpod", "max_hourly_usd").await;
    assert_eq!(value.as_deref(), Some("3.5"));
    let value = shown(&again, "runpod", "max_gpu_count").await;
    assert_eq!(value.as_deref(), Some("2"));
}

#[tokio::test]
async fn a_save_with_a_key_checks_and_stores_it() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecrets::default());
    let service = service_on(&dir.path().join("config.json"), Arc::clone(&secrets));
    let action = IntegrationAction::Save {
        changes: aura_ui::events::IntegrationChanges {
            config: Vec::new(),
            credentials: Some(aura_ui::events::IntegrationCredentials::Key {
                secret: "k-1".to_string(),
            }),
        },
    };
    let said = service.run("echo-svc", action).await.unwrap();
    assert_eq!(said, (true, "saved; connected: ok".to_string()));
    let echo = IntegrationId::new("echo-svc").unwrap();
    let stored = secrets.get(&echo).unwrap().unwrap();
    assert_eq!(stored.expose(), "k-1");
}

#[tokio::test]
async fn a_refused_value_stops_the_save_there() {
    let dir = tempfile::tempdir().unwrap();
    let service = service_on(&dir.path().join("config.json"), Arc::default());
    let changes = vec![
        set("max_hourly_usd", "4"),
        set("max_gpu_count", "1.5"),
        set("max_running_pods", "9"),
    ];
    let (ok, said) = service.run("runpod", save(changes)).await.unwrap();
    assert!(!ok);
    assert!(said.contains("must be a whole number"), "{said}");
    let kept = shown(&service, "runpod", "max_hourly_usd").await;
    assert_eq!(kept.as_deref(), Some("4"), "what came before is kept");
    let gpus = shown(&service, "runpod", "max_gpu_count").await;
    assert_ne!(gpus.as_deref(), Some("1.5"));
}

#[test]
fn the_views_check_says_what_the_engines_says() {
    use aura_engine_integrations::FieldKind;
    let number = |min, max, integer| FieldKind::Number { min, max, integer };
    let kinds = [
        FieldKind::Text,
        FieldKind::Url,
        FieldKind::Bool,
        FieldKind::Choice(vec!["off".into(), "co-author".into()]),
        number(None, None, false),
        number(Some(0.0), Some(8.0), true),
        number(Some(0.5), None, false),
    ];
    let values = [
        "x",
        "https://a",
        "http://b",
        "ftp://c",
        "true",
        "false",
        "yes",
        "off",
        "co-author",
        "0",
        "0.25",
        "2",
        "2.5",
        "9",
        "-1",
        "NaN",
        "inf",
        " 3 ",
    ];
    for kind in &kinds {
        let view = super::ui::field_kind(kind);
        for value in values {
            let trimmed = value.trim();
            assert_eq!(
                view.reject(value),
                kind.reject(trimmed),
                "{kind:?} {value:?}"
            );
        }
    }
}

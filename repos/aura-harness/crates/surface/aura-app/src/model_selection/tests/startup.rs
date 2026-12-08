use super::*;

#[test]
fn chat_picks_survive_restart_independently_of_the_global_model() {
    use aura_core_types::AgentId;

    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("tui.json");
    // Legacy prefs have no chat picks.
    std::fs::write(&path, r#"{"model":"local/saved","thinking":"high"}"#).unwrap();
    let start = |env_model: Option<&str>| {
        let mut config = AgentLoopConfig::for_agent("seed");
        ModelSelection::init_with_prefs(
            &mut config,
            AuthSummary::default(),
            Some(path.clone()),
            env_model,
        )
    };
    let first = AgentId::new([1; 32]);
    let second = AgentId::new([2; 32]);
    {
        let mut models = start(Some("local/process-only"));
        models.select_for(first, LOCAL).unwrap();
        models.select_for(second, "Gate").unwrap();
        assert!(models.select_for(first, "").is_err());
    }
    {
        let mut models = start(None);
        assert_eq!(models.current(), "local/saved");
        assert_eq!(models.thinking_display(), "high");
        assert_eq!(models.pick(first), Some(LOCAL));
        assert_eq!(models.pick(second), Some(GATE_MODEL_ID));
        models
            .select(&mut AgentLoopConfig::for_agent("seed"), "local/new")
            .unwrap();
    }
    {
        let mut models = start(Some("local/process-only"));
        assert_eq!(models.pick(first), Some(LOCAL));
        models.clear_for(first);
    }
    let models = start(None);
    assert_eq!(models.pick(first), None);
    assert_eq!(models.pick(second), Some(GATE_MODEL_ID));
    assert_eq!(models.current(), "local/new");
    assert_eq!(models.thinking_display(), "high");
}

#[test]
fn startup_defaults_to_gate() {
    assert_eq!(resolve_startup_model(None, None, |_| false), GATE_MODEL_ID);
    assert_eq!(
        resolve_startup_model(Some("  "), None, |_| true),
        GATE_MODEL_ID
    );
}

#[test]
fn startup_env_model_wins() {
    assert_eq!(
        resolve_startup_model(Some("aura-claude-opus-4-7"), Some(LOCAL), |_| false),
        "aura-claude-opus-4-7"
    );
}

#[test]
fn startup_persisted_model_requires_its_sign_in() {
    let guest = AuthSummary::default();
    let zos = signed_in(Some("alice"), &[]);
    let claude = signed_in(None, &[ProviderKind::Claude]);
    let start = |persisted: &str, auth: &AuthSummary| {
        resolve_startup_model(None, Some(persisted), |id| usable(auth, id))
    };
    assert_eq!(start("aura-claude-sonnet-4-6", &guest), GATE_MODEL_ID);
    assert_eq!(
        start("aura-claude-sonnet-4-6", &zos),
        "aura-claude-sonnet-4-6"
    );
    assert_eq!(start("local/llama3.2:3b", &guest), "local/llama3.2:3b");
    assert_eq!(start("claude/claude-sonnet-4-6", &zos), GATE_MODEL_ID);
    assert_eq!(
        start("claude/claude-sonnet-4-6", &claude),
        "claude/claude-sonnet-4-6"
    );
    assert_eq!(start(GATE_MODEL_ID, &guest), GATE_MODEL_ID);
}

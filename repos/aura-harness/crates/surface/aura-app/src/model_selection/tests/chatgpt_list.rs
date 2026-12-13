use super::*;

/// What Codex 0.177 lists for a ChatGPT Pro plan, with its labels and in
/// its order.
const CODEX_LIST: [(&str, &str); 11] = [
    ("chatgpt/gpt-6.3-astra", "GPT-6.3-Astra"),
    ("chatgpt/gpt-6.2-sol", "GPT-6.2-Sol"),
    ("chatgpt/gpt-6.2-astra", "GPT-6.2-Astra"),
    ("chatgpt/gpt-6.1-terra", "GPT-6.1 Terra"),
    ("chatgpt/gpt-6.1-sol", "GPT-6.1-Sol"),
    ("chatgpt/gpt-6-astra", "GPT-6-Astra"),
    ("chatgpt/gpt-6-sol", "GPT-6-Sol"),
    ("chatgpt/gpt-6-luna", "GPT-6-Luna"),
    ("chatgpt/gpt-5.6-sol", "GPT-5.6-Sol"),
    ("chatgpt/gpt-5.6-terra", "GPT-5.6-Terra"),
    ("chatgpt/gpt-5.6-luna", "GPT-5.6-Luna"),
];

fn chatgpt() -> AuthSummary {
    signed_in(None, &[ProviderKind::Chatgpt])
}

fn listed(models: &[(&str, &str)]) -> Vec<ModelOption> {
    models
        .iter()
        .map(|(id, label)| ModelOption {
            id: (*id).to_string(),
            label: (*label).to_string(),
            backend: backend_for(id),
            installed: true,
            tier: infer_tier(id),
        })
        .collect()
}

/// `selection` with the plan's list taken in directly: through
/// `chatgpt_listed` it would publish process-wide limits.
fn with_codex_list(mut selection: ModelSelection) -> ModelSelection {
    selection.set_backend_models(ModelBackend::Chatgpt, listed(&CODEX_LIST));
    selection
}

fn chatgpt_ids(selection: &ModelSelection) -> Vec<String> {
    selection
        .options()
        .into_iter()
        .filter(|o| backend_for(&o.id) == ModelBackend::Chatgpt)
        .map(|o| o.id)
        .collect()
}

#[test]
fn the_picker_shows_every_model_the_chatgpt_plan_lists_in_its_order() {
    let (selection, _) = selection_on(chatgpt(), GATE_MODEL_ID);
    let selection = with_codex_list(selection);
    assert_eq!(chatgpt_ids(&selection), CODEX_LIST.map(|(id, _)| id));
    let astra = selection
        .options()
        .into_iter()
        .find(|o| o.id == "chatgpt/gpt-6.3-astra")
        .unwrap();
    assert_eq!(astra.label, "GPT-6.3-Astra");
    assert_eq!(astra.group, "ChatGPT plan (direct)");
    assert!(astra.available);
}

#[test]
fn chatgpt_and_astra_name_the_plans_strongest_model() {
    for (typed, expected) in [
        ("chatgpt", "chatgpt/gpt-6.3-astra"),
        ("astra", "chatgpt/gpt-6.3-astra"),
        ("gpt", "chatgpt/gpt-6.3-astra"),
        ("astra 6.3", "chatgpt/gpt-6.3-astra"),
        ("astra 6.2", "chatgpt/gpt-6.2-astra"),
        ("GPT-6.2-Astra", "chatgpt/gpt-6.2-astra"),
        ("GPT-6-Astra", "chatgpt/gpt-6-astra"),
        ("sol", "chatgpt/gpt-6.2-sol"),
        ("chatgpt sol 6.1", "chatgpt/gpt-6.1-sol"),
        ("sol 5.6", "chatgpt/gpt-5.6-sol"),
        ("terra", "chatgpt/gpt-6.1-terra"),
        ("luna", "chatgpt/gpt-6-luna"),
    ] {
        let (selection, mut config) = selection_on(chatgpt(), GATE_MODEL_ID);
        let mut selection = with_codex_list(selection);
        selection.select(&mut config, typed).expect(typed);
        assert_eq!(selection.current(), expected, "{typed}");
        assert_eq!(config.model, expected, "{typed}");
    }
}

#[test]
fn the_built_in_list_also_names_astra_first() {
    for typed in ["chatgpt", "astra"] {
        let (mut selection, mut config) = selection_on(chatgpt(), GATE_MODEL_ID);
        selection.select(&mut config, typed).expect(typed);
        assert_eq!(selection.current(), "chatgpt/gpt-6.3-astra", "{typed}");
    }
}

#[test]
fn the_plans_astra_wins_over_other_routes_listing_it() {
    let everything = signed_in(
        Some("alice"),
        &[ProviderKind::Chatgpt, ProviderKind::OpenRouter],
    );
    let (selection, mut config) = selection_on(everything, "aura-claude-sonnet-4-6");
    let mut selection = with_codex_list(selection);
    selection.set_backend_models(
        ModelBackend::OpenRouter,
        listed(&[("openrouter/openai/gpt-6.3-astra", "OpenAI: GPT-6.3 Astra")]),
    );
    selection.select(&mut config, "astra").expect("astra");
    assert_eq!(selection.current(), "chatgpt/gpt-6.3-astra");
}

#[test]
fn chatgpt_without_the_plan_names_the_sign_in_it_needs() {
    let (mut selection, mut config) = selection(Some("alice"));
    let err = selection.select(&mut config, "chatgpt").unwrap_err();
    assert!(
        err.starts_with("\"chatgpt\" matches chatgpt/gpt-6.3-astra: "),
        "{err}"
    );
    assert!(err.contains("/login chatgpt"), "{err}");
}

/// The only test here that takes in a listing through `chatgpt_listed`,
/// which publishes the context windows it gives process-wide; its ids
/// are its own.
#[test]
fn a_chatgpt_list_is_saved_checked_against_the_pick_and_stands_in_when_one_fails() {
    let home = tempfile::tempdir().unwrap();
    let fresh = [
        ("chatgpt/gpt-6.2-astra-list-test", "GPT-6.2 Astra"),
        ("chatgpt/gpt-6-luna-list-test", "GPT-6 Luna"),
    ];
    let entries: Vec<(ModelOption, LiveModelInfo)> = listed(&fresh)
        .into_iter()
        .map(|option| {
            let info = LiveModelInfo {
                context_window: Some(272_000),
                max_output: None,
                price: None,
            };
            (option, info)
        })
        .collect();

    let (mut stale, _) = selection_on(chatgpt(), "chatgpt/gpt-5.4");
    let note = stale.chatgpt_listed(Err("timed out".to_string())).unwrap();
    assert!(note.contains("ChatGPT plan's model list"), "{note}");
    assert!(
        note.contains("timed out") && note.contains("built-in list"),
        "{note}"
    );
    assert!(note.contains("/model chatgpt/<model-id>"), "{note}");
    assert!(chatgpt_ids(&stale).contains(&"chatgpt/gpt-6.3-astra".to_string()));

    stale.prefs_path = Some(home.path().join("tui.json"));
    let note = stale.chatgpt_listed(Ok(entries.clone())).unwrap();
    assert!(
        note.starts_with("chatgpt/gpt-5.4 is no longer on your ChatGPT plan's model list"),
        "{note}"
    );
    assert!(
        note.contains("such as GPT-6.2 Astra (/model chatgpt)"),
        "{note}"
    );
    assert_eq!(stale.current(), "chatgpt/gpt-5.4", "the pick is kept");
    assert!(home.path().join(CHATGPT_MODELS_FILE).exists());
    assert_eq!(
        aura_engine::model_context::context_window_for_model(fresh[0].0),
        272_000,
        "the listed window wins"
    );

    let (mut listed_pick, _) = selection_on(chatgpt(), fresh[1].0);
    assert_eq!(listed_pick.chatgpt_listed(Ok(entries)), None);

    let (mut later, _) = selection_on(chatgpt(), GATE_MODEL_ID);
    later.prefs_path = Some(home.path().join("tui.json"));
    let note = later.chatgpt_listed(Ok(Vec::new())).unwrap();
    assert!(note.contains("it listed no models"), "{note}");
    assert!(note.contains("saved when it last loaded"), "{note}");
    assert_eq!(chatgpt_ids(&later), fresh.map(|(id, _)| id));
}

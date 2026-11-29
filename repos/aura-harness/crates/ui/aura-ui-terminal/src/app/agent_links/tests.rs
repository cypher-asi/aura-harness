use super::*;

fn agent(id: &str, code: &str) -> AgentSummary {
    AgentSummary {
        id: id.to_string(),
        name: format!("agent {id}"),
        code: Some(code.to_string()),
        ..AgentSummary::default()
    }
}

fn codes() -> AgentCodes {
    AgentCodes::of(&[
        agent("a1", "RUS207"),
        agent("b2", "FEN6"),
        agent("c3", "COO2"),
    ])
}

fn found(codes: &AgentCodes, text: &str) -> Vec<(String, String)> {
    codes
        .find_in(text)
        .into_iter()
        .map(|(range, id)| (text[range].to_string(), id.to_string()))
        .collect()
}

#[test]
fn known_codes_are_found_with_or_without_an_at() {
    let codes = codes();
    assert_eq!(
        found(&codes, "Ask RUS207, then @FEN6 (and COO2)."),
        [
            ("RUS207".to_string(), "a1".to_string()),
            ("@FEN6".to_string(), "b2".to_string()),
            ("COO2".to_string(), "c3".to_string()),
        ]
    );
}

#[test]
fn unknown_codes_and_codes_inside_words_stay_plain() {
    let codes = codes();
    for text in [
        "ABC12 and HTTP2",
        "XRUS207",
        "RUS207x",
        "RUS2070",
        "RUS207_old",
        "path/RUS207",
        "v1.RUS207",
        "rus207",
        "me@FEN6",
        "",
    ] {
        assert!(found(&codes, text).is_empty(), "{text:?}");
    }
}

#[test]
fn a_code_two_agents_share_is_no_link() {
    let codes = AgentCodes::of(&[
        agent("a1", "RUS1"),
        agent("b2", "RUS1"),
        agent("a1", "RUS1"),
    ]);
    assert_eq!(codes.id_of("RUS1"), None);
    let same = AgentCodes::of(&[agent("a1", "RUS1"), agent("a1", "RUS1")]);
    assert_eq!(
        same.id_of("RUS1"),
        Some("a1"),
        "the same agent twice is fine"
    );
}

#[test]
fn the_fingerprint_changes_only_with_the_codes() {
    let one = codes();
    let reordered = AgentCodes::of(&[
        agent("c3", "COO2"),
        agent("a1", "RUS207"),
        agent("b2", "FEN6"),
    ]);
    assert_eq!(one.fingerprint(), reordered.fingerprint());
    let more = AgentCodes::of(&[
        agent("a1", "RUS207"),
        agent("b2", "FEN6"),
        agent("c3", "COO2"),
        agent("d4", "REV69"),
    ]);
    assert_ne!(one.fingerprint(), more.fingerprint());
}

#[test]
fn agent_links_name_their_agent() {
    assert_eq!(agent_link_id("aura-agent:a1"), Some("a1"));
    assert_eq!(agent_link_id("aura-agent:"), None);
    assert_eq!(agent_link_id("https://x.dev"), None);
}

#[test]
fn the_tooltip_says_kind_and_status() {
    let mut working = agent("a1", "RUS207");
    working.definition = Some("rust-engineer".to_string());
    working.running = true;
    assert_eq!(agent_status(&working, false), "working");
    let mut failed = working.clone();
    failed.error = Some("boom".to_string());
    assert_eq!(agent_status(&failed, false), "failed");
    let idle = agent("b2", "FEN6");
    assert_eq!(agent_status(&idle, false), "idle");
    assert_eq!(agent_status(&idle, true), "archived");
}

#[test]
fn text_around_a_code_may_be_any_unicode() {
    let codes = codes();
    assert_eq!(
        found(&codes, "→ ping RUS207 · “FEN6” é"),
        [
            ("RUS207".to_string(), "a1".to_string()),
            ("FEN6".to_string(), "b2".to_string()),
        ]
    );
    assert!(found(&codes, "éRUS207").is_empty(), "a letter before it");
}

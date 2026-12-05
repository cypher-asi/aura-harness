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

fn named(id: &str, name: &str, code: &str) -> AgentSummary {
    AgentSummary {
        name: name.to_string(),
        ..agent(id, code)
    }
}

#[test]
fn distinctive_names_are_found_beside_codes() {
    let codes = AgentCodes::of(&[
        named("a1", "rust-engineer #401", "RUS401"),
        named("b2", "Agent 2", "AGE2"),
    ]);
    assert_eq!(
        found(&codes, "RUS401 rust-engineer #401 asked Agent 2."),
        [
            ("RUS401".to_string(), "a1".to_string()),
            ("rust-engineer #401".to_string(), "a1".to_string()),
            ("Agent 2".to_string(), "b2".to_string()),
        ]
    );
}

#[test]
fn plain_shared_and_joined_names_stay_plain() {
    let codes = AgentCodes::of(&[
        named("a1", "Reviewer", "REV1"),
        named("b2", "twin 7", "TWI1"),
        named("c3", "twin 7", "TWI2"),
        named("d4", "rust-engineer #4", "RUS4"),
        named("e5", "v2", "VEE1"),
    ]);
    for text in [
        "the Reviewer said so",
        "ask twin 7",
        "rust-engineer #401",
        "xrust-engineer #4",
        "version v2 is out",
    ] {
        assert!(
            found(&codes, text).is_empty(),
            "{text:?}: {:?}",
            found(&codes, text)
        );
    }
    assert_eq!(
        found(&codes, "(rust-engineer #4)"),
        [("rust-engineer #4".to_string(), "d4".to_string())]
    );
}

#[test]
fn the_longer_of_two_overlapping_names_is_kept() {
    let codes = AgentCodes::of(&[
        named("a1", "Agent 2", "AGE2"),
        named("b2", "Agent 2 helper", "AGE3"),
    ]);
    assert_eq!(
        found(&codes, "ask Agent 2 helper now"),
        [("Agent 2 helper".to_string(), "b2".to_string())]
    );
}

#[test]
fn the_fingerprint_changes_with_the_names() {
    let one = AgentCodes::of(&[named("a1", "Agent 2", "AGE2")]);
    let renamed = AgentCodes::of(&[named("a1", "Agent 3", "AGE2")]);
    assert_ne!(one.fingerprint(), renamed.fingerprint());
}

#[test]
fn a_header_label_resolves_by_code_or_by_a_name_one_agent_has() {
    let mut worker = agent("d4", "WK1");
    worker.name = "Worker".to_string();
    let codes = AgentCodes::of(&[agent("a1", "RUS207"), worker]);
    for (label, want) in [
        ("RUS207", Some("a1")),
        ("RUS207 ↩", Some("a1")),
        ("@RUS207", Some("a1")),
        ("Worker", Some("d4")),
        ("agent a1", Some("a1")),
        ("You", None),
        ("Inbox", None),
        ("", None),
    ] {
        assert_eq!(codes.sender_id(label), want, "{label:?}");
    }
}

#[test]
fn a_header_label_two_agents_share_names_no_one() {
    let mut first = agent("a1", "RUS1");
    first.name = "Worker".to_string();
    let mut second = agent("b2", "RUS1");
    second.name = "Worker".to_string();
    let codes = AgentCodes::of(&[first, second]);
    assert_eq!(codes.sender_id("RUS1"), None);
    assert_eq!(codes.sender_id("Worker"), None);
}

#[test]
fn a_sender_name_changes_the_fingerprint() {
    let mut renamed = agent("a1", "RUS207");
    renamed.name = "Lead".to_string();
    assert_ne!(
        AgentCodes::of(&[agent("a1", "RUS207")]).fingerprint(),
        AgentCodes::of(&[renamed]).fingerprint()
    );
}

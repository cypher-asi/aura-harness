//! The mention grammar against the shared fixtures in
//! `tests/fixtures/mentions/`, table-driven: each case gives a text and
//! every mention and directive it must yield. textcat keeps fixtures of
//! the same shape for its Rust and Lezer copies of the grammar; theirs
//! can be added here as more files.

use aura_core_notes::mentions::{directives, mentions};
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
struct Case {
    name: String,
    text: String,
    mentions: Vec<WantMention>,
    directives: Vec<WantDirective>,
}

#[derive(Deserialize, Debug, PartialEq)]
struct WantMention {
    sigil: String,
    label: String,
    canonical: String,
    raw: String,
    line: u32,
}

#[derive(Deserialize, Debug, PartialEq)]
struct WantDirective {
    target: String,
    canonical: String,
    text: String,
    line: u32,
}

fn cases() -> Vec<Case> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mentions");
    let mut cases = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "json") {
            let text = std::fs::read_to_string(&path).unwrap();
            cases.extend(serde_json::from_str::<Vec<Case>>(&text).unwrap());
        }
    }
    assert!(!cases.is_empty());
    cases
}

#[test]
fn every_fixture_yields_its_mentions_and_directives() {
    for case in cases() {
        let got: Vec<WantMention> = mentions(&case.text)
            .into_iter()
            .map(|m| WantMention {
                sigil: m.sigil.as_str().to_owned(),
                raw: case.text[m.range].to_owned(),
                label: m.label,
                canonical: m.canonical,
                line: m.line,
            })
            .collect();
        assert_eq!(got, case.mentions, "{}", case.name);
        let got: Vec<WantDirective> = directives(&case.text)
            .into_iter()
            .map(|d| WantDirective {
                target: d.target,
                canonical: d.canonical,
                text: d.text,
                line: d.line,
            })
            .collect();
        assert_eq!(got, case.directives, "{}", case.name);
    }
}

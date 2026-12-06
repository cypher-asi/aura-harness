use super::owner_code;

/// The roster's abbreviations: `rust-engineer` is `RUS`, `engineer`
/// `ENG`; any other definition has none.
fn roster(definition: &str) -> Option<String> {
    match definition {
        "rust-engineer" => Some("RUS".to_string()),
        "engineer" => Some("ENG".to_string()),
        _ => None,
    }
}

#[test]
fn an_owner_reads_as_its_agents_code() {
    let cases = [
        // label, branch, shown
        ("RUS515", "aura/fix-eng4", Some("RUS515")),
        (" COO2 ", "", Some("COO2")),
        ("rust-engineer #515", "aura/x", Some("RUS515")),
        ("engineer #30", "aura/x", Some("ENG30")),
        ("rust-engineer #515", "aura/x-eng30", Some("RUS515")),
        ("designer #8", "aura/hero-des8", Some("DES8")),
        ("designer #8", "aura/hero-des9", Some("designer #8")),
        ("someone", "aura/fix-scroll-rus12", Some("RUS12")),
        ("", "aura/fix-scroll-rus12", Some("RUS12")),
        ("", "feature/fix-rus12", None),
        ("designer #8", "main", Some("designer #8")),
        ("rust-engineer #007", "main", Some("rust-engineer #007")),
        ("", "", None),
    ];
    for (label, branch, shown) in cases {
        assert_eq!(
            owner_code(label, branch, &roster).as_deref(),
            shown,
            "{label:?} on {branch:?}"
        );
    }
}

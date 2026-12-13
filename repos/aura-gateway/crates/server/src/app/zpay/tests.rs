//! The zpay settings: complete, absent, partial and malformed sign-ins,
//! and the machine key never repeated.

use super::*;

const SEED: &str = "0707070707070707070707070707070707070707070707070707070707070707";
const ZAUTH: &str = "https://zauth.example";

fn complete() -> Vec<(&'static str, &'static str)> {
    vec![
        (IDENTITY_ENV, "c6f4fde9-84f5-43c0-8080-d3ea50806d9c"),
        (MACHINE_ENV, "0b6c2a7e-3f4d-4b8a-9c1e-2d3f4a5b6c7d"),
        (KEY_ENV, SEED),
    ]
}

fn zpay(pairs: Vec<(&str, &str)>) -> Result<Zpay, String> {
    zpay_from(&Settings::from_pairs(pairs), reqwest::Client::new(), ZAUTH)
}

#[test]
fn a_complete_sign_in_bills_with_zauth_and_never_shows_the_key() {
    let zpay = zpay(complete()).expect("complete settings");
    assert_eq!(zpay.url(), ZPAY_DEFAULT_URL);
    let shown = format!("{zpay:?}");
    assert!(shown.contains(ZAUTH), "{shown}");
    assert!(
        shown.contains("0b6c2a7e-3f4d-4b8a-9c1e-2d3f4a5b6c7d"),
        "{shown}"
    );
    assert!(shown.contains("zpay"), "{shown}");
    assert!(!shown.contains(SEED), "{shown}");
}

#[test]
fn zpay_url_names_another_deployment() {
    let mut pairs = complete();
    pairs.push(("ZPAY_URL", "https://zpay.example/"));
    assert_eq!(zpay(pairs).unwrap().url(), "https://zpay.example");
}

#[test]
fn no_sign_in_settings_start_unconfigured() {
    let zpay = zpay(Vec::new()).expect("no setting is required");
    assert!(format!("{zpay:?}").contains("unconfigured"));
}

#[test]
fn a_partial_sign_in_names_what_is_missing() {
    for missing in [IDENTITY_ENV, MACHINE_ENV, KEY_ENV] {
        let pairs = complete()
            .into_iter()
            .filter(|(name, _)| *name != missing)
            .collect();
        let error = zpay(pairs).unwrap_err();
        assert!(error.contains(missing), "{missing}: {error}");
        assert!(!error.contains(SEED), "{error}");
    }
}

#[test]
fn malformed_values_are_named_and_the_key_is_never_echoed() {
    let cases = [
        (IDENTITY_ENV, "not-a-uuid"),
        (MACHINE_ENV, "not-a-uuid"),
        (KEY_ENV, "not-hex-secret-value"),
        (EPOCH_ENV, "soon"),
    ];
    for (name, value) in cases {
        let mut pairs = complete();
        pairs.retain(|(n, _)| *n != name);
        pairs.push((name, value));
        let error = zpay(pairs).unwrap_err();
        assert!(error.contains(name), "{name}: {error}");
        if name == KEY_ENV {
            assert!(!error.contains(value), "{error}");
        }
    }
}

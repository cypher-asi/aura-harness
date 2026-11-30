use super::*;

const SECRET: &str = "ghp_unit-test-credential-0123456789";

fn cipher() -> SealCipher {
    SealCipher::new(&[7; 32])
}

/// A data dir with `config` as `config.json` and `secrets` as
/// `secrets.sealed`, as given, either left out when `None`.
fn data_dir(config: Option<&str>, secrets: Option<&[u8]>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join(DIR);
    std::fs::create_dir_all(&folder).unwrap();
    if let Some(config) = config {
        std::fs::write(folder.join(SETTINGS_FILE), config).unwrap();
    }
    if let Some(secrets) = secrets {
        std::fs::write(folder.join(SECRETS_FILE), secrets).unwrap();
    }
    dir
}

fn sealed_map() -> Vec<u8> {
    cipher()
        .seal(format!(r#"{{"github":"{SECRET}"}}"#).as_bytes())
        .unwrap()
}

fn rows(dir: &Path) -> Result<Vec<LocalRow>, String> {
    Integrations::in_data_dir(dir).rows()
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

#[test]
fn each_integration_has_a_settings_row_and_the_file_one_row_as_stored() {
    let config = r#"{"integrations":{"github":{"config":{"org":"acme"},"access":{"kind":"all_agents"}},"boxd":{"config":{},"access":{"kind":"only","agents":["a1"],"channels":[]}}}}"#;
    let sealed = sealed_map();
    let dir = data_dir(Some(config), Some(&sealed));
    let rows = rows(dir.path()).unwrap();

    let settings: Vec<&LocalRow> = rows
        .iter()
        .filter(|row| row.table == Table::Integrations)
        .collect();
    let keys: Vec<&[u8]> = settings.iter().map(|row| row.key.as_slice()).collect();
    assert_eq!(keys.len(), 2);
    assert!(keys.contains(&&b"github"[..]) && keys.contains(&&b"boxd"[..]));
    let github = settings.iter().find(|row| row.key == b"github").unwrap();
    let entry: serde_json::Value = serde_json::from_slice(&github.plain).unwrap();
    assert_eq!(entry["config"]["org"], "acme");

    let secrets: Vec<&LocalRow> = rows
        .iter()
        .filter(|row| row.table == Table::IntegrationSecrets)
        .collect();
    assert_eq!(secrets.len(), 1, "the file is one row");
    assert_eq!(secrets[0].key, SECRETS_KEY);
    assert_eq!(secrets[0].plain, sealed, "the file's bytes as stored");
}

#[test]
fn no_row_holds_a_plaintext_credential() {
    let config = r#"{"integrations":{"github":{"config":{},"access":{"kind":"all_agents"}}}}"#;
    let dir = data_dir(Some(config), Some(&sealed_map()));
    for row in rows(dir.path()).unwrap() {
        for bytes in [&row.key, &row.plain] {
            assert!(
                !contains(bytes, SECRET),
                "{:?} shows the credential",
                row.table
            );
            assert!(!contains(bytes, "ghp_"), "{:?} shows part of it", row.table);
        }
    }
}

#[test]
fn listing_needs_no_key_and_never_opens_the_file() {
    // Sealed under another key: it would not open here, and needn't.
    let foreign = SealCipher::new(&[9; 32]).seal(b"{}").unwrap();
    let dir = data_dir(None, Some(&foreign));
    let rows = rows(dir.path()).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].plain, foreign);
}

#[test]
fn no_folder_no_rows_and_still_no_folder() {
    let dir = tempfile::tempdir().unwrap();
    assert!(rows(dir.path()).unwrap().is_empty());
    assert!(!dir.path().join(DIR).exists(), "reading created nothing");
}

#[test]
fn settings_without_integrations_have_no_rows() {
    let dir = data_dir(Some("{}"), None);
    assert!(rows(dir.path()).unwrap().is_empty());
}

#[test]
fn a_credentials_file_that_isnt_sealed_is_refused_and_not_shown() {
    let plain = format!(r#"{{"github":"{SECRET}"}}"#);
    let dir = data_dir(Some("{}"), Some(plain.as_bytes()));
    let err = rows(dir.path()).expect_err("an unsealed file is never copied");
    assert!(err.contains(SECRETS_FILE), "{err}");
    assert!(err.contains("is not sealed"), "{err}");
    assert!(!err.contains(SECRET) && !err.contains("ghp_"), "{err}");
}

#[test]
fn settings_that_dont_parse_are_errors_that_dont_quote_them() {
    let cases = [
        ("not JSON", r#"{"integrations": {"github": tok_value}}"#),
        ("wrong shape", r#"{"integrations": "tok_value"}"#),
        ("not an object", r#"["tok_value"]"#),
    ];
    for (case, config) in cases {
        let dir = data_dir(Some(config), None);
        let err = rows(dir.path()).expect_err(case);
        assert!(err.contains(SETTINGS_FILE), "{case}: {err}");
        assert!(!err.contains("tok_value"), "{case} quoted the file: {err}");
    }
}

#[test]
fn a_bad_credentials_file_fails_the_whole_listing() {
    let dir = data_dir(Some(r#"{"integrations":{"github":{}}}"#), Some(b"{"));
    assert!(
        rows(dir.path()).is_err(),
        "settings alone would read as the credentials deleted"
    );
}

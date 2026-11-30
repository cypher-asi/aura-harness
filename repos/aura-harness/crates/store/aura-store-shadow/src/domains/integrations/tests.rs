use super::*;

const SECRET: &str = "ghp_unit-test-credential-0123456789";

fn cipher(byte: u8) -> Arc<SealCipher> {
    Arc::new(SealCipher::new(&[byte; 32]))
}

/// A data dir with `config` as `config.json` and `secrets` sealed with
/// `cipher(7)` as `secrets.sealed`, either left out when `None`.
fn data_dir(config: Option<&str>, secrets: Option<&[u8]>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join(DIR);
    std::fs::create_dir_all(&folder).unwrap();
    if let Some(config) = config {
        std::fs::write(folder.join(SETTINGS_FILE), config).unwrap();
    }
    if let Some(secrets) = secrets {
        let sealed = cipher(7).seal(secrets).unwrap();
        std::fs::write(folder.join(SECRETS_FILE), sealed).unwrap();
    }
    dir
}

fn rows_with(dir: &Path, key: Option<u8>) -> Result<Vec<LocalRow>, String> {
    Integrations::with_cipher(dir, key.map(cipher)).rows()
}

#[test]
fn each_integration_has_a_settings_row_and_a_secret_row() {
    let config = r#"{"integrations":{"github":{"config":{"org":"acme"},"access":{"kind":"all_agents"}},"boxd":{"config":{},"access":{"kind":"only","agents":["a1"],"channels":[]}}}}"#;
    let secrets = format!(r#"{{"github":"{SECRET}"}}"#);
    let dir = data_dir(Some(config), Some(secrets.as_bytes()));
    let rows = rows_with(dir.path(), Some(7)).unwrap();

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

    let secret_rows: Vec<&LocalRow> = rows
        .iter()
        .filter(|row| row.table == Table::IntegrationSecrets)
        .collect();
    assert_eq!(secret_rows.len(), 1);
    assert_eq!(secret_rows[0].key, b"github");
    assert_eq!(secret_rows[0].plain, SECRET.as_bytes());
}

#[test]
fn no_folder_no_rows_and_still_no_folder() {
    let dir = tempfile::tempdir().unwrap();
    assert!(rows_with(dir.path(), Some(7)).unwrap().is_empty());
    assert!(rows_with(dir.path(), None).unwrap().is_empty());
    assert!(!dir.path().join(DIR).exists(), "reading created nothing");
}

#[test]
fn settings_without_integrations_have_no_rows() {
    let dir = data_dir(Some("{}"), None);
    assert!(rows_with(dir.path(), Some(7)).unwrap().is_empty());
}

#[test]
fn credentials_that_dont_open_are_errors_that_dont_show_them() {
    let plain_json = format!(r#"{{"github":"{SECRET}"}}"#);
    let unsealed = data_dir(None, None);
    std::fs::write(
        unsealed.path().join(DIR).join(SECRETS_FILE),
        plain_json.as_bytes(),
    )
    .unwrap();
    let sealed = data_dir(None, Some(plain_json.as_bytes()));
    let not_json = format!("github = {SECRET}");
    let sealed_not_json = data_dir(None, Some(not_json.as_bytes()));
    let not_a_map = format!(r#"["{SECRET}"]"#);
    let sealed_not_a_map = data_dir(None, Some(not_a_map.as_bytes()));

    let cases = [
        ("not sealed", unsealed.path(), Some(7), "is not sealed"),
        ("wrong key", sealed.path(), Some(8), "does not open"),
        ("no key", sealed.path(), None, "no key"),
        ("not JSON", sealed_not_json.path(), Some(7), "not the JSON"),
        (
            "not a map",
            sealed_not_a_map.path(),
            Some(7),
            "not the JSON",
        ),
    ];
    for (case, dir, key, says) in cases {
        let err = rows_with(dir, key).expect_err(case);
        assert!(err.contains(SECRETS_FILE), "{case}: {err}");
        assert!(err.contains(says), "{case}: {err}");
        assert!(!err.contains(SECRET), "{case} showed the credential: {err}");
        assert!(!err.contains("ghp_"), "{case} showed part of it: {err}");
    }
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
        let err = rows_with(dir.path(), Some(7)).expect_err(case);
        assert!(err.contains(SETTINGS_FILE), "{case}: {err}");
        assert!(!err.contains("tok_value"), "{case} quoted the file: {err}");
    }
}

#[test]
fn a_bad_credentials_file_fails_the_whole_listing() {
    let dir = data_dir(Some(r#"{"integrations":{"github":{}}}"#), Some(b"{"));
    assert!(
        rows_with(dir.path(), Some(7)).is_err(),
        "settings alone would read as every credential deleted"
    );
}

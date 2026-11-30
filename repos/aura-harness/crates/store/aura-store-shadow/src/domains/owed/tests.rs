use super::*;

const AGENT: &str = "a1b2";
const OTHER: &str = "c3d4";

fn write(dir: &Path, bytes: &[u8]) {
    std::fs::write(dir.join(OWED_FILE), bytes).unwrap();
}

fn rows_of(file: &str) -> Result<Vec<LocalRow>, String> {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), file.as_bytes());
    OwedReports::in_data_dir(dir.path()).rows()
}

#[test]
fn each_owed_report_is_a_row_keyed_by_agent_and_id_as_compact_json() {
    let file = format!(
        r#"{{
  "version": 2,
  "owed": [
    {{ "agent": "{AGENT}", "id": "m1", "kind": "request", "from": "{OTHER}" }},
    {{ "agent": "{OTHER}", "id": "m2", "kind": "assignment", "from": "{AGENT}" }}
  ],
  "queued": [{{ "agent": "{AGENT}", "text": "queued work" }}],
  "outbox": [{{ "to": "{AGENT}", "shown": "s", "prompt": "p", "kind": "reply" }}],
  "running": [{{ "agent": "{AGENT}" }}],
  "parked": ["{AGENT}"]
}}"#
    );
    let rows = rows_of(&file).unwrap();
    let got: Vec<(String, String)> = rows
        .iter()
        .map(|row| {
            (
                String::from_utf8(row.key.clone()).unwrap(),
                String::from_utf8(row.plain.clone()).unwrap(),
            )
        })
        .collect();
    assert_eq!(got.len(), 2, "only the owed list gives rows: {got:?}");
    assert_eq!(got[0].0, format!("{AGENT}/m1"));
    assert_eq!(got[1].0, format!("{OTHER}/m2"));
    let first: Value = serde_json::from_str(&got[0].1).unwrap();
    assert_eq!(first["kind"], "request");
    assert!(!got[0].1.contains(' '), "compact: {}", got[0].1);
    assert!(rows.iter().all(|row| row.table == Table::OwedReports));
}

#[test]
fn a_version_1_file_reads() {
    let file = format!(
        r#"{{"version":1,"owed":[{{"agent":"{AGENT}","id":"m1","kind":"reply","from":"{OTHER}","thread":"t","subject":"s","todo":null,"withdrawn":false}}],"queued":[],"notices":[]}}"#
    );
    assert_eq!(rows_of(&file).unwrap().len(), 1);
}

#[test]
fn nothing_owed_and_no_file_have_no_rows() {
    assert!(
        rows_of(r#"{"version":2,"owed":[],"queued":[{"agent":"x"}]}"#)
            .unwrap()
            .is_empty()
    );
    let dir = tempfile::tempdir().unwrap();
    assert!(OwedReports::in_data_dir(dir.path())
        .rows()
        .unwrap()
        .is_empty());
}

#[test]
fn a_damaged_file_fails_the_listing() {
    for (file, why) in [
        (r#"{"version":2,"owed":[{"agent":"#, "half written"),
        ("[]", "not an object"),
        (r#"{"version":2,"queued":[]}"#, "no owed list"),
        (r#"{"owed":{"agent":"x"}}"#, "owed not a list"),
        (r#"{"owed":[{"agent":"x"}]}"#, "an entry without its id"),
        (r#"{"owed":[{"id":"m1"}]}"#, "an entry without its agent"),
        (
            r#"{"owed":[{"agent":7,"id":"m1"}]}"#,
            "an agent not a string",
        ),
    ] {
        assert!(rows_of(file).is_err(), "{why}");
    }
}

#[test]
fn a_file_over_the_cap_fails_the_listing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(OWED_FILE);
    write(dir.path(), br#"{"owed":[]}"#);
    assert!(read_capped(&path, 11).unwrap().is_some());
    let why = read_capped(&path, 10).unwrap_err();
    assert!(why.contains("over 10 bytes"), "{why}");
}

#[test]
fn the_name_and_tables_are_the_owed_reports() {
    let owed = OwedReports::in_data_dir("/data");
    assert_eq!(owed.name(), "owed reports");
    assert_eq!(owed.tables(), [Table::OwedReports]);
    assert_eq!(owed.data_dir(), Path::new("/data"));
}

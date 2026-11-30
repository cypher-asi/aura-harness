use super::*;

const PLACEMENTS: &str = r#"{
  "agents": {
    "aa": { "zns": "0://a", "name": "RUS1", "machine": "m-1" },
    "bb": { "zns": "0://b", "name": "RUS2", "machine": "m-2" }
  },
  "projects": { "p1": "Cloud" },
  "install": "0123456789ab"
}"#;

const SNAPSHOTS: &str = r#"{"records": {"base": {"name": "s-base", "version": 3}}}"#;

fn write(dir: &Path, file: &str, bytes: &[u8]) {
    let path = dir.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn keyed(rows: &[LocalRow]) -> Vec<(Table, String, String)> {
    rows.iter()
        .map(|row| {
            (
                row.table,
                String::from_utf8(row.key.clone()).unwrap(),
                String::from_utf8(row.plain.clone()).unwrap(),
            )
        })
        .collect()
}

#[test]
fn index_files_flatten_to_a_row_per_entry_of_compact_json() {
    let home = tempfile::tempdir().unwrap();
    write(home.path(), PLACEMENTS_FILE, PLACEMENTS.as_bytes());
    write(home.path(), SNAPSHOTS_FILE, SNAPSHOTS.as_bytes());
    let state = CloudState::in_dir(home.path());
    let rows = state.rows().unwrap();
    let placements = Table::CloudPlacements;
    assert_eq!(
        keyed(&rows),
        [
            (
                placements,
                "agents/aa".to_string(),
                r#"{"machine":"m-1","name":"RUS1","zns":"0://a"}"#.to_string()
            ),
            (
                placements,
                "agents/bb".to_string(),
                r#"{"machine":"m-2","name":"RUS2","zns":"0://b"}"#.to_string()
            ),
            (
                placements,
                "install".to_string(),
                r#""0123456789ab""#.to_string()
            ),
            (
                placements,
                "projects/p1".to_string(),
                r#""Cloud""#.to_string()
            ),
            (
                Table::CloudSnapshots,
                "records/base".to_string(),
                r#"{"name":"s-base","version":3}"#.to_string()
            ),
        ]
    );
    assert_eq!(rows, state.rows().unwrap(), "a listing is deterministic");
}

#[test]
fn a_missing_home_lists_nothing() {
    let home = tempfile::tempdir().unwrap();
    let state = CloudState::in_dir(home.path().join("cloud"));
    assert_eq!(state.rows().unwrap(), []);
    assert_eq!(state.name(), "cloud");
    assert_eq!(state.tables(), TABLES);
}

#[test]
fn a_damaged_index_file_fails_the_listing() {
    for damaged in [&b"{\"agents\": {"[..], b"[1, 2]", b""] {
        let home = tempfile::tempdir().unwrap();
        write(home.path(), PLACEMENTS_FILE, damaged);
        let why = CloudState::in_dir(home.path()).rows().unwrap_err();
        assert!(why.contains(PLACEMENTS_FILE), "{why}");
    }
}

#[test]
fn two_values_under_one_key_fail_the_listing() {
    let why = index_rows(
        Table::CloudSnapshots,
        SNAPSHOTS_FILE,
        br#"{"a": {"b": 1}, "a/b": 2}"#,
    )
    .unwrap_err();
    assert!(why.contains("two values for a/b"), "{why}");
}

#[test]
fn saved_patches_are_keyed_by_agent_and_nothing_else_is_read() {
    let home = tempfile::tempdir().unwrap();
    let (one, two) = (AgentId::generate(), AgentId::generate());
    write(
        home.path(),
        &format!("{}/{SAVED_PATCH_FILE}", one.to_hex()),
        b"{\"p\":1}",
    );
    write(
        home.path(),
        &format!("{}/{SAVED_PATCH_FILE}", two.to_hex()),
        b"{\"p\":2}",
    );
    write(
        home.path(),
        &format!("{}/branch-1.bundle", one.to_hex()),
        b"bundle",
    );
    write(
        home.path(),
        &format!("{}/changes-1.patch", two.to_hex()),
        b"diff",
    );
    write(
        home.path(),
        &format!("not-an-agent/{SAVED_PATCH_FILE}"),
        b"{}",
    );
    write(
        home.path(),
        &AgentId::generate().to_hex(),
        b"a file, not a directory",
    );
    std::fs::create_dir_all(home.path().join(AgentId::generate().to_hex())).unwrap();
    write(home.path(), "bin/aura", b"binary");

    let rows = CloudState::in_dir(home.path()).rows().unwrap();
    let mut want = vec![
        (one.as_bytes().to_vec(), b"{\"p\":1}".to_vec()),
        (two.as_bytes().to_vec(), b"{\"p\":2}".to_vec()),
    ];
    want.sort();
    let got: Vec<(Vec<u8>, Vec<u8>)> = rows
        .iter()
        .map(|row| (row.key.clone(), row.plain.clone()))
        .collect();
    assert_eq!(got, want);
    assert!(rows.iter().all(|row| row.table == Table::CloudSavedPatches));
}

#[test]
fn a_saved_patch_over_the_limit_stays_a_file_only() {
    let home = tempfile::tempdir().unwrap();
    let (small, big) = (AgentId::generate(), AgentId::generate());
    write(
        home.path(),
        &format!("{}/{SAVED_PATCH_FILE}", small.to_hex()),
        b"0123",
    );
    write(
        home.path(),
        &format!("{}/{SAVED_PATCH_FILE}", big.to_hex()),
        b"01234",
    );
    let rows = saved_patch_rows(home.path(), 4).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].key, small.as_bytes().to_vec());
}

#[test]
fn an_index_file_over_the_limit_fails_the_listing() {
    let home = tempfile::tempdir().unwrap();
    write(home.path(), SNAPSHOTS_FILE, b"{}");
    assert!(read_index(home.path(), SNAPSHOTS_FILE).unwrap().is_some());
    assert!(matches!(
        read_capped(&home.path().join(SNAPSHOTS_FILE), 1).unwrap(),
        Read::TooBig
    ));
}

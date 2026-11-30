use super::*;

fn key(number: u64) -> Vec<u8> {
    number.to_be_bytes().to_vec()
}

fn write(dir: &Path, file: &str, bytes: &[u8]) {
    let path = dir.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn each_complete_line_is_a_row_keyed_by_its_number() {
    let rows = attempt_rows(b"{\"a\":1}\n\n  \nnot json\n{\"b\":2}\n{\"partial\"");
    let got: Vec<(Vec<u8>, &[u8])> = rows
        .iter()
        .map(|row| (row.key.clone(), row.plain.as_slice()))
        .collect();
    assert_eq!(
        got,
        [
            (key(0), &b"{\"a\":1}"[..]),
            (key(3), b"not json"),
            (key(4), b"{\"b\":2}"),
        ],
        "blank lines keep their number, a partial last line waits"
    );
    assert!(rows.iter().all(|row| row.table == Table::GateAttempts));
}

#[test]
fn line_keys_sort_in_file_order() {
    let log: String = (0..300).map(|n| format!("{n}\n")).collect();
    let keys: Vec<Vec<u8>> = attempt_rows(log.as_bytes())
        .into_iter()
        .map(|row| row.key)
        .collect();
    assert_eq!(keys.len(), 300);
    assert!(keys.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn an_empty_log_has_no_rows() {
    assert!(attempt_rows(b"").is_empty());
}

#[test]
fn each_criteria_entry_is_a_row_of_compact_json() {
    let file = b"{\n  \"w task-b\": { \"items\": [ 1, 2 ] },\n  \"w task-a\": \"x\"\n}";
    let rows = criteria_rows(file).unwrap();
    let got: Vec<(&[u8], &[u8])> = rows
        .iter()
        .map(|row| (row.key.as_slice(), row.plain.as_slice()))
        .collect();
    assert_eq!(
        got,
        [
            (&b"w task-a"[..], &b"\"x\""[..]),
            (b"w task-b", b"{\"items\":[1,2]}"),
        ]
    );
    assert!(rows
        .iter()
        .all(|row| row.table == Table::GateReplayCriteria));
    assert_eq!(criteria_rows(file).unwrap(), rows, "the same every pass");
}

#[test]
fn a_criteria_file_that_is_not_an_object_fails() {
    for bad in [&b""[..], b"{\"w t\": ", b"[1, 2]", b"null"] {
        let why = criteria_rows(bad).unwrap_err();
        assert!(why.contains(CRITERIA_FILE), "{why}");
    }
}

#[test]
fn missing_files_have_no_rows() {
    let dir = tempfile::tempdir().unwrap();
    assert!(GateLearning::in_data_dir(dir.path())
        .rows()
        .unwrap()
        .is_empty());
}

#[test]
fn both_files_are_listed() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), ATTEMPTS_FILE, b"one\ntwo\n");
    write(dir.path(), CRITERIA_FILE, b"{\"w t\": 1}");
    let rows = GateLearning::in_data_dir(dir.path()).rows().unwrap();
    let tables: Vec<Table> = rows.iter().map(|row| row.table).collect();
    assert_eq!(
        tables,
        [
            Table::GateAttempts,
            Table::GateAttempts,
            Table::GateReplayCriteria
        ]
    );
}

#[test]
fn a_damaged_criteria_file_fails_the_whole_listing() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), ATTEMPTS_FILE, b"one\n");
    write(dir.path(), CRITERIA_FILE, b"{\"w t\": ");
    assert!(GateLearning::in_data_dir(dir.path()).rows().is_err());
}

#[test]
fn a_file_over_the_cap_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("log");
    std::fs::write(&path, b"12345").unwrap();
    assert_eq!(read_capped(&path, 5).unwrap().unwrap(), b"12345");
    let why = read_capped(&path, 4).unwrap_err();
    assert!(why.contains("over 4 bytes"), "{why}");
    assert_eq!(read_capped(&dir.path().join("none"), 4).unwrap(), None);
}

#[test]
fn the_data_dir_is_the_one_holding_the_store() {
    let dir = tempfile::tempdir().unwrap();
    let store = RocksStore::open(dir.path().join("db"), false).unwrap();
    assert_eq!(GateLearning::of_store(&store).data_dir(), dir.path());
}

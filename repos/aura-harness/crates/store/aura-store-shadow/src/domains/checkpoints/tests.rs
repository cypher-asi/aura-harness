use super::*;

const AGENT_A: AgentId = AgentId::new([0xa1; 32]);
const AGENT_B: AgentId = AgentId::new([0x0b; 32]);

fn write(root: &Path, rel: &str, bytes: &[u8]) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn turn(agent: AgentId, ms: u64) -> String {
    format!("{}/turns/{ms}.json", agent.to_hex())
}

fn keys(rows: &[LocalRow]) -> Vec<Vec<u8>> {
    rows.iter().map(|row| row.key.clone()).collect()
}

#[test]
fn each_manifest_is_a_row_keyed_by_agent_then_start_in_key_order() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, &turn(AGENT_A, 300), b"{\"a\":300}");
    write(root, &turn(AGENT_A, 20), b"{\"a\":20}");
    write(root, &turn(AGENT_B, 1_000), b"{\"b\":1000}");

    let rows = checkpoint_rows(root, MAX_MANIFEST_BYTES).unwrap();
    assert_eq!(
        keys(&rows),
        [
            row_key(AGENT_B, 1_000),
            row_key(AGENT_A, 20),
            row_key(AGENT_A, 300),
        ]
    );
    let bodies: Vec<&[u8]> = rows.iter().map(|row| row.plain.as_slice()).collect();
    assert_eq!(
        bodies,
        [&b"{\"b\":1000}"[..], b"{\"a\":20}", b"{\"a\":300}"],
        "bodies are the files as stored"
    );
    assert!(rows.iter().all(|row| row.table == Table::FileCheckpoints));
}

#[test]
fn a_key_is_the_agent_id_then_the_start_big_endian() {
    let key = row_key(AGENT_A, 0x0102);
    assert_eq!(key.len(), 40);
    assert_eq!(&key[..32], AGENT_A.as_bytes());
    assert_eq!(&key[32..], 0x0102_u64.to_be_bytes());
    assert!(row_key(AGENT_A, 9) < row_key(AGENT_A, 10));
}

#[test]
fn blobs_temporary_files_odd_names_and_other_folders_are_not_rows() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let a = AGENT_A.to_hex();
    write(root, &turn(AGENT_A, 7), b"kept");
    write(root, &format!("{a}/blobs/abc123"), b"file copy");
    write(root, &format!("{a}/turns/8.json.tmp"), b"mid-write");
    write(root, &format!("{a}/turns/007.json"), b"not canonical");
    write(root, &format!("{a}/turns/+9.json"), b"not canonical");
    write(root, &format!("{a}/turns/notes.json"), b"not a turn");
    write(root, &format!("{a}/turns/10.txt"), b"not a manifest");
    write(root, &format!("{a}/other/11.json"), b"not turns");
    write(
        root,
        &format!("{}/turns/12.json", a.to_uppercase()),
        b"upper",
    );
    write(root, "not-an-agent/turns/13.json", b"no agent");
    write(root, &AGENT_B.to_hex(), b"a file, not a folder");

    let rows = checkpoint_rows(root, MAX_MANIFEST_BYTES).unwrap();
    assert_eq!(keys(&rows), [row_key(AGENT_A, 7)]);
    assert_eq!(rows[0].plain, b"kept");
}

#[test]
fn no_checkpoints_folder_or_no_turns_has_no_rows() {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        checkpoint_rows(&dir.path().join("missing"), MAX_MANIFEST_BYTES)
            .unwrap()
            .is_empty()
    );
    std::fs::create_dir_all(dir.path().join(AGENT_A.to_hex()).join("blobs")).unwrap();
    assert!(checkpoint_rows(dir.path(), MAX_MANIFEST_BYTES)
        .unwrap()
        .is_empty());
    let domain = FileCheckpointMeta::in_data_dir(dir.path().join("empty"));
    assert!(domain.rows().unwrap().is_empty());
}

#[test]
fn an_unreadable_manifest_fails_the_listing() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), &turn(AGENT_A, 1), b"fine");
    std::fs::create_dir_all(dir.path().join(turn(AGENT_A, 2))).unwrap();
    let why = checkpoint_rows(dir.path(), MAX_MANIFEST_BYTES).unwrap_err();
    assert!(why.contains("2.json"), "{why}");
}

#[test]
fn a_manifest_over_the_limit_fails_the_listing() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), &turn(AGENT_A, 1), b"12345");
    assert_eq!(checkpoint_rows(dir.path(), 5).unwrap().len(), 1);
    let why = checkpoint_rows(dir.path(), 4).unwrap_err();
    assert!(why.contains("over 4 bytes"), "{why}");
}

#[test]
fn the_domain_reads_the_checkpoints_folder_of_its_data_dir() {
    let dir = tempfile::tempdir().unwrap();
    write(
        &dir.path().join(CHECKPOINTS_DIR),
        &turn(AGENT_B, 5),
        b"{\"version\":1}",
    );
    let domain = FileCheckpointMeta::in_data_dir(dir.path());
    assert_eq!(domain.name(), "file checkpoints");
    assert_eq!(domain.tables(), [Table::FileCheckpoints]);
    assert_eq!(domain.data_dir(), dir.path());
    assert_eq!(keys(&domain.rows().unwrap()), [row_key(AGENT_B, 5)]);
}

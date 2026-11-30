use super::files::{committed_bytes, whole_lines, HISTORY_FILE, QUEUE_FILE};
use super::*;
use std::fs;
use std::path::PathBuf;

fn cipher() -> SealCipher {
    SealCipher::new(&[7; 32])
}

/// A repo at `top` with its own `.git` directory.
fn repo(top: &Path) -> PathBuf {
    let git = top.join(".git");
    fs::create_dir_all(&git).unwrap();
    git.canonicalize().unwrap()
}

/// A worktree of the repo whose common dir is `common`, at `top`.
fn worktree(common: &Path, top: &Path, name: &str) {
    let git_dir = common.join("worktrees").join(name);
    fs::create_dir_all(&git_dir).unwrap();
    fs::write(git_dir.join("commondir"), "../..\n").unwrap();
    fs::create_dir_all(top).unwrap();
    fs::write(top.join(".git"), format!("gitdir: {}\n", git_dir.display())).unwrap();
}

#[test]
fn a_repo_is_found_from_its_top_a_subfolder_and_a_worktree() {
    let dir = tempfile::tempdir().unwrap();
    let common = repo(&dir.path().join("r"));
    let sub = dir.path().join("r/crates/a");
    fs::create_dir_all(&sub).unwrap();
    worktree(&common, &dir.path().join("wt"), "wt");

    assert_eq!(
        repos::common_dir(&dir.path().join("r")),
        Some(common.clone())
    );
    assert_eq!(repos::common_dir(&sub), Some(common.clone()));
    assert_eq!(repos::common_dir(&dir.path().join("wt")), Some(common));
}

#[test]
fn a_relative_gitdir_is_read_from_the_worktree() {
    let dir = tempfile::tempdir().unwrap();
    let common = repo(&dir.path().join("r"));
    let git_dir = common.join("worktrees/rel");
    fs::create_dir_all(&git_dir).unwrap();
    fs::write(git_dir.join("commondir"), "../..").unwrap();
    let top = dir.path().join("rel");
    fs::create_dir_all(&top).unwrap();
    fs::write(top.join(".git"), "gitdir: ../r/.git/worktrees/rel").unwrap();
    assert_eq!(repos::common_dir(&top), Some(common));
}

#[test]
fn folders_outside_a_repo_are_passed_over_and_a_shared_repo_counts_once() {
    let dir = tempfile::tempdir().unwrap();
    let common = repo(&dir.path().join("r"));
    worktree(&common, &dir.path().join("wt"), "wt");
    let plain = dir.path().join("plain");
    fs::create_dir_all(&plain).unwrap();
    let broken = dir.path().join("broken");
    fs::create_dir_all(&broken).unwrap();
    fs::write(broken.join(".git"), "not a gitdir line").unwrap();

    let folders = [
        dir.path().join("r"),
        dir.path().join("wt"),
        dir.path().join("gone"),
        broken,
    ];
    let found = repos::common_dirs(folders.iter().map(PathBuf::as_path));
    assert_eq!(found, [common]);
    // A temp dir may itself sit in a repo; only one outside any is None.
    if repos::common_dir(dir.path()).is_none() {
        assert_eq!(repos::common_dir(&plain), None);
    }
}

#[test]
fn the_mark_is_the_queue_files_history_bytes() {
    let queue = br#"{"version":1,"next_seq":3,"entries":[],"history":{"count":2,"bytes":40}}"#;
    assert_eq!(committed_bytes(queue), Some(40));
    assert_eq!(
        committed_bytes(br#"{"version":1,"next_seq":1,"entries":[]}"#),
        Some(0)
    );
    assert_eq!(committed_bytes(b"{ half a"), None);
    assert_eq!(committed_bytes(b"[]"), None);
}

#[test]
fn only_whole_non_empty_lines_are_history() {
    assert_eq!(
        whole_lines(b"a\nb\n\nc\ntorn"),
        [b"a".to_vec(), b"b".to_vec(), b"c".to_vec()]
    );
    assert!(whole_lines(b"torn").is_empty());
    assert!(whole_lines(b"").is_empty());
}

fn queue_json(bytes: u64) -> String {
    format!(r#"{{"version":1,"next_seq":9,"entries":[],"history":{{"count":0,"bytes":{bytes}}}}}"#)
}

#[test]
fn the_history_is_read_up_to_the_mark_and_past_it_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(QUEUE_FILE), queue_json(4)).unwrap();
    fs::write(dir.path().join(HISTORY_FILE), "a\nb\nc\nuncommitted\n").unwrap();
    let read = files::read(dir.path()).unwrap();
    assert_eq!(read.queue.unwrap(), queue_json(4).into_bytes());
    assert_eq!(read.history, [b"a".to_vec(), b"b".to_vec()]);
}

#[test]
fn a_history_shorter_than_its_mark_keeps_its_whole_lines() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(QUEUE_FILE), queue_json(1000)).unwrap();
    fs::write(dir.path().join(HISTORY_FILE), "a\nb\ntor").unwrap();
    let read = files::read(dir.path()).unwrap();
    assert_eq!(read.history, [b"a".to_vec(), b"b".to_vec()]);
}

#[test]
fn an_unreadable_queue_file_is_copied_as_is_with_every_whole_line_and_left_in_place() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(QUEUE_FILE), "{ half a").unwrap();
    fs::write(dir.path().join(HISTORY_FILE), "a\nb\n").unwrap();
    let read = files::read(dir.path()).unwrap();
    assert_eq!(read.queue.unwrap(), b"{ half a");
    assert_eq!(read.history.len(), 2);
    let names: Vec<_> = fs::read_dir(dir.path()).unwrap().collect();
    assert_eq!(names.len(), 2, "nothing moved aside or added");
}

#[test]
fn a_dir_without_queue_files_reads_empty() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        files::read(&dir.path().join("none")).unwrap(),
        Default::default()
    );
}

#[test]
fn repo_keys_are_stable_keyed_and_line_keys_sort_in_history_order() {
    let path = Path::new("/src/r/.git");
    let key = repo_key(&cipher(), path);
    assert_eq!(key, repo_key(&cipher(), path));
    assert_ne!(key, repo_key(&cipher(), Path::new("/src/s/.git")));
    assert_ne!(key, repo_key(&SealCipher::new(&[8; 32]), path));
    let keys: Vec<Vec<u8>> = [0, 1, 255, 256, 70_000].map(|i| line_key(&key, i)).to_vec();
    assert!(keys.windows(2).all(|w| w[0] < w[1]));
    assert!(keys.iter().all(|k| k.starts_with(&key)));
}

#[test]
fn a_repos_rows_are_its_queue_file_then_its_lines() {
    let dir = tempfile::tempdir().unwrap();
    let common = repo(dir.path());
    let queue_dir = common.join(QUEUE_DIR);
    fs::create_dir_all(&queue_dir).unwrap();
    fs::write(queue_dir.join(QUEUE_FILE), queue_json(4)).unwrap();
    fs::write(queue_dir.join(HISTORY_FILE), "a\nb\n").unwrap();
    let rows = repo_rows(&cipher(), &common).unwrap();
    let key = repo_key(&cipher(), &common);
    let tables: Vec<Table> = rows.iter().map(|row| row.table).collect();
    assert_eq!(
        tables,
        [Table::MergeQueues, Table::MergeHistory, Table::MergeHistory]
    );
    assert_eq!(rows[0].key, key);
    assert_eq!(rows[2].key, line_key(&key, 1));
    assert_eq!(rows[2].plain, b"b");
}

#[test]
fn a_history_over_the_limit_is_an_error_naming_it() {
    let dir = tempfile::tempdir().unwrap();
    let history = fs::File::create(dir.path().join(HISTORY_FILE)).unwrap();
    history.set_len(files::MAX_HISTORY + 1).unwrap();
    let err = files::read(dir.path()).unwrap_err();
    assert!(err.contains(HISTORY_FILE) && err.contains("limit"), "{err}");
}

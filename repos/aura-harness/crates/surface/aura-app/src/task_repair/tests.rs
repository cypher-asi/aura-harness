use super::*;

fn fixture_git(root: &Path, args: &[&str]) {
    assert!(crate::test_git::command()
        .current_dir(root)
        .args(args)
        .status()
        .unwrap()
        .success());
}

#[test]
fn staged_parent_file_is_not_an_untracked_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    fixture_git(&root, &["init", "-q"]);
    fs::create_dir(root.join(".aura")).unwrap();
    let parent = root.join(TASKS_DIR);
    fs::write(&parent, "staged file").unwrap();
    fixture_git(&root, &["add", "-f", "--", TASKS_DIR]);
    fs::remove_file(&parent).unwrap();
    fs::create_dir(&parent).unwrap();
    let reason = check_ancestors(&root).unwrap_err();
    assert!(reason.to_string().contains("file in the index"), "{reason}");
}

#[cfg(unix)]
#[test]
fn trailing_dot_does_not_hide_directory_symlink() {
    let tmp = tempfile::tempdir().unwrap();
    let link = tmp.path().join("alias");
    std::os::unix::fs::symlink(tmp.path(), &link).unwrap();
    assert!(no_links(&link.join(".")).is_err());
}

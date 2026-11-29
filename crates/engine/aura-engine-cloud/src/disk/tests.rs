use super::*;

const GIB: u64 = 1024 * 1024 * 1024;

#[test]
fn a_disk_is_pruned_from_85_percent_and_turns_refused_from_95() {
    assert_eq!(decide(80 * GIB, 100 * GIB), Action::Nothing);
    assert_eq!(decide(85 * GIB, 100 * GIB), Action::Prune);
    assert_eq!(decide(1, 0), Action::Nothing, "an unknown size isn't full");
    assert!(check(94 * GIB, 100 * GIB).is_ok());
    let full = check(98 * GIB, 100 * GIB).unwrap_err();
    assert_eq!(full.percent, 98);
    let said = full.to_string();
    assert!(said.contains("98% full (98.0 GiB of 100.0 GiB)"), "{said}");
    assert!(said.contains("cargo clean"), "{said}");
}

#[test]
fn only_incremental_caches_are_pruned() {
    let workspace = tempfile::tempdir().unwrap();
    let target = workspace.path().join("target");
    let write = |path: &std::path::Path, bytes: usize| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, vec![0u8; bytes]).unwrap();
    };
    write(
        &target.join("debug/incremental/aura-1abc/s-1/dep-graph.bin"),
        4096,
    );
    write(
        &target.join("debug/incremental/aura-2def/s-2/query-cache.bin"),
        1024,
    );
    write(
        &target.join("x86_64-unknown-linux-gnu/release/incremental/k/s/q.bin"),
        512,
    );
    write(&target.join("debug/deps/libaura.rlib"), 100);
    write(&target.join("debug/build/aura-1/output"), 10);
    write(&workspace.path().join("src/incremental/keep.rs"), 7);

    // Never `target_dirs`: a test run has its own CARGO_TARGET_DIR set,
    // and pruning it would delete the run's real caches.
    let targets = [target.clone()];
    let freed = prune_incremental(&targets);
    assert_eq!(freed, 4096 + 1024 + 512);
    assert!(!target.join("debug/incremental").exists());
    assert!(!target
        .join("x86_64-unknown-linux-gnu/release/incremental")
        .exists());
    assert!(
        target.join("debug/deps/libaura.rlib").exists(),
        "built crates stay"
    );
    assert!(target.join("debug/build/aura-1/output").exists());
    assert!(
        workspace.path().join("src/incremental/keep.rs").exists(),
        "source stays"
    );
    assert_eq!(prune_incremental(&targets), 0, "nothing left to free");
}

#[test]
fn a_workspace_without_a_target_folder_frees_nothing() {
    let workspace = tempfile::tempdir().unwrap();
    assert_eq!(prune_incremental(&[workspace.path().join("target")]), 0);
    let targets = target_dirs(workspace.path());
    assert_eq!(targets[0], workspace.path().join("target"));
}

#[test]
fn sizes_read_whole() {
    assert_eq!(readable(1536 * 1024 * 1024), "1.5 GiB");
    assert_eq!(readable(300 * 1024 * 1024), "300 MiB");
    let report = DiskReport {
        used: 9,
        total: 10,
        freed: 0,
    };
    assert!((report.share() - 0.9).abs() < 1e-9);
}

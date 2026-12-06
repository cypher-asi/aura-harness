use super::*;

#[test]
fn a_rust_repo_without_a_config_builds_and_tests_with_cargo() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("Cargo.toml"), "").unwrap();
    let config = QueueConfig::load(dir.path()).unwrap();
    assert_eq!(config.target, "main");
    assert_eq!(
        config.build.as_deref(),
        Some("cargo build --workspace --all-targets")
    );
    assert_eq!(config.test.as_deref(), Some("cargo test --workspace"));
}

#[test]
fn a_key_this_build_does_not_know_is_left_out_not_refused() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".aura")).unwrap();
    std::fs::write(
        dir.path().join(CONFIG_PATH),
        "batch = 4\nfrom_a_newer_build = 2\n[later]\nx = 1\n",
    )
    .unwrap();
    let config = QueueConfig::load(dir.path()).unwrap();
    assert_eq!(config.batch, 4, "the keys it knows still count");
}

#[test]
fn a_repo_with_nothing_to_build_has_no_checks() {
    let dir = tempfile::tempdir().unwrap();
    let config = QueueConfig::load(dir.path()).unwrap();
    assert_eq!((config.build, config.test), (None, None));
}

#[test]
fn the_config_file_sets_target_checks_and_timeout() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("Cargo.toml"), "").unwrap();
    std::fs::create_dir_all(dir.path().join(".aura")).unwrap();
    std::fs::write(
        dir.path().join(CONFIG_PATH),
        "target = \"trunk\"\nbuild = \"\"\ntest = \"make check\"\ncheck_timeout_secs = 5\n",
    )
    .unwrap();
    let config = QueueConfig::load(dir.path()).unwrap();
    assert_eq!(config.target, "trunk");
    assert_eq!(config.build, None, "an empty command turns a check off");
    assert_eq!(config.test.as_deref(), Some("make check"));
    assert_eq!(config.check_timeout, Duration::from_secs(5));
    assert_eq!(config.land, Landing::Auto);
    let push = base_with("land = \"push\"\n");
    assert_eq!(push.land, Landing::Push);
}

fn base_with(text: &str) -> QueueConfig {
    let dir = tempfile::tempdir().unwrap();
    QueueConfig::unchecked("main")
        .with_checks(Some(text), dir.path())
        .unwrap()
}

#[test]
fn checks_come_from_the_given_text_and_keep_the_target() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("Cargo.toml"), "").unwrap();
    let base = QueueConfig::unchecked("trunk");
    let set = base
        .with_checks(Some("build = \"\"\ntarget = \"other\"\n"), dir.path())
        .unwrap();
    assert_eq!(set.target, "trunk");
    assert_eq!(set.build, None);
    assert_eq!(set.test.as_deref(), Some("cargo test --workspace"));
    let inferred = base.with_checks(None, dir.path()).unwrap();
    assert!(inferred.build.is_some());
    assert_eq!(target_in("target = \"trunk\""), Some("trunk".to_string()));
    assert_eq!(target_in("nonsense ="), None);
}

#[test]
fn a_bad_config_file_is_an_error_not_a_silent_default() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".aura")).unwrap();
    std::fs::write(dir.path().join(CONFIG_PATH), "targte = \"x\"").unwrap();
    assert!(matches!(
        QueueConfig::load(dir.path()),
        Err(QueueError::Config { .. })
    ));
}

#[test]
fn the_target_sets_the_batch_size_within_bounds() {
    let dir = tempfile::tempdir().unwrap();
    let base = QueueConfig::unchecked("main");
    let batch = |text: Option<&str>| base.with_checks(text, dir.path()).unwrap().batch;
    assert_eq!(batch(None), 1, "one at a time unless set");
    assert_eq!(batch(Some("test = \"make check\"")), 1);
    assert_eq!(batch(Some("batch = 1")), 1);
    assert_eq!(batch(Some("batch = 3")), 3);
    assert_eq!(batch(Some("batch = 99")), crate::batch::MAX_BATCH);
}

#[test]
fn the_preship_check_is_read_only_when_named() {
    let named = "preship = \"bash .aura/queue-check.sh test\"\nbatch = 4\n";
    assert_eq!(
        preship_in(named).as_deref(),
        Some("bash .aura/queue-check.sh test")
    );
    assert_eq!(preship_in("batch = 4"), None);
    assert_eq!(preship_in("preship = \"  \""), None);
    assert_eq!(preship_in("nonsense ="), None);
    let dir = tempfile::tempdir().unwrap();
    let queue = QueueConfig::unchecked("main").with_checks(Some(named), dir.path());
    assert!(queue.is_ok(), "the queue accepts the key it doesn't use");
}

#[test]
fn the_target_sets_the_pipeline_depth_within_bounds() {
    let dir = tempfile::tempdir().unwrap();
    let base = QueueConfig::unchecked("main");
    let depth = |text: Option<&str>| base.with_checks(text, dir.path()).unwrap().pipeline;
    assert_eq!(depth(None), 1, "one batch at a time unless set");
    assert_eq!(depth(Some("batch = 4")), 1);
    assert_eq!(depth(Some("pipeline = 3")), 3);
    assert_eq!(depth(Some("pipeline = 99")), crate::batch::MAX_PIPELINE);
}

#[test]
fn the_target_sets_the_leaf_count_within_bounds() {
    let dir = tempfile::tempdir().unwrap();
    let base = QueueConfig::unchecked("main");
    let leaves = |text: Option<&str>| base.with_checks(text, dir.path()).unwrap().leaves;
    assert_eq!(leaves(None), 1, "no tree unless set");
    assert_eq!(leaves(Some("leaves = 4")), 4);
    assert_eq!(leaves(Some("leaves = 0")), 1);
    assert_eq!(leaves(Some("leaves = 99")), crate::tree::MAX_LEAVES);
}

#[test]
fn the_cloud_build_folder_is_read_only_when_it_stays_in_the_repo() {
    let cases = [
        (
            "cloud_build = \"repos/aura-harness\"",
            Some("repos/aura-harness"),
        ),
        (
            "cloud_build = \"repos/aura-harness/\"",
            Some("repos/aura-harness"),
        ),
        ("cloud_build = \".\"", Some(".")),
        ("cloud_build = \"\"", None),
        ("cloud_build = \"/etc\"", None),
        ("cloud_build = \"../elsewhere\"", None),
        ("batch = 4", None),
        ("nonsense =", None),
    ];
    for (text, want) in cases {
        assert_eq!(cloud_build_in(text).as_deref(), want, "{text}");
    }
    let dir = tempfile::tempdir().unwrap();
    let queue = QueueConfig::unchecked("main")
        .with_checks(Some("cloud_build = \"repos/aura-harness\""), dir.path());
    assert!(queue.is_ok(), "the queue accepts the key it doesn't use");
}

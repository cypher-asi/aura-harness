use super::*;

#[test]
fn test_hello_world_message_exact() {
    assert_eq!(hello_world_message(), "Hello, World!");
}

#[test]
fn only_the_terminal_ui_runs_agents_below_itself() {
    let lowers = |args: &[&str]| {
        let cli = Cli::try_parse_from(args).expect("parses");
        runtime_thread_start(&cli).is_some()
    };
    assert!(lowers(&["aura", "--terminal"]));
    assert!(lowers(&["aura", "run"]));
    assert!(
        !lowers(&["aura", "run", "--ui", "none"]),
        "the headless node"
    );
    assert!(!lowers(&["aura", "-p", "hi"]));
    assert!(!lowers(&["aura", "whoami"]));
}

#[test]
fn test_hello_world_prints() {
    hello_world();
}

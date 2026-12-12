//! A GitHub repo's `owner/repo` in the chat: its link, and a click on it
//! opening what the workspace holds of it, else the repo on GitHub.

use super::*;

const BILLING: &str = "cypher-asi/aura-billing";
const BILLING_PAGE: &str = "https://github.com/cypher-asi/aura-billing";

/// An app, its links held, whose agent works in a workspace holding
/// `files`, each a line long.
fn holding(files: &[&str]) -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    for file in files {
        let path = dir.path().join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "line 1\n").unwrap();
    }
    let mut app = App::new();
    app.hold_opened_links();
    app.process_command(UiCommand::SetSandboxRoot(dir.path().to_path_buf()));
    (dir, app)
}

fn notice(app: &App) -> Option<String> {
    app.notification().map(|(text, _)| text.clone())
}

#[test]
fn a_repo_link_round_trips_its_slug_and_copies_its_page() {
    let url = repo_link_url(BILLING);
    assert_eq!(&*url, "aura-repo:cypher-asi/aura-billing");
    assert_eq!(repo_link_target(&url), Some(BILLING));
    for bad in [
        "aura-repo:",
        "aura-repo:a/b/c",
        "aura-repo:../etc",
        "aura-repo:a/b.c",
        "aura-repo:-a/b",
        "aura-repo:a/b c",
        "aura-file:a/b",
    ] {
        assert_eq!(repo_link_target(bad), None, "{bad}");
    }
    assert_eq!(link_copy_text(&url), BILLING_PAGE);
}

#[test]
fn a_repo_the_workspace_holds_nothing_of_opens_on_github() {
    let (_dir, mut app) = holding(&["src/a.rs", "repos/p/src/b.rs"]);
    app.open_repo_link(BILLING);
    assert!(app.finding_file(), "the workspace is asked first");
    assert!(app.opened_links().is_empty());
    app.settle_file_lookup();
    assert_eq!(app.opened_links(), [BILLING_PAGE]);
    assert_eq!(notice(&app), None);
    assert!(app.detail_view().is_none());
}

#[test]
fn with_no_workspace_a_repo_opens_on_github_at_once() {
    let mut app = App::new();
    app.hold_opened_links();
    app.open_repo_link("cypher-asi/old-billing");
    assert_eq!(
        app.opened_links(),
        ["https://github.com/cypher-asi/old-billing"]
    );
}

#[test]
fn a_two_segment_path_to_a_workspace_file_opens_the_file() {
    let (_dir, mut app) = holding(&["tools/run-all", "repos/p/scripts/run-x", "a/deep/x-y/z-w"]);
    for (slug, file) in [
        ("tools/run-all", "tools/run-all"),
        ("scripts/run-x", "repos/p/scripts/run-x"),
        ("x-y/z-w", "a/deep/x-y/z-w"),
    ] {
        app.close_detail();
        app.open_repo_link(slug);
        app.settle_file_lookup();
        assert_eq!(file_shown(&app), Some((file.into(), 0)), "{slug}");
    }
    assert!(app.opened_links().is_empty(), "nothing went to GitHub");
}

#[test]
fn a_workspace_folder_says_so_and_opens_nothing() {
    let (_dir, mut app) = holding(&["crates/aura-ui/src/lib.rs"]);
    app.open_repo_link("aura-ui/src");
    app.settle_file_lookup();
    assert!(app.detail_view().is_none());
    assert!(app.opened_links().is_empty());
    assert_eq!(
        notice(&app).as_deref(),
        Some("aura-ui/src is a folder in this agent's workspace")
    );
}

#[test]
fn a_path_in_a_workspace_folder_named_as_its_owner_is_no_file() {
    let (_dir, mut app) = holding(&["scripts/a.sh"]);
    app.open_repo_link("scripts/run-x");
    app.settle_file_lookup();
    assert!(app.opened_links().is_empty());
    assert_eq!(
        notice(&app).as_deref(),
        Some("No file scripts/run-x in this agent's workspace")
    );
}

#[test]
fn a_click_on_a_repo_in_a_reply_opens_it_on_github() {
    let (_dir, mut app) = holding(&["src/a.rs"]);
    let reply = "Billing lives in `cypher-asi/aura-billing`, and cypher-asi/old-billing too.";
    app.add_message(Message::new(MessageRole::Assistant, reply));
    for (needle, page) in [
        (BILLING, BILLING_PAGE),
        (
            "cypher-asi/old-billing",
            "https://github.com/cypher-asi/old-billing",
        ),
    ] {
        let buffer = draw(&mut app);
        let (column, row) = cell_of(&app, &buffer, needle);
        assert!(app.open_link_at(column + 3, row), "{needle} is a link");
        app.settle_file_lookup();
        assert_eq!(app.opened_links().last().map(String::as_str), Some(page));
    }
    // A right click copies the repo's page.
    let buffer = draw(&mut app);
    let (column, row) = cell_of(&app, &buffer, BILLING);
    assert!(app.right_click_takes(column, row));
    assert_eq!(app.select.copy_pending_text.as_deref(), Some(BILLING_PAGE));
}

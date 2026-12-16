use super::*;
use aura_core_types::Plan;

const OPUS: &str = "claude/claude-opus-4-7";
const SONNET: &str = "claude/claude-sonnet-4-6";
const NOW: u64 = 1_000_000;

fn account(id: &str) -> PlanAccount {
    PlanAccount {
        id: id.to_string(),
        provider: ProviderKind::Claude,
        label: format!("{id}@x.com"),
        plan: None,
    }
}

fn reading(window: &str, used: f64, resets_at: Option<u64>) -> PlanUsage {
    PlanUsage {
        plan: Plan::Claude,
        account: None,
        window: window.to_string(),
        used,
        resets_at,
    }
}

fn ids(ranked: &[PlanAccount]) -> Vec<&str> {
    ranked.iter().map(|a| a.id.as_str()).collect()
}

#[test]
fn new_work_goes_to_the_account_with_the_most_left() {
    let book = PlanBook::in_memory();
    let accounts = [account("a"), account("b"), account("c")];
    book.observe("a", &[reading("5h", 0.6, None)], NOW);
    book.observe(
        "b",
        &[reading("5h", 0.2, None), reading("7d", 0.7, None)],
        NOW,
    );
    assert_eq!(
        ids(&book.rank(&accounts, OPUS, None, NOW)),
        ["c", "a", "b"],
        "c is unread, a's most used window is at 60%, b's at 70%"
    );
}

#[test]
fn ties_go_to_the_window_reset_first_then_to_link_order() {
    let book = PlanBook::in_memory();
    let accounts = [account("a"), account("b"), account("c")];
    book.observe("a", &[reading("5h", 0.5, Some(NOW + 900))], NOW);
    book.observe("b", &[reading("5h", 0.5, Some(NOW + 300))], NOW);
    book.observe("c", &[reading("5h", 0.5, Some(NOW + 900))], NOW);
    assert_eq!(ids(&book.rank(&accounts, OPUS, None, NOW)), ["b", "a", "c"]);
}

#[test]
fn a_window_past_its_reset_counts_as_unused() {
    let book = PlanBook::in_memory();
    let accounts = [account("a"), account("b")];
    book.observe("a", &[reading("5h", 0.9, Some(NOW + 10))], NOW);
    book.observe("b", &[reading("5h", 0.3, None)], NOW);
    assert_eq!(ids(&book.rank(&accounts, OPUS, None, NOW)), ["b", "a"]);
    assert_eq!(
        ids(&book.rank(&accounts, OPUS, None, NOW + 11)),
        ["a", "b"],
        "a's window reset"
    );
}

#[test]
fn a_conversation_stays_on_its_account_until_it_nears_a_limit() {
    let book = PlanBook::in_memory();
    let accounts = [account("a"), account("b")];
    book.served("a", OPUS, Some("chat"), NOW);
    book.observe("a", &[reading("5h", 0.8, None)], NOW);
    book.observe("b", &[reading("5h", 0.1, None)], NOW);
    assert_eq!(
        ids(&book.rank(&accounts, OPUS, Some("chat"), NOW)),
        ["a", "b"]
    );
    assert_eq!(
        ids(&book.rank(&accounts, OPUS, Some("other"), NOW)),
        ["b", "a"],
        "another conversation goes where most is left"
    );

    book.observe("a", &[reading("5h", 0.96, None)], NOW);
    assert_eq!(
        ids(&book.rank(&accounts, OPUS, Some("chat"), NOW)),
        ["b", "a"]
    );
    assert_eq!(book.hold("a", OPUS, NOW), Some(Hold::Near("5h".into())));

    book.observe("b", &[reading("5h", 0.99, None)], NOW);
    assert_eq!(
        ids(&book.rank(&accounts, OPUS, Some("chat"), NOW)),
        ["a", "b"],
        "no account has more room: stay"
    );
}

#[test]
fn a_conversation_forgets_its_account_after_an_hour() {
    let book = PlanBook::in_memory();
    let accounts = [account("a"), account("b")];
    book.served("b", OPUS, Some("chat"), NOW);
    assert_eq!(book.sticky("chat", NOW + 60).as_deref(), Some("b"));
    assert_eq!(
        ids(&book.rank(&accounts, OPUS, Some("chat"), NOW)),
        ["b", "a"]
    );
    assert_eq!(book.sticky("chat", NOW + 3_600), None);
    assert_eq!(
        ids(&book.rank(&accounts, OPUS, Some("chat"), NOW + 3_600)),
        ["a", "b"]
    );
}

#[test]
fn a_limited_account_ranks_last_until_its_limit_resets() {
    let book = PlanBook::in_memory();
    let accounts = [account("a"), account("b"), account("c")];
    book.limited("a", Some("5h"), NOW + 500, NOW);
    book.limited("b", Some("7d"), NOW + 200, NOW);
    assert_eq!(
        ids(&book.rank(&accounts, OPUS, None, NOW)),
        ["c", "b", "a"],
        "held ones last, the soonest back first"
    );
    assert!(matches!(
        book.hold("a", OPUS, NOW),
        Some(Hold::Limit(Limit { until, .. })) if until == NOW + 500
    ));
    assert_eq!(
        ids(&book.rank(&accounts, OPUS, None, NOW + 500)),
        ["a", "b", "c"]
    );
}

#[test]
fn a_model_scoped_limit_holds_only_that_family() {
    let book = PlanBook::in_memory();
    let accounts = [account("a"), account("b")];
    book.limited("a", Some("7d_opus"), NOW + 500, NOW);
    assert_eq!(ids(&book.rank(&accounts, OPUS, None, NOW)), ["b", "a"]);
    assert_eq!(ids(&book.rank(&accounts, SONNET, None, NOW)), ["a", "b"]);
    assert!(
        !book.exhausted(&[account("a")], NOW),
        "Sonnet still runs on a"
    );
    book.limited("a", None, NOW + 100, NOW);
    assert!(book.exhausted(&[account("a")], NOW));
    assert!(!book.exhausted(&accounts, NOW), "b is free");
}

#[test]
fn a_served_call_ends_the_limits_on_its_model() {
    let book = PlanBook::in_memory();
    let accounts = [account("a"), account("b")];
    book.limited("a", Some("7d_opus"), NOW + 500, NOW);
    book.limited("a", Some("7d_sonnet"), NOW + 500, NOW);
    book.served("a", OPUS, None, NOW + 10);
    assert_eq!(ids(&book.rank(&accounts, OPUS, None, NOW + 10)), ["a", "b"]);
    assert_eq!(
        ids(&book.rank(&accounts, SONNET, None, NOW + 10)),
        ["b", "a"],
        "the Sonnet limit stands"
    );
}

#[test]
fn an_account_whose_sign_in_failed_cools_down() {
    let book = PlanBook::in_memory();
    let accounts = [account("a"), account("b")];
    book.cool("a", NOW + 300);
    assert_eq!(ids(&book.rank(&accounts, OPUS, None, NOW)), ["b", "a"]);
    assert_eq!(book.hold("a", OPUS, NOW), Some(Hold::SignIn));
    assert_eq!(
        ids(&book.rank(&accounts, OPUS, None, NOW + 300)),
        ["a", "b"]
    );
}

#[test]
fn books_on_one_file_share_what_they_learn() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("plan_status.json");
    let accounts = [account("a"), account("b")];
    let one = PlanBook::at(&file);
    let other = PlanBook::at(&file);
    one.limited("a", Some("7d"), NOW + 500, NOW);
    assert_eq!(
        ids(&other.rank(&accounts, OPUS, None, NOW)),
        ["b", "a"],
        "a limit is written at once"
    );
    other.observe("b", &[reading("5h", 0.4, None)], NOW + 1);
    let status = one.status("b").expect("b's readings were written");
    assert_eq!(status.windows[0].used, 0.4);

    let later = PlanBook::at(&file);
    assert!(later.status("a").unwrap().limit_for(OPUS, NOW).is_some());
    let json = std::fs::read_to_string(&file).unwrap();
    assert!(!json.contains("@x.com"), "ids only, no emails: {json}");
}

#[test]
fn the_newer_word_on_an_account_wins() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("plan_status.json");
    let accounts = [account("a"), account("b")];
    let one = PlanBook::at(&file);
    let other = PlanBook::at(&file);
    one.limited("a", None, NOW + 500, NOW);
    let _ = other.rank(&accounts, OPUS, None, NOW);
    one.served("a", OPUS, None, NOW + 20);
    assert_eq!(
        ids(&other.rank(&accounts, OPUS, None, NOW + 20)),
        ["a", "b"],
        "a served a call after its limit, so it is free"
    );
}

#[test]
fn readings_are_written_at_most_every_half_minute() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("plan_status.json");
    let one = PlanBook::at(&file);
    let other = PlanBook::at(&file);
    one.observe("a", &[reading("5h", 0.1, None)], NOW);
    one.observe("a", &[reading("5h", 0.2, None)], NOW + 5);
    assert_eq!(other.status("a").unwrap().windows[0].used, 0.1);
    one.observe("a", &[reading("5h", 0.3, None)], NOW + 40);
    assert_eq!(other.status("a").unwrap().windows[0].used, 0.3);
}

#[test]
fn an_unreadable_file_starts_afresh() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("plan_status.json");
    std::fs::write(&file, "not json").unwrap();
    let book = PlanBook::at(&file);
    assert!(book.status("a").is_none());
    book.limited("a", None, NOW + 10, NOW);
    assert!(PlanBook::at(&file).status("a").is_some(), "rewritten");
}

#[test]
fn windows_scoped_to_a_model_limit_only_its_family() {
    assert!(limits_model("5h", OPUS));
    assert!(limits_model("7d", SONNET));
    assert!(limits_model("7d_opus", OPUS));
    assert!(!limits_model("7d_opus", SONNET));
    assert!(limits_model("7d_sonnet", SONNET));
    assert!(limits_model("7d_oauth_apps", SONNET), "not a model family");
}

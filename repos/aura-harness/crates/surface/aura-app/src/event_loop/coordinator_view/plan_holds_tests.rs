//! One alert per account and limit window: opening, joining, and ending
//! at the reset.

use super::*;

const SPENT: &str = "node n1 turn failed: ChatGPT plan limit reached (weekly window); it resets \
                     in 6d 9h. (account: OpenAI ChatGPT Pro, 1@fact0ry.com)";
const HOUR_MS: u64 = 60 * 60 * 1000;
const NOW: u64 = 1_000_000;

fn member(n: u8, owes: bool) -> HeldMember {
    HeldMember {
        member: AgentId::new([n; 32]),
        name: format!("RUS{n}"),
        owes,
    }
}

fn coordinator() -> AgentId {
    AgentId::new([99; 32])
}

fn join(holds: &PlanHolds, why: &str, held: HeldMember, now: u64) -> Join {
    holds.join(HoldKey::of("aura", why), coordinator(), held, (why, now))
}

#[test]
fn the_key_is_the_channel_the_account_and_the_window() {
    let key = HoldKey::of("aura", SPENT);
    assert_eq!(key.accounts, ["OpenAI ChatGPT Pro, 1@fact0ry.com"]);
    assert_eq!(key.window.as_deref(), Some("weekly"));
    assert_eq!(
        key.topic(),
        "plan-limit:aura:OpenAI ChatGPT Pro, 1@fact0ry.com:weekly"
    );
    assert_eq!(reset_words(SPENT).as_deref(), Some("6d 9h"));
    assert_eq!(window_of("Insufficient credits: 402"), None);
    assert_eq!(reset_words("Insufficient credits: 402"), None);
}

#[test]
fn the_first_member_opens_the_hold_and_the_next_join_it_quietly() {
    let holds = PlanHolds::default();
    let Join::Opened(hold) = join(&holds, SPENT, member(1, true), NOW) else {
        panic!("the first member opens it");
    };
    assert_eq!(hold.coordinator, coordinator());
    assert!(hold.resets_at.is_some_and(|at| at > NOW + 6 * 24 * HOUR_MS));
    assert_eq!(
        join(&holds, SPENT, member(2, true), NOW + HOUR_MS),
        Join::Added
    );
    assert_eq!(
        join(&holds, SPENT, member(1, true), NOW + HOUR_MS),
        Join::Known
    );
    let open = holds.of_channel("aura");
    assert_eq!(open.len(), 1, "{open:?}");
    let names: Vec<&str> = open[0].1.members.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(names, ["RUS1", "RUS2"]);

    let other = SPENT.replace("1@fact0ry.com", "2@fact0ry.com");
    assert!(
        matches!(join(&holds, &other, member(3, true), NOW), Join::Opened(_)),
        "another account is another alert"
    );
    let five_hour = SPENT.replace("weekly", "5-hour");
    assert!(
        matches!(
            join(&holds, &five_hour, member(4, true), NOW),
            Join::Opened(_)
        ),
        "another window is another alert"
    );
}

#[test]
fn the_hold_ends_at_its_reset_and_the_next_window_alerts_again() {
    let holds = PlanHolds::default();
    let Join::Opened(hold) = join(&holds, SPENT, member(1, true), NOW) else {
        panic!("opened");
    };
    let reset = hold.resets_at.unwrap();
    assert!(holds.take_reset(reset - 1).is_empty(), "not before");
    assert!(
        holds.worked(member(1, true).member).is_empty(),
        "the account stays spent until its reset"
    );
    assert_eq!(holds.of_channel("aura").len(), 1);
    assert_eq!(
        join(&holds, SPENT, member(1, true), NOW + HOUR_MS),
        Join::Added,
        "it may join again; nobody hears"
    );

    let ended = holds.take_reset(reset);
    assert_eq!(ended.len(), 1);
    assert!(holds.of_channel("aura").is_empty());
    assert!(matches!(
        join(&holds, SPENT, member(2, true), reset + 1),
        Join::Opened(_)
    ));
}

#[test]
fn a_hold_naming_no_reset_ends_once_a_members_call_works() {
    let holds = PlanHolds::default();
    let credits = "Insufficient credits: 402";
    assert!(matches!(
        join(&holds, credits, member(1, true), NOW),
        Join::Opened(_)
    ));
    assert!(holds.take_reset(NOW + 100 * HOUR_MS).is_empty());
    assert!(
        holds.worked(member(7, true).member).is_empty(),
        "not its member"
    );
    assert_eq!(holds.worked(member(1, true).member).len(), 1);
    assert!(holds.of_channel("aura").is_empty());
}

#[test]
fn the_alert_names_the_account_the_members_the_reset_and_the_options() {
    let holds = PlanHolds::default();
    let Join::Opened(mut hold) = join(&holds, SPENT, member(1, true), NOW) else {
        panic!("opened");
    };
    hold.members.push(member(2, false));
    let key = HoldKey::of("aura", SPENT);
    assert_eq!(
        alert_text(&key, &hold),
        "Plan limit reached on OpenAI ChatGPT Pro, 1@fact0ry.com (weekly window):\n\
         - Held: RUS1\n\
         - Stopped, no work waiting: RUS2\n\
         - Resets in 6d 9h: their work waits and carries on by itself then.\n\
         - Options: link another ChatGPT account, allow zOS credits for them (tell the \
         coordinator), or wait."
    );

    let notice = notice(&key, &hold);
    assert_eq!(notice.to, coordinator());
    assert_eq!(notice.topic.as_deref(), Some(key.topic().as_str()));
    assert!(notice.inbox.is_none(), "a harness notice");
    assert!(
        notice.prompt.starts_with("Plan limit reached on OpenAI"),
        "{}",
        notice.prompt
    );
    assert!(
        notice.prompt.contains("don't retry these members"),
        "{}",
        notice.prompt
    );
    assert!(notice.shown.contains("RUS1, RUS2 held"), "{}", notice.shown);
}

#[test]
fn an_unnamed_account_and_a_credit_limit_are_said_plainly() {
    let holds = PlanHolds::default();
    let credits = "Insufficient credits: 402";
    let Join::Opened(hold) = join(&holds, credits, member(1, true), NOW) else {
        panic!("opened");
    };
    let text = alert_text(&HoldKey::of("aura", credits), &hold);
    assert!(
        text.starts_with("Usage or credit limit reached on an account the error doesn't name:"),
        "{text}"
    );
    assert!(text.contains("names no reset"), "{text}");
    assert!(text.contains("add credits, or wait"), "{text}");
}

//! Reading a held member's trouble, and telling it once.

use super::*;
use std::sync::Arc;
use std::time::Duration;

const LIMIT: &str =
    "node n1 turn failed: Claude plan limit reached (weekly window); it resets in 3d 4h.";

fn plan_limit() -> Trouble {
    Trouble::PlanLimit(LIMIT.to_string())
}

fn held(trouble: &Trouble, cloud: bool, room: bool) -> Option<(bool, String)> {
    let plan = match trouble {
        Trouble::PlanLimit(why) => plan_named(why).map(|plan| (plan, room)),
        _ => None,
    };
    diagnose(&Held {
        trouble,
        cloud,
        plan,
        retried: false,
    })
}

fn line(member: AgentId, name: &str, text: &str) -> Line {
    Line {
        member,
        name: name.to_string(),
        text: text.to_string(),
    }
}

#[test]
fn only_a_cloud_member_whose_plan_has_room_elsewhere_is_the_coordinators_to_fix() {
    let trouble = plan_limit();
    let (fixable, text) = held(&trouble, true, true).unwrap();
    assert!(fixable);
    assert!(text.contains("another Claude account has room"), "{text}");
    assert!(text.contains("Retry them with `manage_members`"), "{text}");
    assert!(text.contains("`cloud_replace`"), "{text}");
    assert!(
        !text.contains("node n1"),
        "the node's prefix is cut: {text}"
    );

    for (cloud, room) in [(true, false), (false, true), (false, false)] {
        let (fixable, text) = held(&trouble, cloud, room).unwrap();
        assert!(!fixable, "cloud {cloud}, room {room}");
        assert!(text.contains("link another Claude account"), "{text}");
        assert!(text.contains("zOS credits"), "{text}");
    }
}

#[test]
fn held_again_after_a_retry_its_machine_is_replaced() {
    let trouble = plan_limit();
    let held = Held {
        trouble: &trouble,
        cloud: true,
        plan: Some((ProviderKind::Claude, true)),
        retried: true,
    };
    let (fixable, text) = diagnose(&held).unwrap();
    assert!(fixable);
    assert!(text.contains("again after a retry"), "{text}");
    assert!(text.contains("`cloud_replace` them"), "{text}");
    assert!(!text.contains("Retry them"), "{text}");
}

#[tokio::test]
async fn the_loop_wakes_for_lines_that_waited_and_not_before() {
    let troubles = Arc::new(Troubles::default());
    let coordinator = AgentId::new([2; 32]);
    let quiet = tokio::time::timeout(Duration::from_millis(30), troubles.due()).await;
    assert!(quiet.is_err(), "nothing waits");
    let now = Instant::now();
    let to_coordinator = Hearer::Coordinator(coordinator);
    troubles.tell(
        to_coordinator,
        line(AgentId::new([1; 32]), "RUS200", "a"),
        now,
    );
    let early = tokio::time::timeout(Duration::from_millis(30), troubles.due()).await;
    assert!(early.is_err(), "not before its window is over");

    let waiting = tokio::spawn({
        let troubles = Arc::clone(&troubles);
        async move { troubles.due().await }
    });
    tokio::task::yield_now().await;
    let earlier = now.checked_sub(GATHER).expect("an earlier instant");
    let to_channel = Hearer::Channel("site".to_string(), coordinator);
    troubles.tell(
        to_channel.clone(),
        line(AgentId::new([3; 32]), "ENG9", "b"),
        earlier,
    );
    let woke = tokio::time::timeout(Duration::from_secs(5), waiting).await;
    woke.expect("a line that waited wakes it").expect("joined");
    let due = troubles.take_due(Instant::now());
    assert_eq!(due.len(), 1, "{due:?}");
    assert_eq!(due[0].0, to_channel);
}

#[test]
fn credits_and_sign_ins_are_the_users_and_a_retried_error_is_nobodys() {
    let credits = Trouble::PlanLimit("Insufficient credits: 402".to_string());
    let (fixable, text) = held(&credits, true, true).unwrap();
    assert!(!fixable);
    assert!(text.contains("usage or credit limit"), "{text}");

    let sign_in = Trouble::SignIn("OAuth access token has been revoked".to_string());
    let (fixable, text) = held(&sign_in, true, true).unwrap();
    assert!(!fixable);
    assert!(text.contains("signs in again"), "{text}");

    let timeout = Trouble::Transient("Request timed out".to_string());
    assert_eq!(held(&timeout, true, true), None);
}

#[test]
fn the_plan_is_read_from_the_limit_and_a_long_reason_is_cut() {
    assert_eq!(plan_named(LIMIT), Some(ProviderKind::Claude));
    assert_eq!(
        plan_named("ChatGPT plan limit reached (5-hour window)."),
        Some(ProviderKind::Chatgpt)
    );
    assert_eq!(plan_named("Usage limit reached; it resets in 1d 0h."), None);
    let long = format!("{}.", "x".repeat(400));
    assert_eq!(quoted(&long).chars().count(), WHY_CHARS);
    assert_eq!(quoted("plan limit reached."), "plan limit reached");
}

#[test]
fn a_member_is_told_of_once_until_a_call_of_its_own_works() {
    let troubles = Troubles::default();
    let (member, coordinator) = (AgentId::new([1; 32]), AgentId::new([2; 32]));
    let hearer = Hearer::Coordinator(coordinator);
    let now = Instant::now();
    assert!(troubles.tell(hearer.clone(), line(member, "RUS200", "held"), now));
    assert!(troubles.told(member));
    assert!(
        !troubles.tell(hearer.clone(), line(member, "RUS200", "held"), now),
        "a hold that comes back tells nothing new"
    );
    let due = troubles.take_due(now + GATHER);
    assert_eq!(due.len(), 1);
    assert!(
        !troubles.tell(hearer.clone(), line(member, "RUS200", "held"), now),
        "still told after the notice went"
    );

    troubles.cleared(member);
    assert!(!troubles.told(member));
    assert!(troubles.tell(hearer, line(member, "RUS200", "held again"), now));
}

#[test]
fn lines_gather_per_hearer_and_a_cleared_members_line_is_dropped() {
    let troubles = Troubles::default();
    let (one, two, three) = (
        AgentId::new([1; 32]),
        AgentId::new([3; 32]),
        AgentId::new([4; 32]),
    );
    let coordinator = AgentId::new([2; 32]);
    let now = Instant::now();
    let to_coordinator = Hearer::Coordinator(coordinator);
    let to_channel = Hearer::Channel("site".to_string(), coordinator);
    troubles.tell(to_coordinator.clone(), line(one, "RUS200", "a"), now);
    let later = now + Duration::from_secs(30);
    troubles.tell(to_coordinator, line(two, "RUS211", "a"), later);
    troubles.tell(to_channel, line(three, "RUS207", "b"), later);

    assert!(troubles
        .take_due(now + GATHER - Duration::from_secs(1))
        .is_empty());
    troubles.cleared(three);
    let due = troubles.take_due(now + GATHER);
    assert_eq!(due.len(), 1, "the channel's only line was cleared: {due:?}");
    let (hearer, lines) = &due[0];
    assert_eq!(*hearer, Hearer::Coordinator(coordinator));
    assert_eq!(lines.len(), 2, "gathered from the first line's time");
    assert!(troubles.take_due(now + 10 * GATHER).is_empty());
}

#[test]
fn five_members_held_with_every_account_out_make_one_post_and_no_notice() {
    let troubles = Troubles::default();
    let coordinator = AgentId::new([9; 32]);
    let (fixable, text) = held(&plan_limit(), true, false).unwrap();
    assert!(!fixable, "only the user can fix it");
    let channel = Hearer::Channel("site".to_string(), coordinator);
    let now = Instant::now();
    for n in 0..5u8 {
        let member = line(AgentId::new([n; 32]), &format!("RUS20{n}"), &text);
        assert!(troubles.tell(channel.clone(), member.clone(), now));
        assert!(!troubles.tell(channel.clone(), member, now), "held again");
    }
    let due = troubles.take_due(now + GATHER);
    assert_eq!(due.len(), 1, "{due:?}");
    assert_eq!(due[0].0, channel);
    assert_eq!(grouped(&due[0].1).len(), 1, "one line for all five");
}

#[test]
fn members_held_alike_share_a_line_and_the_notice_stays_short() {
    let coordinator = AgentId::new([9; 32]);
    let trouble = plan_limit();
    let (_, text) = held(&trouble, true, true).unwrap();
    let lines: Vec<Line> = (0..12u8)
        .map(|n| {
            line(
                AgentId::new([n; 32]),
                &format!("RUS{}", 200 + u32::from(n)),
                &text,
            )
        })
        .collect();
    let bullets = grouped(&lines);
    assert_eq!(bullets.len(), 1, "{bullets:?}");
    assert!(
        bullets[0].starts_with("- RUS200, RUS201,"),
        "{}",
        bullets[0]
    );

    let notice = notice(coordinator, &lines);
    assert_eq!(notice.to, coordinator);
    assert!(notice.shown.ends_with("and 4 more"), "{}", notice.shown);
    assert!(notice.inbox.is_none());
    assert!(
        notice.prompt.chars().count() < 600,
        "{} chars: {}",
        notice.prompt.chars().count(),
        notice.prompt
    );
}

//! Archiving a member whose work can't be saved never waits for the
//! user: one ask archives it, managed machines remain when they cannot be
//! copied home, and what that left unsaved is said in its chat, in its
//! channel and to its coordinator.

use super::cancelled_starts::{hub_placing, MACHINE};
use super::inbox::channel_with_member;
use super::*;
use crate::event_loop::agents::handle_member_ask;
use crate::event_loop::coordinator_view::members::MemberAction;
use crate::event_loop::subagents::lock;
use aura_engine_cloud::FakeProvider;

/// The posts in `member`'s channel.
fn posts(state: &LoopState<'_>, member: AgentId) -> Vec<String> {
    let (channel_id, _, _) = crate::event_loop::inbox::member_channel(&state.hub, member).unwrap();
    let store = state.hub.channels.as_ref().unwrap();
    let posts = store.posts(&channel_id, None).unwrap();
    posts.into_iter().map(|post| post.text).collect()
}

/// Wait until `member`'s channel holds a post with every one of `parts`.
async fn post_with(state: &LoopState<'_>, member: AgentId, parts: &[&str]) -> String {
    let found = async {
        loop {
            let has = |post: &String| parts.iter().all(|part| post.contains(part));
            if let Some(post) = posts(state, member).into_iter().find(has) {
                return post;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(30), found)
        .await
        .unwrap_or_else(|_| panic!("no post with {parts:?} in {:?}", posts(state, member)))
}

#[tokio::test]
async fn one_archive_of_a_member_on_an_unreachable_machine_archives_it_and_keeps_its_machine() {
    archive_on_an_unreachable_machine(true).await;
}

/// An unmanaged provider that cannot set a machine aside:
/// the machine is destroyed, and the loss is said, not hidden.
#[tokio::test]
async fn an_unreachable_machine_that_cant_be_kept_is_destroyed_and_its_loss_is_told() {
    archive_on_an_unreachable_machine(false).await;
}

/// The user archives a member whose machine can't be checkpointed or
/// copied home, on a provider that `keeps` such a machine or can't.
async fn archive_on_an_unreachable_machine(keeps: bool) {
    let (fixture, mut commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut asks = fixture.hub.coordinated.members.take_asks().unwrap();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let cloud_dir = TempDir::new().unwrap();
    let mut state = loop_state(&fixture, &mut b);
    // Its node refuses connections: no checkpoint, and no copy home.
    let (hub, fake) = hub_placing(member, cloud_dir.path()).await;
    state.cloud = cloud::CloudState::with_hub(Arc::clone(&hub));
    crate::event_loop::checkpoints::attach_cloud(&fixture.hub, &hub);
    if !keeps {
        fake.refuse("RenameVm");
    }
    let mut ended = state.cloud.take_ended();

    // One ask, no `y` and no second `/archive`: the app tries to save its
    // work, then archives it whatever came of that.
    handle_ui_event(&mut state, UiEvent::ArchiveAgent(member.to_hex()), &links).await;
    let ask = tokio::time::timeout(Duration::from_secs(60), asks.recv())
        .await
        .expect("the archive goes ahead by itself")
        .unwrap();
    assert_eq!(ask.action, MemberAction::ArchiveChecked);
    handle_member_ask(&mut state, ask).await;
    let archived = |state: &LoopState<'_>| {
        subagents::lock(&state.hub.registry)
            .find(member)
            .is_some_and(|agent| agent.archived)
    };
    assert!(archived(&state));
    let unsaved = ["Archived with work not saved:", MACHINE, "copied home next"];
    let said = post_with(&state, member, &unsaved).await;
    assert!(said.contains("couldn't be read"), "{said}");

    // Its machine can't be copied home either. It ends all the same.
    let recalled = tokio::time::timeout(Duration::from_secs(120), ended.recv())
        .await
        .expect("the recall ends")
        .unwrap();
    cloud::handle_ended(&mut state, recalled).await;
    assert!(
        !hub.is_placed(member),
        "no machine waits for `/local force`"
    );
    assert!(archived(&state));
    let fate = assert_machine_ended(&fake, keeps);
    let who = (coordinator, member);
    assert_loss_is_told(&state, &mut notices, &mut commands, who, fate).await;
}

/// That the machine ended as a provider that `keeps` it, or can't, ends
/// it: set aside for the recovery window, since nothing else holds its
/// work, or destroyed. Returns what the reports must say of it.
fn assert_machine_ended(fake: &FakeProvider, keeps: bool) -> &'static str {
    let calls = fake.calls();
    if keeps {
        assert_eq!(fake.calls_matching("Hibernate(").len(), 1, "{calls:?}");
        assert!(fake.calls_matching("Destroy(").is_empty(), "{calls:?}");
        assert_eq!(fake.machine_names().len(), 1, "{calls:?}");
        return "The machine is kept, hibernated";
    }
    assert_eq!(fake.calls_matching("Destroy(").len(), 1, "{calls:?}");
    assert!(fake.machine_names().is_empty(), "{calls:?}");
    "The machine is gone, and with it the uncommitted work on that machine"
}

/// Nothing is lost silently: the channel, the coordinator and the
/// member's chat each say what its machine ended with (`fate`), and none
/// of them sends anyone back to the user.
async fn assert_loss_is_told(
    state: &LoopState<'_>,
    notices: &mut mpsc::UnboundedReceiver<notices::Notice>,
    commands: &mut mpsc::Receiver<UiCommand>,
    (coordinator, member): (AgentId, AgentId),
    fate: &str,
) {
    let lost = ["couldn't be copied home", MACHINE, fate];
    let said = post_with(state, member, &lost).await;
    let told = std::iter::from_fn(|| notices.try_recv().ok())
        .find(|notice| notice.to == coordinator && notice.prompt.contains(lost[0]))
        .expect("the coordinator is told");
    assert!(told.prompt.contains(fate), "{}", told.prompt);
    let chat = system_texts(&drain(commands));
    assert!(chat.contains("Archived with work not saved:"), "{chat}");
    for asks in ["/local force", "accept_loss", "again"] {
        assert!(
            !said.contains(asks) && !told.prompt.contains(asks),
            "{asks}"
        );
    }
}

#[tokio::test]
async fn database_recovery_blocks_archive_sweeps_and_direct_recalls() {
    use aura_engine_cloud::MachineStatus;
    for status in [Some(MachineStatus::Running), None] {
        let (fixture, _commands) = fixture();
        let member = fixture.second;
        let mut b = borrowed(&fixture);
        let dir = TempDir::new().unwrap();
        let mut state = loop_state(&fixture, &mut b);
        let (hub, fake) = super::cancelled_starts::placed_fixture(member, dir.path(), status).await;
        state.cloud = cloud::CloudState::with_hub(Arc::clone(&hub));
        lock(&state.hub.registry).archive(member).unwrap();
        let db = lock(&state.hub.registry).data_dir().join("db");
        std::fs::create_dir_all(&db).unwrap();
        let marker = db.join(".aura-recovery");
        std::fs::write(&marker, "damaged").unwrap();
        let before = fake.calls();
        // A periodic sweep, a sign-in and an archive notification must
        // all leave the placement alone, even with a malformed marker.
        cloud::resume_archives(&state, 1000, false);
        cloud::resume_archives(&state, 2000, true);
        cloud::on_archive(&state, &[member]);
        assert!(!state.cloud.is_moving(member));
        assert!(hub.is_placed(member));
        assert_eq!(fake.calls(), before);
        if !hub.managed_fleet() {
            assert!(cloud::kept_agents(&state, &hub).contains(&member.to_hex()));
        }

        // Only the test copy leaves recovery. A real archive can now run,
        // but re-entering recovery before the task runs must stop it too.
        std::fs::remove_file(&marker).unwrap();
        let mut ended = state.cloud.take_ended();
        cloud::on_archive(&state, &[member]);
        assert!(state.cloud.is_moving(member));
        std::fs::write(marker, "recovering").unwrap();
        let event = tokio::time::timeout(Duration::from_secs(5), ended.recv())
            .await
            .unwrap()
            .unwrap();
        cloud::handle_ended(&mut state, event).await;
        assert!(!state.cloud.is_moving(member));
        assert!(hub.is_placed(member));
        assert_eq!(fake.calls(), before);
    }
}

#[tokio::test]
async fn recall_keeps_unreachable_managed_archives_even_when_asleep() {
    use aura_engine_cloud::MachineStatus;
    for status in [MachineStatus::Running, MachineStatus::Hibernated] {
        let (fixture, _commands) = fixture();
        let coordinator = channel_with_member(&fixture).await;
        let member = fixture.second;
        let mut notices = fixture.hub.take_notices();
        let mut b = borrowed(&fixture);
        let dir = TempDir::new().unwrap();
        let mut state = loop_state(&fixture, &mut b);
        let (hub, fake) =
            super::cancelled_starts::placed_fixture(member, dir.path(), Some(status)).await;
        state.cloud = cloud::CloudState::with_hub(Arc::clone(&hub));
        crate::event_loop::checkpoints::attach_cloud(&fixture.hub, &hub);
        let mut ended = state.cloud.take_ended();
        lock(&state.hub.registry).archive(member).unwrap();
        cloud::resume_archives(&state, 1000, false);
        assert!(state.cloud.is_moving(member));
        cloud::on_archive(&state, &[member]);
        let recalled = tokio::time::timeout(Duration::from_secs(120), ended.recv())
            .await
            .unwrap()
            .unwrap();
        cloud::handle_ended(&mut state, recalled).await;
        assert!(ended.try_recv().is_err());
        assert!(!state.cloud.is_moving(member));
        assert!(hub.is_placed(member));
        assert!(fake.calls_matching("Destroy(").is_empty());
        assert!(fake.calls_matching("RenameVm(").is_empty());
        assert_eq!(fake.machine_names().len(), 1);
        post_with(&state, member, &[MACHINE, "retained for recovery"]).await;
        assert!(std::iter::from_fn(|| notices.try_recv().ok())
            .any(|n| n.to == coordinator && n.prompt.contains("retained for recovery")));
    }
}

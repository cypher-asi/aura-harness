//! A member's machine kept for its recovery window instead of destroyed
//! ([`MachineEnd::Keep`]), listed, and its work saved for any member
//! ([`CloudHub::checkpoint_kept`]).

use super::*;
use aura_exec_tools::git_tool::checkpoint::{Report, Saved};
use std::collections::HashSet;
use std::time::Duration;

const WEEK: Duration = Duration::from_secs(7 * 24 * 3600);
const MACHINE: &str = "aura-sc01-0101";

/// A placed agent, its machine left with `end`; the kept machine's name.
pub(super) async fn left_with(
    end: MachineEnd,
) -> (Arc<CloudHub>, FakeProvider, tempfile::TempDir, AgentId) {
    let (hub, fake, dir) = hub();
    let agent = AgentId::generate();
    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).expect("mkdir");
    adopt_machine(&hub, &fake, agent, &project, None).await;
    hub.recall_anyway(agent, "destroyed", end, &BootReporter::none())
        .await
        .expect("moved");
    (hub, fake, dir, agent)
}

pub(super) fn kept_name(fake: &FakeProvider) -> String {
    let names = fake.machine_names();
    assert_eq!(names.len(), 1, "{names:?}");
    names[0].clone()
}

#[tokio::test]
async fn a_kept_machine_is_renamed_labeled_hibernated_and_deleted_by_boxd_later() {
    let (hub, fake, _dir, agent) = left_with(MachineEnd::Keep(WEEK)).await;

    assert!(!hub.is_placed(agent));
    let kept = kept_name(&fake);
    assert!(kept.starts_with("aura-sc01-0101-kept-"), "{kept}");
    let machine = fake.machine(&kept).expect("kept");
    assert_eq!(machine.status, crate::MachineStatus::Hibernated);
    let label = |key: &str| machine.labels.get(key).cloned().unwrap_or_default();
    assert_eq!(label(names::LABEL_ROLE), names::ROLE_KEPT);
    assert_eq!(label(names::LABEL_KEPT_FROM), MACHINE);
    assert_eq!(label(names::LABEL_AGENT), agent.to_hex());
    let delete = format!("SetDeleteAfter({kept}, {})", WEEK.as_secs());
    assert!(fake.calls().contains(&delete), "{:?}", fake.calls());
    assert!(
        fake.calls_matching("Destroy").is_empty(),
        "{:?}",
        fake.calls()
    );

    let listed = hub.kept_machines(agent).await.expect("listed");
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(
        (listed[0].name.as_str(), listed[0].was.as_str()),
        (kept.as_str(), MACHINE)
    );
    assert!(listed[0].until_ms > now_ms() + WEEK.as_secs() * 1000 - 60_000);
}

#[tokio::test]
async fn neither_the_orphan_sweep_nor_a_new_machine_takes_a_kept_one() {
    let (hub, fake, _dir, agent) = left_with(MachineEnd::Keep(WEEK)).await;
    let kept = kept_name(&fake);
    let install = fake
        .machine(&kept)
        .and_then(|m| m.labels.get(names::LABEL_INSTALL).cloned());
    assert_eq!(install.as_deref(), Some(hub.fleet.install()));

    let swept = hub
        .fleet
        .sweep_orphans(&HashSet::new())
        .await
        .expect("swept");
    assert!(swept.is_empty(), "{swept:?}");
    assert!(fake.machine(&kept).is_some());
    let claimed = hub
        .fleet
        .machine_listed_for(&agent.to_hex())
        .await
        .expect("listed");
    assert_eq!(claimed, None, "the agent's next machine starts fresh");
}

#[tokio::test]
async fn a_keep_boxd_refuses_destroys_the_machine_as_before() {
    let (hub, fake, dir) = hub();
    fake.refuse("UpdateVmLabels");
    let agent = AgentId::generate();
    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).expect("mkdir");
    adopt_machine(&hub, &fake, agent, &project, None).await;

    hub.recall_anyway(
        agent,
        "destroyed",
        MachineEnd::Keep(WEEK),
        &BootReporter::none(),
    )
    .await
    .expect("moved");

    assert!(
        fake.machine_names().is_empty(),
        "{:?}",
        fake.machine_names()
    );
    assert_eq!(fake.calls_matching("RenameVm").len(), 1);
    assert_eq!(
        fake.calls_matching("Destroy").len(),
        1,
        "{:?}",
        fake.calls()
    );
}

#[tokio::test]
async fn destroy_still_destroys() {
    let (_hub, fake, _dir, _agent) = left_with(MachineEnd::Destroy).await;
    assert!(
        fake.machine_names().is_empty(),
        "{:?}",
        fake.machine_names()
    );
    assert!(fake.calls_matching("RenameVm").is_empty());
}

#[tokio::test]
async fn a_kept_machines_work_is_saved_for_another_member_then_it_sleeps_again() {
    let (hub, fake, _dir, _agent) = left_with(MachineEnd::Keep(WEEK)).await;
    let kept = kept_name(&fake);
    let saved = Saved {
        sha: "b".repeat(40),
        branch: "aura/x-ab12".into(),
        ..Saved::default()
    };
    let line = Report::Saved(saved.clone()).line();
    let ran = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&ran);
    fake.on_exec(Arc::new(move |_, command, _| {
        seen.lock().push(command.to_string());
        crate::ExecOutput {
            exit_code: 0,
            stdout: line.as_bytes().to_vec(),
            stderr: Vec::new(),
        }
    }));
    let into = AgentId::generate();
    let before = fake.calls().len();

    let elsewhere = tempfile::tempdir().expect("tempdir");
    let got = hub
        .checkpoint_kept(&KeptCheckpoint {
            machine: &kept,
            into,
            project_dir: elsewhere.path(),
            max_mb: 100,
            timeout: Duration::from_secs(5),
        })
        .await
        .expect("saved");

    assert_eq!(got, saved);
    let command = ran.lock().first().cloned().unwrap_or_default();
    assert!(
        command.contains(&format!("--member {}", into.to_hex())),
        "{command}"
    );
    let after: Vec<String> = fake.calls()[before..].to_vec();
    let wake = after.iter().position(|c| *c == format!("Wake({kept})"));
    let sleep = after
        .iter()
        .position(|c| *c == format!("Hibernate({kept})"));
    assert!(wake.is_some() && sleep > wake, "{after:?}");
}

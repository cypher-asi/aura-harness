#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::fake::FakeProvider;

fn plan(enabled: bool) -> RunnerPlan {
    RunnerPlan {
        config: QueueRunnerConfig {
            enabled,
            ..QueueRunnerConfig::default()
        },
        size: MachineSize::S8x32,
        install: "inst01".to_string(),
        repo: "cypher-asi/aura-harness".to_string(),
        origin: MachineOrigin::Fresh,
        secrets: Vec::new(),
        env: BTreeMap::new(),
    }
}

#[tokio::test]
async fn nothing_is_made_or_woken_while_the_runner_is_off() {
    let provider = FakeProvider::new();
    let done = ensure_runner(&provider, &plan(false)).await.unwrap();
    assert_eq!(done, Provisioned::Disabled);
    assert!(provider.calls().is_empty(), "{:?}", provider.calls());
}

#[tokio::test]
async fn turned_on_it_makes_one_labelled_machine_that_hibernates_when_idle() {
    let provider = FakeProvider::new();
    let plan = plan(true);
    let Provisioned::Created(machine) = ensure_runner(&provider, &plan).await.unwrap() else {
        panic!("a machine was made");
    };
    let name = runner_name(&plan.repo);
    assert_eq!(machine.name, name);
    let made = provider.machine(&name).unwrap();
    assert_eq!(made.labels.get(LABEL_ROLE).unwrap(), ROLE_QUEUE_RUNNER);
    assert_eq!(made.labels.get(LABEL_REPO).unwrap(), &repo_tag(&plan.repo));
    assert_eq!(made.vcpu, 8, "8x32 by default");
    assert_eq!(
        provider.calls_matching("SetAuto"),
        [
            format!("SetAutoHibernate({name}, 7200)"),
            format!("SetAutoSuspend({name}, 0)"),
        ]
    );
    assert_eq!(
        provider.calls_matching("SetIdleIgnoreOutbound"),
        [format!("SetIdleIgnoreOutbound({name}, true)")]
    );

    // Asked again, it finds the same machine.
    let again = ensure_runner(&provider, &plan).await.unwrap();
    assert!(matches!(again, Provisioned::Running(_)));
    assert_eq!(provider.machine_names(), std::slice::from_ref(&name));

    // Asleep, it is woken, not made again.
    provider.set_status(&name, MachineStatus::Hibernated);
    let woken = ensure_runner(&provider, &plan).await.unwrap();
    assert!(matches!(woken, Provisioned::Woken(_)));
    assert_eq!(
        provider.machine(&name).unwrap().status,
        MachineStatus::Running
    );
    assert_eq!(provider.calls_matching("Create(").len(), 1);
}

#[tokio::test]
async fn every_runner_start_turns_boxds_bot_check_off() {
    let provider = FakeProvider::new();
    let plan = plan(true);
    let name = runner_name(&plan.repo);
    ensure_runner(&provider, &plan).await.unwrap();
    ensure_runner(&provider, &plan).await.unwrap();
    provider.set_status(&name, MachineStatus::Hibernated);
    ensure_runner(&provider, &plan).await.unwrap();
    assert_eq!(
        provider.calls_matching("SetBotProtection"),
        vec![format!("SetBotProtection({name}, false)"); 3],
        "made, found running, then woken"
    );
}

#[tokio::test]
async fn an_always_awake_runner_turns_both_idle_clocks_off() {
    let provider = FakeProvider::new();
    let mut plan = plan(true);
    plan.config.idle = RunnerIdle::Awake;
    ensure_runner(&provider, &plan).await.unwrap();
    let name = runner_name(&plan.repo);
    assert_eq!(
        provider.calls_matching("SetAuto"),
        [
            format!("SetAutoHibernate({name}, 0)"),
            format!("SetAutoSuspend({name}, 0)"),
        ]
    );
}

/// A runner made before it had a token of its own listed only the
/// members' secret: found running or woken, it is given the land secret.
#[tokio::test]
async fn a_found_runner_gets_the_land_secret_attached() {
    let provider = FakeProvider::new();
    let (land, members) = ("AURA_GHQ_INST01_0A1B2C3D", "AURA_GH_INST01_0A1B2C3D");
    for name in [land, members] {
        let secret = crate::provider::HostSecret {
            name: name.to_string(),
            value: zeroize::Zeroizing::new("token".to_string()),
            domains: vec!["github.com".to_string()],
            replace_in: Vec::new(),
        };
        provider.set_secret(&secret).await.unwrap();
    }
    let mut old = plan(true);
    old.secrets = vec![members.to_string()];
    ensure_runner(&provider, &old).await.unwrap();
    let name = runner_name(&old.repo);
    assert_eq!(provider.machine_secrets(&name), [members]);

    let mut now = plan(true);
    now.secrets = vec![land.to_string(), members.to_string()];
    let found = ensure_runner(&provider, &now).await.unwrap();
    assert!(matches!(found, Provisioned::Running(_)));
    let listed = provider.machine_secrets(&name);
    assert!(listed.iter().any(|s| s == land), "{listed:?}");
    assert!(listed.iter().any(|s| s == members), "{listed:?}");

    provider.set_status(&name, MachineStatus::Hibernated);
    ensure_runner(&provider, &now).await.unwrap();
    assert_eq!(provider.calls_matching("AttachSecrets(").len(), 2);
}

#[test]
fn the_runner_spec_keeps_everything_on_the_machines_disk() {
    let spec = runner_spec("aura-queue-1234abcd", "cypher-asi/aura-harness");
    assert!(spec.repo.starts_with(RUNNER_HOME));
    assert!(spec.work.starts_with(RUNNER_HOME));
    assert_eq!(spec.owner, "runner:aura-queue-1234abcd");
}

#[test]
fn an_8x32_runner_costs_about_half_a_euro_an_hour_testing_and_little_asleep() {
    let cost = runner_cost(MachineSize::S8x32, &PriceRates::boxd_list());
    assert_eq!(cost.currency, "eur");
    assert!((0.45..0.55).contains(&cost.busy), "{cost:?}");
    assert!((0.03..0.06).contains(&cost.idle_awake), "{cost:?}");
    assert!(cost.asleep < 0.006, "{cost:?}");
    assert!((20.0..45.0).contains(&cost.idle_month), "{cost:?}");
    assert!(cost.asleep_month < 5.0, "{cost:?}");
}

#[test]
fn the_runner_takes_the_largest_size_the_quota_allows_unless_named() {
    let offer = crate::sizes::SizeOffer::up_to(MachineSize::S32x128, &[]);
    let mut config = QueueRunnerConfig::default();
    assert_eq!(choose_size(&offer, &config), MachineSize::S32x128);
    config.size = Some(MachineSize::S16x64);
    assert_eq!(choose_size(&offer, &config), MachineSize::S16x64);
}

#[tokio::test]
async fn the_runner_is_sized_under_the_ceiling_boxd_gives_the_org() {
    let fake = FakeProvider::new();
    assert_eq!(size_offer(&fake).await.largest(), MachineSize::S8x32);

    fake.set_offer(crate::sizes::SizeOffer::up_to(MachineSize::S32x128, &[]));
    let offer = size_offer(&fake).await;

    assert_eq!(
        choose_size(&offer, &QueueRunnerConfig::default()),
        MachineSize::S32x128
    );
}

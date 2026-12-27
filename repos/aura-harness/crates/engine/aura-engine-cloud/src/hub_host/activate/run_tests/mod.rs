//! `activate` against the fake boxd: the happy path and re-runs here,
//! failed steps in `failures.rs`, the hub's key in `keys.rs`, the review
//! before anything is made in `review.rs`.

mod failures;
mod keys;
mod review;

use std::sync::Arc;

use aura_config::MachineSize;
use parking_lot::Mutex;

use super::*;
use crate::api_keys::ApiKeyKind;
use crate::build_cache::CachedBuild;
use crate::fake::FakeProvider;
use crate::fleet::INSTALL_BINARY;
use crate::hub_host::activate::{
    hub_granted_script, hub_key_name, hub_key_script, hub_machine_file_script,
    installed_build_script, ConfirmExposure, Exposure, HubGrant, HubRegistration,
    HUB_KEY_LIFETIME_SECS,
};
use crate::hub_host::{hub_checks_script, hub_key_file_script, install_hub_unit_script, HUB_USER};
use crate::names::{LABEL_INSTALL, LABEL_ROLE, ROLE_HUB};
use crate::provider::{ExecOutput, MachineOrigin, MachineStatus, NewMachine};

const INSTALL: &str = "inst-1";
const HUB1: &str = "aura-hub-inst-1";
const HOLDER: &str = "aura-builds-inst1-aura";
const BUILD: &str = "0123456789abcdef";
const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const CAPABILITY: &str = "cap-0123456789";
const JWK: &str = r#"{"jwk":{"kty":"OKP","crv":"Ed25519","x":"abc"},"jkt":"t"}"#;
const GOOD_EXEC: &str = "{ path=/usr/local/bin/aura ; argv[]=/usr/local/bin/aura hub serve \
                         --cloud --dir /var/lib/aura-hub ; ignore_errors=no }";
const RESTART: &str = "sudo -n systemctl --quiet enable aura-hub.service &&
sudo -n systemctl restart aura-hub.service &&
systemctl is-active --quiet aura-hub.service";

/// How the fake hub machine answers.
#[derive(Debug, Clone)]
struct Answers {
    /// Whether the installed build's sha256 is the adopted one's.
    installed: bool,
    fetch_exit: i32,
    unit_exit: i32,
    checks: String,
    restart_exit: i32,
}

impl Default for Answers {
    fn default() -> Self {
        Self {
            installed: false,
            fetch_exit: 0,
            unit_exit: 0,
            checks: checks_report(GOOD_EXEC, "none", "zid-gate"),
            restart_exit: 0,
        }
    }
}

fn checks_report(exec_start: &str, sudo: &str, features: &str) -> String {
    format!("exec_start={exec_start}\nuser={HUB_USER}\nsudo={sudo}\nfeatures={features}\n")
}

/// aura-api's hub routes, in memory.
#[derive(Default)]
struct FakeGrants {
    registered: Mutex<Vec<HubRegistration>>,
    granted: Mutex<Vec<(String, String)>>,
    refuse_grant: Mutex<bool>,
}

#[async_trait::async_trait]
impl HubGrants for FakeGrants {
    async fn hub_id(&self, hub: &HubRegistration) -> Result<String, String> {
        self.registered.lock().push(hub.clone());
        Ok(format!("hub-of-{}", hub.machine))
    }

    async fn grant(&self, hub_id: &str, public_key: &str) -> Result<HubGrant, String> {
        if *self.refuse_grant.lock() {
            return Err("FRESH_SIGN_IN_REQUIRED: sign in again".into());
        }
        self.granted
            .lock()
            .push((hub_id.to_string(), public_key.to_string()));
        Ok(HubGrant {
            hub_id: hub_id.to_string(),
            user: "zid-user-1".into(),
            api: "https://api.aura.test".into(),
        })
    }
}

/// The user at the review: what they were shown, and their answer.
#[derive(Default)]
struct Confirmer {
    shown: Mutex<Vec<Exposure>>,
    /// Why the user declines; `None`, they confirm.
    declines: Mutex<Option<String>>,
}

#[async_trait::async_trait]
impl ConfirmExposure for Confirmer {
    async fn confirm(&self, exposure: &Exposure) -> Result<(), String> {
        self.shown.lock().push(exposure.clone());
        self.declines.lock().clone().map_or(Ok(()), Err)
    }
}

/// `(machine, command, stdin)` of each `Exec` answered.
type Seen = Arc<Mutex<Vec<(String, String, Option<Vec<u8>>)>>>;

/// The fake boxd, the hub machine's answers, aura-api, and what was run.
struct Harness {
    fake: FakeProvider,
    answers: Arc<Mutex<Answers>>,
    /// `(machine, command, stdin)` of every `Exec` the handler answered.
    seen: Seen,
    grants: FakeGrants,
    confirmer: Confirmer,
    steps: Mutex<Vec<ActivationStep>>,
}

impl Harness {
    async fn new() -> Self {
        let fake = FakeProvider::new();
        fake.create(&NewMachine::named(HOLDER), &MachineOrigin::Fresh)
            .await
            .expect("the build provider");
        let harness = Self {
            fake,
            answers: Arc::new(Mutex::new(Answers::default())),
            seen: Arc::new(Mutex::new(Vec::new())),
            grants: FakeGrants::default(),
            confirmer: Confirmer::default(),
            steps: Mutex::new(Vec::new()),
        };
        harness.answer();
        harness
    }

    fn answer(&self) {
        let answers = Arc::clone(&self.answers);
        let seen = Arc::clone(&self.seen);
        self.fake.on_exec(Arc::new(move |machine, command, stdin| {
            seen.lock().push((
                machine.to_string(),
                command.to_string(),
                stdin.map(<[u8]>::to_vec),
            ));
            hub_machine_answers(&mut answers.lock(), command)
        }));
    }

    async fn run(&self, key: HubKey<'_>) -> Result<Activated, ActivationError> {
        self.steps.lock().clear();
        let on_step = |step| self.steps.lock().push(step);
        activate(Activation {
            device: &self.fake,
            roster: &self.fake,
            confirm: &self.confirmer,
            plan: plan(),
            build: build(),
            key,
            reach: &self.fake,
            grants: &self.grants,
            on_step: &on_step,
        })
        .await
    }

    async fn run_minting(&self) -> Result<Activated, ActivationError> {
        self.run(HubKey::Mint {
            keys: &self.fake,
            org: String::new(),
        })
        .await
    }

    /// The commands run on the hub's machine, with their stdin.
    fn on_hub(&self) -> Vec<(String, Option<Vec<u8>>)> {
        self.seen
            .lock()
            .iter()
            .filter(|(machine, _, _)| machine == HUB1)
            .map(|(_, command, stdin)| (command.clone(), stdin.clone()))
            .collect()
    }

    fn ran(&self, command: &str) -> bool {
        self.on_hub().iter().any(|(ran, _)| ran == command)
    }

    fn ran_fetch(&self) -> bool {
        self.on_hub().iter().any(|(ran, _)| ran.contains("curl"))
    }
}

fn hub_machine_answers(answers: &mut Answers, command: &str) -> ExecOutput {
    let exit = |code: i32| ExecOutput {
        exit_code: code,
        ..ExecOutput::default()
    };
    let says = |text: &str| ExecOutput {
        stdout: text.as_bytes().to_vec(),
        ..ExecOutput::default()
    };
    if Some(command) == installed_build_script(SHA).as_deref() {
        return exit(i32::from(!answers.installed));
    }
    if command.contains("curl") {
        return exit(answers.fetch_exit);
    }
    if command == INSTALL_BINARY {
        answers.installed = true;
    } else if command == install_hub_unit_script() {
        return exit(answers.unit_exit);
    } else if command == hub_checks_script() {
        return says(&answers.checks);
    } else if command == hub_key_script() {
        return says(JWK);
    } else if command == RESTART {
        return exit(answers.restart_exit);
    }
    ExecOutput::default()
}

fn plan() -> HubActivation {
    HubActivation {
        install_id: INSTALL.into(),
        machine: HUB1.into(),
        origin: MachineOrigin::Fresh,
        size: MachineSize::S2x8,
    }
}

fn build() -> CachedBuild {
    CachedBuild {
        build: BUILD.into(),
        commit: "c0ffee".into(),
        sha256: SHA.into(),
        runner: HOLDER.into(),
        capability: CAPABILITY.into(),
        source: Some("provider".into()),
    }
}

/// The raw value of the hub's key, as handed over.
fn handed_over(harness: &Harness) -> Option<String> {
    harness
        .on_hub()
        .into_iter()
        .find(|(command, _)| *command == hub_key_file_script())
        .and_then(|(_, stdin)| stdin)
        .map(|bytes| String::from_utf8(bytes).expect("utf-8"))
}

/// The hub's machine is private, isolated and labelled as the install's
/// hub.
fn assert_private_hub(harness: &Harness) {
    let info = harness.fake.machine(HUB1).expect("made");
    assert!(info.isolated && !info.shared, "{info:?}");
    assert_eq!(
        info.labels.get(LABEL_ROLE).map(String::as_str),
        Some(ROLE_HUB)
    );
    assert_eq!(
        info.labels.get(LABEL_INSTALL).map(String::as_str),
        Some(INSTALL)
    );
}

#[tokio::test]
async fn a_first_run_makes_the_hub_and_runs_every_step_in_order() {
    let harness = Harness::new().await;
    let done = harness.run_minting().await.expect("activated");
    assert_eq!(
        *harness.steps.lock(),
        [
            ActivationStep::Review,
            ActivationStep::Machine,
            ActivationStep::Build,
            ActivationStep::Unit,
            ActivationStep::Checks,
            ActivationStep::Key,
            ActivationStep::Fence,
            ActivationStep::HandOver,
            ActivationStep::Grant,
            ActivationStep::Start,
        ]
    );
    assert!(done.created && done.build_installed, "{done:?}");
    assert_eq!(done.machine, HUB1);
    assert_eq!(done.hub_id, format!("hub-of-{HUB1}"));
    assert!(done.warnings.is_empty(), "{:?}", done.warnings);
    assert!(
        harness.confirmer.shown.lock().is_empty(),
        "nothing to name, nothing asked"
    );
    assert_private_hub(&harness);
    let commands: Vec<String> = harness.on_hub().into_iter().map(|(c, _)| c).collect();
    let granted = hub_granted_script(&HubGrant {
        hub_id: done.hub_id.clone(),
        user: "zid-user-1".into(),
        api: "https://api.aura.test".into(),
    })
    .expect("plain");
    let order = [
        installed_build_script(SHA).expect("sha"),
        INSTALL_BINARY.to_string(),
        install_hub_unit_script(),
        hub_checks_script(),
        hub_key_file_script(),
        hub_machine_file_script(),
        hub_key_script(),
        granted,
        RESTART.to_string(),
    ];
    let positions: Vec<usize> = order
        .iter()
        .map(|want| commands.iter().position(|c| c == want).expect(want))
        .collect();
    assert!(positions.windows(2).all(|w| w[0] < w[1]), "{commands:#?}");
}

#[tokio::test]
async fn the_build_is_fetched_by_the_hub_and_secrets_go_only_on_stdin() {
    let harness = Harness::new().await;
    harness.run_minting().await.expect("activated");
    let (fetch, stdin) = harness
        .on_hub()
        .into_iter()
        .find(|(command, _)| command.contains("curl"))
        .expect("fetched");
    assert!(fetch.contains(&format!(
        "https://{HOLDER}.boxd.sh/v1/builds/{BUILD}/packed"
    )));
    assert_eq!(
        stdin.as_deref(),
        Some(format!("Authorization: Bearer {CAPABILITY}\n").as_bytes())
    );
    assert!(harness
        .fake
        .calls_matching(&format!("Upload({HUB1}"))
        .is_empty());
    let keys = harness.fake.api_keys();
    let [(_, name, kind, lifetime)] = keys.as_slice() else {
        panic!("one key: {keys:?}");
    };
    assert_eq!(
        (name.as_str(), *kind, *lifetime),
        (
            hub_key_name(INSTALL).as_str(),
            ApiKeyKind::Org,
            HUB_KEY_LIFETIME_SECS
        )
    );
    let key = handed_over(&harness).expect("handed over");
    for call in harness.fake.calls() {
        assert!(!call.contains(&key) && !call.contains(CAPABILITY), "{call}");
    }
    let registered = harness.grants.registered.lock().clone();
    assert_eq!(registered.len(), 1);
    assert_eq!(registered[0].machine, HUB1);
    assert_eq!(registered[0].domain, format!("{HUB1}.boxd.sh"));
    assert_eq!(harness.grants.granted.lock()[0].1, JWK);
}

#[tokio::test]
async fn a_second_run_keeps_the_machine_and_build_and_rotates_the_key() {
    let harness = Harness::new().await;
    harness
        .fake
        .add_api_key(&hub_key_name(INSTALL), ApiKeyKind::Org, false);
    let first = harness.run_minting().await.expect("first");
    let first_key = handed_over(&harness).expect("first key");
    harness.seen.lock().clear();
    let second = harness.run_minting().await.expect("second");
    assert!(!second.created && !second.build_installed, "{second:?}");
    assert_eq!(
        harness.fake.calls_matching(&format!("Create({HUB1}")).len(),
        1
    );
    assert!(!harness.ran_fetch() && !harness.ran(INSTALL_BINARY));
    assert!(harness.ran(&install_hub_unit_script()) && harness.ran(RESTART));
    let second_key = handed_over(&harness).expect("second key");
    assert_ne!(first_key, second_key);
    let KeyHandedOver::Minted { replaced, id, .. } = &second.key else {
        panic!("minted: {second:?}");
    };
    assert_eq!(*replaced, 1);
    let left: Vec<String> = harness.fake.api_keys().into_iter().map(|k| k.0).collect();
    assert_eq!(left.len(), 2, "the new key and another member's: {left:?}");
    assert!(left.contains(id));
    assert_eq!(first.hub_id, second.hub_id);
}

#[tokio::test]
async fn a_sleeping_hub_machine_is_woken_not_replaced() {
    let harness = Harness::new().await;
    harness.run_minting().await.expect("first");
    harness.fake.set_status(HUB1, MachineStatus::Hibernated);
    harness.run_minting().await.expect("second");
    assert_eq!(
        harness.fake.calls_matching(&format!("Wake({HUB1})")).len(),
        1
    );
    assert_eq!(harness.fake.machine_names().len(), 2);
}

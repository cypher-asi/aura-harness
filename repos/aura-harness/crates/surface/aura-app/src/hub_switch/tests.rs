//! The switch's hub against the fake boxd: a first activation, a hub
//! already running, an offer declined or outgrown, boxd failing, and a
//! flip back touching nothing on the hub's machine.

use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use aura_engine_cloud::build_cache::{sidecar_path, CachedBuild};
use aura_engine_cloud::hub_host::activate::{
    hub_key_script, installed_build_script, ActivationError, HubGrant, HubGrants, HubRegistration,
};
use aura_engine_cloud::hub_host::{hub_checks_script, HUB_USER};
use aura_engine_cloud::names::{LABEL_ROLE, ROLE_HUB};
use aura_engine_cloud::provider::{ExecOutput, MachineOrigin, NewMachine, VmProvider};
use aura_engine_cloud::snapshots::cloud_binary_path;
use aura_engine_cloud::FakeProvider;
use parking_lot::Mutex;

use super::*;

const INSTALL: &str = "inst-1";
const HUB1: &str = "aura-hub-inst-1";
const HOLDER: &str = "aura-builds-inst1-aura";
const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const JWK: &str = r#"{"jwk":{"kty":"OKP","crv":"Ed25519","x":"abc"},"jkt":"t"}"#;
const EXEC_START: &str = "{ path=/usr/local/bin/aura ; argv[]=/usr/local/bin/aura hub serve \
                          --cloud --dir /var/lib/aura-hub ; ignore_errors=no }";

/// aura-api's `hubs` row and grant routes, in memory.
#[derive(Default)]
pub(crate) struct Api {
    pub(crate) row: Mutex<Option<HubRow>>,
    down: Mutex<bool>,
    pub(crate) granted: Mutex<Vec<String>>,
}

#[async_trait]
impl HubAccount for Api {
    async fn current_hub(&self) -> Result<Option<HubRow>, String> {
        if *self.down.lock() {
            return Err("aura-api is unreachable".into());
        }
        Ok(self.row.lock().clone())
    }
}

#[async_trait]
impl HubGrants for Api {
    async fn hub_id(&self, hub: &HubRegistration) -> Result<String, String> {
        let row = HubRow {
            hub_id: format!("hub-of-{}", hub.machine),
            state: "activating".into(),
            machine: Some(hub.machine.clone()),
        };
        *self.row.lock() = Some(row.clone());
        Ok(row.hub_id)
    }

    async fn grant(&self, hub_id: &str, _public_key: &str) -> Result<HubGrant, String> {
        self.granted.lock().push(hub_id.to_string());
        Ok(HubGrant {
            hub_id: hub_id.to_string(),
            user: "zid-user-1".into(),
            api: "https://api.aura.test".into(),
        })
    }
}

/// The fake boxd answering as a good hub machine, aura-api, and this
/// install's cloud folder with its id and adopted build.
pub(crate) struct Rig {
    pub(crate) fake: FakeProvider,
    /// boxd calls made setting up the rig, before the test's
    set_up: usize,
    pub(crate) api: Arc<Api>,
    pub(crate) switch: HubSwitch,
    _home: tempfile::TempDir,
}

impl Rig {
    pub(crate) async fn new() -> Self {
        let fake = FakeProvider::new();
        fake.create(&NewMachine::named(HOLDER), &MachineOrigin::Fresh)
            .await
            .expect("the build provider");
        fake.on_exec(Arc::new(|_, command, _| hub_machine_answers(command)));
        let home = tempfile::tempdir().expect("home");
        write_install(home.path());
        let api = Arc::new(Api::default());
        let switch = HubSwitch {
            account: Arc::clone(&api) as Arc<dyn HubAccount>,
            grants: Arc::clone(&api) as Arc<dyn HubGrants>,
            device: DeviceBoxd::of(Arc::new(fake.clone()), ""),
            cloud_home: home.path().to_path_buf(),
        };
        Self {
            set_up: fake.calls().len(),
            fake,
            api,
            switch,
            _home: home,
        }
    }

    async fn make(&self, shown: &Exposure) -> Result<Made, ActivateError> {
        self.switch.make(shown, &|_| {}).await
    }

    /// What the test asked of boxd.
    fn calls(&self) -> Vec<String> {
        self.fake.calls().split_off(self.set_up)
    }

    /// What the test asked of boxd that makes or changes something.
    pub(crate) fn writes(&self) -> Vec<String> {
        self.calls()
            .into_iter()
            .filter(|call| {
                [
                    "Create",
                    "Exec",
                    "Upload",
                    "CreateApiKey",
                    "Destroy",
                    "Wake",
                ]
                .iter()
                .any(|op| call.starts_with(op))
            })
            .collect()
    }
}

fn write_install(home: &Path) {
    std::fs::write(
        home.join("placements.json"),
        format!(r#"{{"install":"{INSTALL}"}}"#),
    )
    .expect("placements");
    let build = CachedBuild {
        build: "0123456789abcdef".into(),
        commit: "c0ffee".into(),
        sha256: SHA.into(),
        runner: HOLDER.into(),
        capability: "cap-0123456789".into(),
        source: Some("provider".into()),
    };
    let sidecar = sidecar_path(&cloud_binary_path(home));
    std::fs::create_dir_all(sidecar.parent().expect("folder")).expect("folder");
    std::fs::write(sidecar, serde_json::to_vec(&build).expect("json")).expect("sidecar");
}

fn hub_machine_answers(command: &str) -> ExecOutput {
    let says = |text: String| ExecOutput {
        stdout: text.into_bytes(),
        ..ExecOutput::default()
    };
    if Some(command) == installed_build_script(SHA).as_deref() {
        return ExecOutput {
            exit_code: 1,
            ..ExecOutput::default()
        };
    }
    if command == hub_checks_script() {
        return says(format!(
            "exec_start={EXEC_START}\nuser={HUB_USER}\nsudo=none\nfeatures=zid-gate\n"
        ));
    }
    if command == hub_key_script() {
        return says(JWK.to_string());
    }
    ExecOutput::default()
}

pub(crate) fn running_row() -> HubRow {
    HubRow {
        hub_id: "h1".into(),
        state: "active".into(),
        machine: Some(HUB1.into()),
    }
}

/// The offer `check` makes; panics on a running hub.
async fn offer(rig: &Rig) -> Exposure {
    match rig.switch.check().await.expect("checked") {
        HubCheck::Offer(exposure) => exposure,
        HubCheck::Running(row) => panic!("no hub runs yet: {row:?}"),
    }
}

#[tokio::test]
async fn a_first_flip_offers_and_makes_nothing_then_a_second_makes_the_hub() {
    let rig = Rig::new().await;
    rig.fake.add_member("u-2", "Grace", "member");

    let shown = offer(&rig).await;
    assert_eq!(shown.members.len(), 1, "{shown:?}");
    assert!(rig.writes().is_empty(), "{:?}", rig.writes());
    assert!(rig.fake.machine(HUB1).is_none());
    let text = offer_text(&shown);
    assert!(
        text.contains("Grace (member)") && text.contains(HUB_COST),
        "{text}"
    );

    let Made::Activated(done) = rig.make(&shown).await.expect("made") else {
        panic!("activated");
    };
    assert!(done.created && done.machine == HUB1, "{done:?}");
    let hub = rig.fake.machine(HUB1).expect("made");
    assert!(hub.isolated && !hub.shared, "{hub:?}");
    assert_eq!(
        hub.labels.get(LABEL_ROLE).map(String::as_str),
        Some(ROLE_HUB)
    );
    assert_eq!(*rig.api.granted.lock(), [format!("hub-of-{HUB1}")]);
    assert_eq!(rig.fake.api_keys().len(), 1, "the hub's own key, minted");
    assert!(made_text(&Made::Activated(done)).contains(HUB1));
}

#[tokio::test]
async fn an_offer_naming_nobody_still_asks_before_anything_is_made() {
    let rig = Rig::new().await;
    let shown = offer(&rig).await;
    assert!(shown.is_empty());
    assert!(offer_text(&shown).contains("Nobody else in your boxd org"));
    assert!(rig.writes().is_empty());
}

#[tokio::test]
async fn a_running_hub_is_left_alone_by_both_flips() {
    let rig = Rig::new().await;
    *rig.api.row.lock() = Some(running_row());

    assert_eq!(
        rig.switch.check().await.expect("checked"),
        HubCheck::Running(running_row())
    );
    assert_eq!(
        rig.make(&Exposure::default()).await.expect("made"),
        Made::Running(running_row())
    );
    assert!(rig.calls().is_empty(), "{:?}", rig.calls());
    assert!(rig.api.granted.lock().is_empty());
}

#[tokio::test]
async fn a_hub_still_activating_is_offered_again_and_finished() {
    let rig = Rig::new().await;
    *rig.api.row.lock() = Some(HubRow {
        state: "activating".into(),
        ..running_row()
    });
    let shown = offer(&rig).await;
    assert!(matches!(
        rig.make(&shown).await.expect("finished"),
        Made::Activated(_)
    ));
}

#[tokio::test]
async fn boxd_naming_more_than_was_shown_stops_before_anything_is_made() {
    let rig = Rig::new().await;
    let shown = offer(&rig).await;
    rig.fake.add_member("u-3", "Mallory", "admin");

    let err = rig.make(&shown).await.expect_err("declined");
    let ActivateError::Step(ActivationError::NotConfirmed { reason }) = &err else {
        panic!("not confirmed: {err}");
    };
    assert!(
        reason.contains(NEW_SINCE_SHOWN) && reason.contains("Mallory"),
        "{reason}"
    );
    assert!(rig.writes().is_empty(), "{:?}", rig.writes());
    assert!(rig.api.granted.lock().is_empty());
}

#[tokio::test]
async fn boxd_refusing_the_survey_says_why_and_offers_nothing() {
    let rig = Rig::new().await;
    rig.fake.refuse("GetOrgMembers");
    let err = rig.switch.check().await.expect_err("refused");
    assert!(err.to_string().contains("GetOrgMembers"), "{err}");
    assert!(rig.writes().is_empty());
}

#[tokio::test]
async fn boxd_refusing_the_machine_stops_the_run_before_any_key_or_grant() {
    let rig = Rig::new().await;
    let shown = offer(&rig).await;
    // The org is full: boxd refuses the hub's machine.
    rig.fake.set_machine_limit(1);
    let err = rig.make(&shown).await.expect_err("refused");
    assert!(err.to_string().contains(HUB1), "{err}");
    assert!(rig.fake.api_keys().is_empty());
    assert!(rig.api.granted.lock().is_empty());
}

#[tokio::test]
async fn aura_api_down_says_so_and_touches_nothing() {
    let rig = Rig::new().await;
    *rig.api.down.lock() = true;
    let err = rig.switch.check().await.expect_err("down");
    assert!(
        matches!(&err, ActivateError::Account(why) if why.contains("unreachable")),
        "{err}"
    );
    assert!(rig.calls().is_empty());
}

#[tokio::test]
async fn without_an_adopted_build_the_run_says_how_to_get_one() {
    let rig = Rig::new().await;
    let shown = offer(&rig).await;
    std::fs::remove_file(sidecar_path(&cloud_binary_path(&rig.switch.cloud_home)))
        .expect("removed");
    let err = rig.make(&shown).await.expect_err("no build");
    assert!(matches!(err, ActivateError::NoBuild { .. }), "{err}");
    assert!(rig.writes().is_empty());
}

#[tokio::test]
async fn after_the_hub_is_made_a_flip_back_and_forth_never_touches_its_machine() {
    let rig = Rig::new().await;
    let shown = offer(&rig).await;
    rig.make(&shown).await.expect("made");
    // The hub said it is up.
    rig.api.row.lock().as_mut().expect("row").state = "active".into();
    let before = rig.calls().len();

    // Flipping back is a recall of the coordinator's own machine, which
    // the switch doesn't reach; flipping to the cloud again only reads.
    assert!(matches!(
        rig.switch.check().await.expect("checked"),
        HubCheck::Running(_)
    ));
    assert_eq!(rig.calls().len(), before, "{:?}", rig.calls());
    assert!(rig.fake.machine(HUB1).is_some(), "the hub stays");
    assert!(!rig.calls().iter().any(|call| call.contains("Destroy")));
}

use super::*;
use std::sync::Mutex;

/// aura-api as a renewal sees it: the user's hub row and what extending
/// its grant answers; the extends asked for.
struct Fake {
    hub: Option<HubView>,
    extend: Result<GrantView, HubApiError>,
    extended: Mutex<Vec<String>>,
}

#[async_trait]
impl HubGrants for Fake {
    async fn hub(&self, _zid: &str) -> Result<Option<HubView>, HubApiError> {
        Ok(self.hub.clone())
    }

    async fn extend(&self, _zid: &str, hub_id: &str) -> Result<GrantView, HubApiError> {
        self.extended.lock().unwrap().push(hub_id.to_string());
        self.extend.clone()
    }
}

fn hub(state: &str, machine: Option<&str>) -> HubView {
    HubView {
        hub_id: "h1".into(),
        state: state.into(),
        domain: None,
        machine: machine.map(str::to_string),
    }
}

fn grant(scopes: &[&str]) -> GrantView {
    GrantView {
        hub_id: "h1".into(),
        user: "u".into(),
        jkt: "k".into(),
        scopes: scopes.iter().map(|s| s.to_string()).collect(),
        expires_at_ms: 99,
        revoked_at_ms: None,
    }
}

fn refused(status: u16, code: &str) -> HubApiError {
    HubApiError::Refused {
        status,
        code: code.into(),
        message: "no".into(),
        detail: serde_json::Value::Null,
    }
}

fn fake(hub: Option<HubView>, extend: Result<GrantView, HubApiError>) -> Fake {
    Fake {
        hub,
        extend,
        extended: Mutex::default(),
    }
}

#[tokio::test]
async fn a_running_cloud_hubs_grant_is_extended_and_gets_github() {
    let api = fake(
        Some(hub("active", Some("aura-hub-1"))),
        Ok(grant(&[
            "hub:self",
            "hub:records",
            "hub:gateway",
            GITHUB_SCOPE,
        ])),
    );
    let renewed = renew(&api, "zid").await;
    assert_eq!(
        renewed,
        Ok(Renewed {
            hub_id: "h1".into(),
            github: true,
            expires_at_ms: 99,
        })
    );
    assert_eq!(api.extended.lock().unwrap().as_slice(), ["h1"]);
    assert!(describe(&renewed).contains("GitHub tokens"));
}

#[tokio::test]
async fn an_aura_api_that_adds_no_scope_is_said_so() {
    let api = fake(Some(hub("active", Some("m"))), Ok(grant(&["hub:self"])));
    let renewed = renew(&api, "zid").await;
    assert!(matches!(renewed, Ok(Renewed { github: false, .. })));
    assert!(describe(&renewed).contains("didn't give it GitHub access"));
}

#[tokio::test]
async fn no_hub_a_local_hub_or_a_retired_one_has_nothing_to_renew() {
    for row in [
        None,
        Some(hub("active", None)),
        Some(hub("retired", Some("m"))),
    ] {
        let api = fake(row, Ok(grant(&[GITHUB_SCOPE])));
        assert_eq!(renew(&api, "zid").await, Err(RenewError::NoCloudHub));
        assert!(api.extended.lock().unwrap().is_empty(), "nothing asked");
    }
}

#[tokio::test]
async fn a_revoked_or_expired_grant_is_not_revived() {
    let api = fake(
        Some(hub("active", Some("m"))),
        Err(refused(409, "HUB_TAKEN")),
    );
    let renewed = renew(&api, "zid").await;
    assert_eq!(renewed, Err(RenewError::NotLive));
    assert!(describe(&renewed).contains("made again"));
    let mut revoked = grant(&[GITHUB_SCOPE]);
    revoked.revoked_at_ms = Some(1);
    let api = fake(Some(hub("active", Some("m"))), Ok(revoked));
    assert_eq!(renew(&api, "zid").await, Err(RenewError::NotLive));
}

#[tokio::test]
async fn aura_apis_other_trouble_is_named() {
    let api = fake(
        Some(hub("active", Some("m"))),
        Err(HubApiError::Transport("timed out".into())),
    );
    let renewed = renew(&api, "zid").await;
    assert!(matches!(&renewed, Err(RenewError::Api(why)) if why.contains("timed out")));
    let api = fake(
        Some(hub("active", Some("m"))),
        Err(refused(404, "NOT_FOUND")),
    );
    assert_eq!(renew(&api, "zid").await, Err(RenewError::NoCloudHub));
}

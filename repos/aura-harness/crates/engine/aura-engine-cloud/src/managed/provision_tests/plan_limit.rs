//! A new machine's readiness task refused for a usage limit: the plan
//! account its launch was given is passed over for the next launch.

use super::*;
use crate::plans::PlanChoice;
use crate::BootReporter;
use aura_core_auth::PlanAccount;

/// The limits a machine met, as the app's usage book would be told.
#[derive(Default)]
struct Noted(parking_lot::Mutex<Vec<(String, u64)>>);

impl PlanChoice for Noted {
    fn rank(&self, accounts: Vec<PlanAccount>, _model: &str) -> Vec<PlanAccount> {
        accounts
    }

    fn limited_until(&self, _account: &str, _model: &str) -> Option<u64> {
        None
    }

    fn limited(&self, account: &str, until: u64) {
        self.0.lock().push((account.to_owned(), until));
    }
}

/// Provision the fixture's agent on a node whose readiness run ends as
/// `status`, its launch having been handed `account`; what was noted.
async fn provision(status: &'static str) -> (CloudError, Vec<(String, u64)>) {
    let release = Arc::new(tokio::sync::Notify::new());
    release.notify_one();
    let (node, _trace) = probe_stub(status, Arc::default(), release);
    let noted = Arc::new(Noted::default());
    let choice = noted.clone();
    let (tx, calls) = mpsc::unbounded_channel();
    let app = node.route(
        "/v1/cloud/{service}",
        post(move |Json(body): Json<Value>| async move {
            Json(match body["action"].as_str() {
                Some("select") => super::super::tests::selection(),
                Some("bootstrap") => receipt(),
                Some("cancel") => {
                    tx.send(body.clone()).unwrap();
                    json!({"machines": []})
                }
                other => panic!("unexpected fleet action: {other:?}"),
            })
        }),
    );
    let mut f = serve_prepared(app, calls, "fleet-token", move |provider| {
        provider.set_plan_choice(choice);
        provider.hand(&request().agent, "account-a");
    })
    .await;
    let error = f
        .fleet
        .provision_reported(request(), &BootReporter::none())
        .await
        .unwrap_err();
    // The machine is given up as for any failed readiness.
    let cancelled = tokio::time::timeout(Duration::from_secs(5), f.calls.recv()).await;
    assert_eq!(cancelled.unwrap().unwrap()["action"], "cancel");
    let noted = noted.0.lock().clone();
    (error, noted)
}

#[tokio::test]
async fn a_usage_limit_at_readiness_passes_the_handed_account_over() {
    let before = aura_core_types::time::now_ms() / 1000;
    let (error, noted) = provision("limit").await;
    assert!(
        error.to_string().ends_with("model usage limit reached"),
        "{error}"
    );
    let [(account, until)] = noted.as_slice() else {
        panic!("one limit noted: {noted:?}");
    };
    assert_eq!(account, "account-a");
    // Past the half hour after which the held member is tried again.
    assert!(*until >= before + 60 * 60, "{until} from {before}");
}

#[tokio::test]
async fn another_readiness_failure_says_nothing_of_the_account() {
    let (error, noted) = provision("failure").await;
    assert!(
        error.to_string().ends_with("model access denied"),
        "{error}"
    );
    assert!(noted.is_empty(), "{noted:?}");
}

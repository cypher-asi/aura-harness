//! The wait for a machine's own setup, shown in the placement's console.
//!
//! Once the hub seeded a managed machine's workspace, the machine's node
//! runs the project's setup script ([`crate::workspace_setup`]). The
//! placement waits here for it to end, within the file sync stage, so
//! the agent's first command finds the tools the script installs.
//!
//! # Invariants
//!
//! - Nothing here fails a placement: a setup that failed, a node that
//!   can't be asked and a wait that ran out are shown and the placement
//!   goes on.
//! - A node from before the route (`404`) and a project without the
//!   script are not waited on and show nothing.
//! - The wait ends after [`SETUP_WAIT`]; a setup still running then
//!   goes on by itself on the machine.

use std::time::Duration;

use reqwest::StatusCode;
use tokio::time::Instant;

use super::{BootReporter, BootStage};
use crate::hub::node_client::NodeClient;
use crate::workspace_setup::{SetupState, WorkspaceSetup, SETUP_PATH, SETUP_SCRIPT};

/// The stage the wait shows in.
const STAGE: BootStage = BootStage::SyncFiles;
/// Longest a placement waits for the machine's setup.
#[cfg(not(test))]
const SETUP_WAIT: Duration = Duration::from_secs(10 * 60);
#[cfg(test)]
const SETUP_WAIT: Duration = Duration::from_millis(400);
/// How often the node is asked while its setup runs.
#[cfg(not(test))]
const SETUP_POLL: Duration = Duration::from_secs(3);
#[cfg(test)]
const SETUP_POLL: Duration = Duration::from_millis(20);
/// Longest one ask may take.
const ASK_TIMEOUT: Duration = Duration::from_secs(15);
/// Asks in a row that may fail before the wait gives up.
const FAILED_ASKS: u32 = 3;

/// What a node said of its setup.
enum Asked {
    Setup(WorkspaceSetup),
    /// A node from before the route
    NoRoute,
    /// It could not be asked: why
    Failed(String),
}

async fn ask(node: &NodeClient) -> Asked {
    let request = node
        .authed(reqwest::Method::GET, SETUP_PATH)
        .timeout(ASK_TIMEOUT);
    let response = match request.send().await {
        Ok(response) => response,
        Err(err) => return Asked::Failed(err.without_url().to_string()),
    };
    match response.status() {
        StatusCode::OK => match response.json().await {
            Ok(setup) => Asked::Setup(setup),
            Err(_) => Asked::Failed("an answer this app can't read".to_string()),
        },
        StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => Asked::NoRoute,
        status => Asked::Failed(format!("status {status}")),
    }
}

/// Ask `node` until its setup is no longer running, [`SETUP_WAIT`] is
/// over (the setup is then still `Running`), or it can't be asked
/// (`None`).
async fn watch(node: &NodeClient, mut asked: Asked) -> Option<WorkspaceSetup> {
    let deadline = Instant::now() + SETUP_WAIT;
    let mut failed = 0;
    let mut last = None;
    loop {
        match asked {
            Asked::Setup(setup) if setup.state != SetupState::Running => return Some(setup),
            Asked::Setup(setup) => (failed, last) = (0, Some(setup)),
            Asked::NoRoute => return None,
            Asked::Failed(why) => {
                failed += 1;
                if failed >= FAILED_ASKS {
                    tracing::warn!(node = node.node(), %why, "could not ask the machine how its setup stands; not waiting for it");
                    return None;
                }
            }
        }
        if Instant::now() + SETUP_POLL > deadline {
            return last;
        }
        tokio::time::sleep(SETUP_POLL).await;
        asked = ask(node).await;
    }
}

/// Wait for the setup of the machine `node` runs on, showing the wait
/// and how it ended on `boot`.
pub(super) async fn await_setup(node: &NodeClient, boot: &BootReporter) {
    let first = ask(node).await;
    let ended = if matches!(&first, Asked::Setup(setup) if setup.state == SetupState::Running) {
        let what = format!("installing the project's build tools ({SETUP_SCRIPT})");
        boot.wait(STAGE, what, Some(SETUP_WAIT), watch(node, first))
            .await
    } else {
        watch(node, first).await
    };
    let Some(setup) = ended else { return };
    match setup.state {
        SetupState::None => {}
        SetupState::Done => boot.fact("build tools", format!("installed in {}s", setup.secs)),
        SetupState::Failed => {
            let why = setup.reason.as_deref().unwrap_or("it did not say why");
            let said = setup.log.lines().last().unwrap_or_default();
            tracing::warn!(node = node.node(), %why, %said, "the project's setup script failed on the machine");
            boot.fact("build tools", format!("not installed: {why}"));
            boot.log(
                STAGE,
                true,
                format!("{SETUP_SCRIPT} failed ({why}); the machine starts without the project's build tools. Its output ended: {said}"),
            );
        }
        SetupState::Running => {
            tracing::warn!(
                node = node.node(),
                "the project's setup script is still running; not waiting longer"
            );
            boot.fact("build tools", "still installing");
            boot.log(
                STAGE,
                true,
                format!(
                    "{SETUP_SCRIPT} is still running after {}s; it goes on by itself, and builds may fail until it ends",
                    SETUP_WAIT.as_secs()
                ),
            );
        }
    }
}

#[cfg(test)]
#[path = "setup_tests.rs"]
mod setup_tests;

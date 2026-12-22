//! What a refused model selection means: who stopped it, at which
//! operation, and what to do next.
//!
//! A selection passes the Aura API's own checks, several boxd calls and
//! two commands on the machine's node. Each can stop it, and each says so
//! in its own words: one shared sentence ("could not verify or renew the
//! selected plan") made a node too old for the update read as a plan
//! problem. Messages hold only fixed text, the machine's server-made name
//! and a command's exit status: never a plan, a token or command output.

use aura_launch::wire::{messages, Ident, LaunchFailure, Next, Party};

/// What a refusal says: who stopped the selection, what happened, and
/// what the user does next.
struct Said {
    party: Party,
    next: Next,
    message: String,
}

fn said(party: Party, next: Next, message: impl Into<String>) -> Said {
    Said {
        party,
        next,
        message: message.into(),
    }
}

/// The failure a model request refused at `stage` and `operation` stands
/// for; `None` for a stage that is not a model stage. `exit_code` is the
/// status of the command on the node, when one ran and failed.
pub(super) fn failure(
    stage: &str,
    operation: Option<&str>,
    exit_code: Option<i32>,
    vm: Option<&Ident>,
) -> Option<LaunchFailure> {
    let vm = vm.map_or_else(|| "this VM".to_owned(), |vm| format!("VM `{vm}`"));
    let said = match stage {
        "model_access" => said(
            Party::Api,
            Next::Retry,
            format!("The request does not match this member's reservation of {vm} (its member, generation or owner); nothing changed."),
        ),
        "model_readiness" => said(
            Party::Api,
            Next::Retry,
            format!("{vm} is not running, so no model can be selected on it; nothing changed."),
        ),
        "model_node" => said(
            Party::Node,
            Next::None,
            format!("The node on {vm} is a build from before model selection: its `aura node claim` has no `--model-only`. Nothing changed on the VM. This machine needs replacing: start this member on a new VM."),
        ),
        "model_gateway" => gateway(),
        "model_plan" => plan(operation, exit_code, &vm),
        _ => return None,
    };
    let mut failure = messages::model_access(false).by(said.party);
    failure.next = said.next;
    failure.message = said.message;
    Some(failure)
}

/// The Aura API could not sign a Gateway grant.
fn gateway() -> Said {
    said(
        Party::Api,
        Next::Retry,
        "The Aura API could not sign a Gateway grant: its signing key is not available.",
    )
}

/// A selection refused after the machine was found running.
fn plan(operation: Option<&str>, exit_code: Option<i32>, vm: &str) -> Said {
    let operation = operation.unwrap_or_default();
    node_command(operation, exit_code, vm)
        .or_else(|| boxd_call(operation, vm))
        .or_else(|| old_app(operation, vm))
        .unwrap_or_else(|| api_check(operation, vm))
}

/// A command on the machine's node that ran and failed, or answered
/// something else than asked.
fn node_command(operation: &str, exit_code: Option<i32>, vm: &str) -> Option<Said> {
    let status = exit_code.map_or_else(String::new, |code| format!(" with status {code}"));
    Some(match operation {
        "node_probe" if exit_code.is_some() => said(
            Party::Node,
            Next::ContactSupport,
            format!("The node's CLI on {vm} exited{status} when asked what `aura node claim` takes. Nothing changed."),
        ),
        "node_exit" => said(
            Party::Node,
            Next::Retry,
            format!("The node on {vm} refused the model update: its command exited{status}. Select the model again; if it repeats, the node needs a restart."),
        ),
        "node_ack" => said(
            Party::Node,
            Next::Retry,
            format!("The node on {vm} acknowledged a different model revision than the one sent. Select the model again."),
        ),
        _ => return None,
    })
}

/// A boxd call that failed.
fn boxd_call(operation: &str, vm: &str) -> Option<Said> {
    let message = match operation {
        "node_probe" => format!("boxd could not run a command on {vm} to ask its node what it supports. Nothing changed."),
        "stage_secret" => format!("boxd did not store the selected plan's secret for {vm}. Nothing changed on the VM."),
        "switch_plan" => format!("boxd did not switch {vm} to the selected plan. The VM keeps the plan it had."),
        "remove_old" => format!("boxd switched {vm} to the selected plan but did not remove its previous plan secret; the node was not told of the change. Select the model again."),
        "node_exec" => format!("boxd could not run the model update on {vm}'s node after switching its plan. Select the model again."),
        "activate" => format!("boxd did not activate the selected plan's secret for {vm}, or the VM changed while it did. The secret was withdrawn."),
        _ => return None,
    };
    Some(said(Party::Boxd, Next::Retry, message))
}

/// What an app sent that the API cannot act on: a grant it cannot use,
/// or a request from a build older than model selection.
fn old_app(operation: &str, vm: &str) -> Option<Said> {
    Some(match operation {
        "grant_access" => said(
            Party::App,
            Next::None,
            "The plan grant the app sent is not usable: its access token is missing or malformed. Reconnect the plan with `/login`, then select the model again.",
        ),
        "legacy_gateway" => said(
            Party::Api,
            Next::None,
            format!("{vm} was launched on a plan, so it gets no Gateway grant from an app this old. Update the app."),
        ),
        "legacy_binding" => said(
            Party::Api,
            Next::None,
            format!("{vm} was launched on a different plan or account than the one sent, and an app this old cannot switch it. Update the app."),
        ),
        "legacy_revision" => said(
            Party::Api,
            Next::None,
            format!("A newer app has selected a model on {vm}; an app this old cannot change or renew it. Update the app."),
        ),
        _ => return None,
    })
}

/// A check of the Aura API's own that did not hold.
fn api_check(operation: &str, vm: &str) -> Said {
    match operation {
        "gateway_sign" => gateway(),
        "revision" => said(
            Party::Api,
            Next::Retry,
            format!("{vm} is at another model revision than the app sent: another selection got there first. Nothing changed."),
        ),
        "attachment" => said(
            Party::Api,
            Next::ContactSupport,
            format!("The plan labels on {vm} do not describe one plan of its owner, so its current plan cannot be replaced safely. Nothing changed."),
        ),
        "grant_labels" => said(
            Party::Api,
            Next::ContactSupport,
            format!("The selected plan could not be bound to {vm}'s owner and generation. Nothing changed."),
        ),
        "confirm" => said(
            Party::Api,
            Next::Retry,
            format!("After the change {vm} was not as left: stopped, replaced or relabelled meanwhile. Select the model again."),
        ),
        _ => said(
            Party::Api,
            Next::Retry,
            format!("The Aura API could not read {vm}'s current plan. Nothing changed."),
        ),
    }
}

//! Integration tools that run on the hub for a cloud agent (phase C2 of
//! `docs/render-network-and-vault.md`).
//!
//! The hub lists the tools an agent may use in its run request
//! ([`crate::AgentCapabilities::hub_tools`]). The node offers them to the
//! model and sends each call up its hub socket as
//! [`super::MeshFrame::IntegrationCall`]; the hub runs it with the
//! credential it keeps and answers [`super::MeshFrame::IntegrationResult`]
//! with the same `call_id`. No credential ever reaches the machine.

use serde::{Deserialize, Serialize};

/// Largest arguments a call may carry, in bytes of JSON.
pub const MAX_CALL_ARGS_BYTES: usize = 64 * 1024;

/// Largest result a call may answer with, in bytes of JSON; a larger one
/// is answered as an error.
pub const MAX_CALL_RESULT_BYTES: usize = 256 * 1024;

/// Mesh protocol a hub must speak to take [`IntegrationCall`]s.
pub const INTEGRATION_CALLS_SINCE: u32 = 2;

/// One integration tool a cloud agent may call through the hub.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubTool {
    /// The name the model sees (`runpod_list_pods`).
    pub name: String,
    /// What it does, for the model.
    pub description: String,
    /// JSON schema of its arguments.
    pub input_schema: serde_json::Value,
    /// Whether it only reads: such tools run in plan and ask mode too.
    #[serde(default)]
    pub read_only: bool,
    /// How long the hub gives it, in milliseconds.
    pub timeout_ms: u64,
    /// When set, the node runs the tool itself and asks the hub only for
    /// the steps that need the credential (phase R4): a transfer moves
    /// bytes that live on the machine. A node that doesn't know the
    /// field calls the hub as for any tool, and the hub refuses it,
    /// asking for an update.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_transfer: Option<NodeTransfer>,
}

/// Which transfer step a node runs itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeTransfer {
    /// Upload an archive from the machine's workspace
    Upload,
    /// Download a job's frames into the machine's workspace
    Download,
    /// The machine's own transfers
    Status,
}

/// A node's request that the hub run one integration tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntegrationCall {
    /// Unique per node socket; the answer carries it back.
    pub call_id: u64,
    /// The calling agent, hex: the hub runs calls only for the agent
    /// whose machine the socket is.
    pub agent: String,
    /// [`HubTool::name`].
    pub tool: String,
    /// Its arguments.
    pub args: serde_json::Value,
}

/// The hub's answer to an [`IntegrationCall`]: a result or an error.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntegrationResult {
    /// The call's id.
    pub call_id: u64,
    /// What the tool returned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    /// Why it failed, for the agent to read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl IntegrationResult {
    /// A call that returned `result`.
    #[must_use]
    pub const fn done(call_id: u64, result: serde_json::Value) -> Self {
        Self {
            call_id,
            result: Some(result),
            error: None,
        }
    }

    /// A call that failed because of `why`.
    #[must_use]
    pub fn failed(call_id: u64, why: impl Into<String>) -> Self {
        Self {
            call_id,
            result: None,
            error: Some(why.into()),
        }
    }

    /// The result, or the error; an answer with neither is an error too.
    ///
    /// # Errors
    ///
    /// The hub said the call failed, or said nothing.
    pub fn into_result(self) -> Result<serde_json::Value, String> {
        match (self.result, self.error) {
            (_, Some(error)) => Err(error),
            (Some(result), None) => Ok(result),
            (None, None) => Err("the app answered the call with nothing".to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_its_result_or_its_error() {
        let done = IntegrationResult::done(1, serde_json::json!({"pods": []}));
        assert_eq!(done.into_result(), Ok(serde_json::json!({"pods": []})));
        let failed = IntegrationResult::failed(2, "denied");
        assert_eq!(failed.into_result(), Err("denied".to_string()));
        let empty = IntegrationResult {
            call_id: 3,
            result: None,
            error: None,
        };
        assert!(empty.into_result().is_err());
    }

    #[test]
    fn a_tool_without_read_only_is_not_read_only() {
        let tool: HubTool = serde_json::from_str(
            r#"{"name":"runpod_list_pods","description":"d","input_schema":{},"timeout_ms":45000}"#,
        )
        .expect("parse");
        assert!(!tool.read_only);
        assert_eq!(
            tool.node_transfer, None,
            "an older hub's tool runs on the hub"
        );
    }

    #[test]
    fn a_node_transfer_round_trips_and_is_left_out_when_unset() {
        let mut tool = HubTool {
            name: "render_network_upload_scene".to_string(),
            description: "d".to_string(),
            input_schema: serde_json::json!({}),
            read_only: false,
            timeout_ms: 30_000,
            node_transfer: Some(NodeTransfer::Upload),
        };
        let text = serde_json::to_string(&tool).expect("serialize");
        assert!(text.contains(r#""node_transfer":"upload""#), "{text}");
        assert_eq!(serde_json::from_str::<HubTool>(&text).expect("parse"), tool);
        tool.node_transfer = None;
        let text = serde_json::to_string(&tool).expect("serialize");
        assert!(!text.contains("node_transfer"), "{text}");
    }
}

//! Preview links: `publish_port`, `unpublish_port` and `published_ports`
//! let an agent hand the user a link to a server it runs, so the user can
//! review the work live from their own machine.
//!
//! The tools speak to a [`PreviewKeeper`], which the host provides: this
//! computer's ([`LocalPreviews`], links to `localhost`) or a cloud node's
//! (public links behind a token gate). Every keeper keeps its links on a
//! [`PreviewBoard`], which holds the shared rules.

mod board;
mod local;
#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use aura_core_types::preview::{PreviewLabel, PreviewLink};
use aura_core_types::{AgentId, ToolDefinition, ToolResult};

use crate::error::ToolError;
use crate::tool::{Tool, ToolContext};

pub use board::{
    BoardEntry, BoardError, BoardLimits, PreviewBoard, Published, MAX_LINKS_PER_AGENT,
    MISSES_TO_DROP,
};
pub use local::{LocalPreviews, LOCAL_NOTE};

/// Name of the tool that publishes a port.
pub const PUBLISH_PORT_TOOL_NAME: &str = "publish_port";
/// Name of the tool that takes a link down.
pub const UNPUBLISH_PORT_TOOL_NAME: &str = "unpublish_port";
/// Name of the tool that lists the caller's links.
pub const PUBLISHED_PORTS_TOOL_NAME: &str = "published_ports";
/// The preview tools, kept whatever a permanent agent's `tools:` says.
pub const PREVIEW_TOOL_NAMES: [&str; 3] = [
    PUBLISH_PORT_TOOL_NAME,
    UNPUBLISH_PORT_TOOL_NAME,
    PUBLISHED_PORTS_TOOL_NAME,
];

/// How often a host checks that its published ports still answer.
pub const SWEEP_EVERY: Duration = Duration::from_secs(5);

/// How long a probe waits for a port to accept.
const PROBE_TIMEOUT: Duration = Duration::from_secs(1);

/// Where the preview tools publish, list and take down links.
#[async_trait]
pub trait PreviewKeeper: Send + Sync {
    /// Publish `port` as `label` for `agent`; the live link.
    ///
    /// # Errors
    ///
    /// Why it was refused, for the agent to read.
    async fn publish(
        &self,
        agent: AgentId,
        label: PreviewLabel,
        port: u16,
    ) -> Result<PreviewLink, String>;

    /// Take down `agent`'s link `label`.
    ///
    /// # Errors
    ///
    /// When `agent` has no such link.
    async fn unpublish(&self, agent: AgentId, label: &PreviewLabel) -> Result<(), String>;

    /// `agent`'s live links.
    fn list(&self, agent: AgentId) -> Vec<PreviewLink>;
}

/// Whether something accepts connections on a port of this host.
#[async_trait]
pub trait PortProbe: Send + Sync {
    /// Whether `port` accepts a connection now.
    async fn answers(&self, port: u16) -> bool;
}

/// [`PortProbe`] over loopback TCP: `127.0.0.1`, then `[::1]`.
#[derive(Debug, Default, Clone, Copy)]
pub struct TcpProbe;

#[async_trait]
impl PortProbe for TcpProbe {
    async fn answers(&self, port: u16) -> bool {
        port_answers(port).await
    }
}

/// Whether `port` on loopback accepts a TCP connection within a second.
pub async fn port_answers(port: u16) -> bool {
    let try_connect = |addr: std::net::SocketAddr| async move {
        matches!(
            tokio::time::timeout(PROBE_TIMEOUT, tokio::net::TcpStream::connect(addr)).await,
            Ok(Ok(_))
        )
    };
    try_connect((std::net::Ipv4Addr::LOCALHOST, port).into()).await
        || try_connect((std::net::Ipv6Addr::LOCALHOST, port).into()).await
}

/// The ports of `ports` that answer `probe` now.
pub async fn answering(probe: &dyn PortProbe, ports: Vec<u16>) -> Vec<u16> {
    let mut open = Vec::with_capacity(ports.len());
    for port in ports {
        if probe.answers(port).await {
            open.push(port);
        }
    }
    open
}

/// The three preview tools, sharing `keeper`.
#[must_use]
pub fn preview_tools(keeper: &Arc<dyn PreviewKeeper>) -> Vec<Box<dyn Tool>> {
    [PreviewOp::Publish, PreviewOp::Unpublish, PreviewOp::List]
        .into_iter()
        .map(|op| {
            Box::new(PreviewTool {
                op,
                keeper: Arc::clone(keeper),
            }) as Box<dyn Tool>
        })
        .collect()
}

/// The tools' definitions, for hosts that offer them without the tools.
#[must_use]
pub fn preview_tool_definitions() -> Vec<ToolDefinition> {
    [PreviewOp::Publish, PreviewOp::Unpublish, PreviewOp::List]
        .into_iter()
        .map(PreviewOp::definition)
        .collect()
}

#[derive(Debug, Clone, Copy)]
enum PreviewOp {
    Publish,
    Unpublish,
    List,
}

impl PreviewOp {
    const fn name(self) -> &'static str {
        match self {
            Self::Publish => PUBLISH_PORT_TOOL_NAME,
            Self::Unpublish => UNPUBLISH_PORT_TOOL_NAME,
            Self::List => PUBLISHED_PORTS_TOOL_NAME,
        }
    }

    fn definition(self) -> ToolDefinition {
        let label = serde_json::json!({"type": "string", "description": "Short name for the link: 1-20 of a-z, 0-9 and `-` (`web`, `api`)"});
        let (description, properties, required): (&str, serde_json::Value, Vec<&str>) = match self {
            Self::Publish => (
                "Give the user a link to a server you run, so they can review your work live \
                 from their own machine: a web app, an API, a docs site. Start the server first \
                 (run_command with background: true); the port must already answer. HTTP links \
                 carry WebSockets and server-sent events too. On a cloud machine the link is a \
                 public HTTPS address whose key is part of the link, so the user opens it with \
                 one click and no login; on this computer it is a localhost link. Share the \
                 link exactly as given in your report or a message after an update worth \
                 looking at. It goes away when you unpublish it, the port stops answering \
                 or the machine is replaced. Publishing a label again moves it to the new port.",
                serde_json::json!({
                    "port": {"type": "integer", "description": "The port the server listens on (1024-65535)"},
                    "label": label,
                    "protocol": {"type": "string", "enum": ["http", "tcp"], "description": "http (default; WebSockets included). Raw tcp can't be published."}
                }),
                vec!["port", "label"],
            ),
            Self::Unpublish => (
                "Take down one of your preview links once what it shows is gone or no longer \
                 worth reviewing.",
                serde_json::json!({"label": label}),
                vec!["label"],
            ),
            Self::List => (
                "List your live preview links with their ports and URLs.",
                serde_json::json!({}),
                vec![],
            ),
        };
        ToolDefinition::new(
            self.name(),
            description,
            serde_json::json!({"type": "object", "properties": properties, "required": required}),
        )
    }
}

struct PreviewTool {
    op: PreviewOp,
    keeper: Arc<dyn PreviewKeeper>,
}

#[async_trait]
impl Tool for PreviewTool {
    fn name(&self) -> &str {
        self.op.name()
    }

    fn definition(&self) -> ToolDefinition {
        self.op.definition()
    }

    async fn execute(
        &self,
        ctx: &ToolContext,
        args: serde_json::Value,
    ) -> Result<ToolResult, ToolError> {
        let agent = ctx.caller_agent_id.ok_or_else(|| {
            ToolError::ToolDisabled("preview links need a known agent".to_string())
        })?;
        let text = match self.op {
            PreviewOp::Publish => self.publish(agent, &args).await?,
            PreviewOp::Unpublish => {
                let label = label_arg(&args)?;
                self.keeper
                    .unpublish(agent, &label)
                    .await
                    .map_err(ToolError::InvalidArguments)?;
                format!("Unpublished `{label}`.")
            }
            PreviewOp::List => list_text(&self.keeper.list(agent)),
        };
        Ok(ToolResult::success(self.op.name(), text))
    }
}

impl PreviewTool {
    async fn publish(&self, agent: AgentId, args: &serde_json::Value) -> Result<String, ToolError> {
        let protocol = args
            .get("protocol")
            .and_then(serde_json::Value::as_str)
            .map_or("http", str::trim);
        if !protocol.eq_ignore_ascii_case("http") {
            return Err(ToolError::InvalidArguments(format!(
                "only http links can be published (`{protocol}` can't carry a token); \
                 WebSockets and server-sent events work over an http link"
            )));
        }
        let label = label_arg(args)?;
        let port = args
            .get("port")
            .and_then(serde_json::Value::as_u64)
            .and_then(|port| u16::try_from(port).ok())
            .ok_or_else(|| ToolError::InvalidArguments("give the `port`, 1024-65535".into()))?;
        let link = self
            .keeper
            .publish(agent, label, port)
            .await
            .map_err(ToolError::InvalidArguments)?;
        let note = link
            .note
            .as_deref()
            .map(|note| format!("\n{note}"))
            .unwrap_or_default();
        Ok(format!(
            "Published `{}` (port {}): {}{note}\nThe user sees it in your HOST tab. Share it in \
             your report or a message after an update worth looking at, exactly as given: \
             its key is part of it, so one click opens it with no login. To point at a page, \
             put the path before the `?` and keep the rest.",
            link.label, link.port, link.url
        ))
    }
}

fn label_arg(args: &serde_json::Value) -> Result<PreviewLabel, ToolError> {
    let raw = args
        .get("label")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| ToolError::InvalidArguments("give the link's `label`".into()))?;
    PreviewLabel::parse(raw).map_err(|err| ToolError::InvalidArguments(err.to_string()))
}

/// `links` one to a line, or a note that there are none.
fn list_text(links: &[PreviewLink]) -> String {
    if links.is_empty() {
        return "No published ports.".to_string();
    }
    let lines: Vec<String> = links
        .iter()
        .map(|link| {
            let note = link
                .note
                .as_deref()
                .map(|note| format!(" ({note})"))
                .unwrap_or_default();
            format!("{} · port {} · {}{note}", link.label, link.port, link.url)
        })
        .collect();
    lines.join("\n")
}

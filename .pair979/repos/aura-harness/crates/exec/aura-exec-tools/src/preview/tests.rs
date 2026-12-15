use std::collections::HashSet;
use std::sync::Mutex;

use super::*;
use crate::{Sandbox, ToolConfig};

fn label(raw: &str) -> PreviewLabel {
    PreviewLabel::parse(raw).unwrap()
}

const ALICE: AgentId = AgentId::new([1; 32]);
const BOB: AgentId = AgentId::new([2; 32]);

/// Ports that answer, as a test sets them.
#[derive(Default)]
struct Ports(Mutex<HashSet<u16>>);

impl Ports {
    fn open(&self, port: u16) {
        self.0.lock().unwrap().insert(port);
    }
    fn close(&self, port: u16) {
        self.0.lock().unwrap().remove(&port);
    }
}

#[async_trait]
impl PortProbe for Ports {
    async fn answers(&self, port: u16) -> bool {
        self.0.lock().unwrap().contains(&port)
    }
}

#[test]
fn the_board_publishes_moves_and_unpublishes() {
    let mut board = PreviewBoard::new(BoardLimits::MACHINE);
    assert_eq!(board.publish(ALICE, label("web"), 5173), Ok(Published::New));
    assert_eq!(
        board.publish(ALICE, label("web"), 5173),
        Ok(Published::Unchanged)
    );
    assert_eq!(
        board.publish(ALICE, label("web"), 3000),
        Ok(Published::Moved { from: 5173 })
    );
    assert_eq!(board.ports(), vec![3000]);
    assert_eq!(board.unpublish(ALICE, &label("web")).unwrap().port, 3000);
    assert!(board.entries().next().is_none());
    assert_eq!(
        board.unpublish(ALICE, &label("web")),
        Err(BoardError::NotPublished(label("web")))
    );
}

#[test]
fn the_board_keeps_labels_ports_and_room_apart() {
    let mut board = PreviewBoard::new(BoardLimits::MACHINE);
    board.reserve(8080);
    board.publish(ALICE, label("web"), 5173).unwrap();
    assert_eq!(
        board.publish(BOB, label("web"), 4000),
        Err(BoardError::Taken {
            label: label("web")
        })
    );
    assert_eq!(
        board.unpublish(BOB, &label("web")),
        Err(BoardError::NotPublished(label("web"))),
        "only its publisher takes a link down"
    );
    assert!(matches!(
        board.publish(BOB, label("api"), 5173),
        Err(BoardError::PortShared { port: 5173, .. })
    ));
    assert_eq!(
        board.publish(ALICE, label("node"), 8080),
        Err(BoardError::Reserved(8080))
    );
    assert!(matches!(
        board.publish(ALICE, label("low"), 80),
        Err(BoardError::Invalid(_))
    ));
    for (n, port) in (4001..4005).enumerate() {
        board.publish(ALICE, label(&format!("s{n}")), port).unwrap();
    }
    assert!(matches!(
        board.publish(ALICE, label("sixth"), 4100),
        Err(BoardError::Full { limit: 5, .. })
    ));
    assert!(
        matches!(
            board.publish(BOB, label("bob"), 4101),
            Err(BoardError::Full {
                scope: "on this machine",
                ..
            })
        ),
        "a machine's agents share its links"
    );
}

#[test]
fn a_sweep_drops_a_link_after_three_misses_in_a_row() {
    let mut board = PreviewBoard::new(BoardLimits::LOCAL);
    board.publish(ALICE, label("web"), 5173).unwrap();
    board.publish(ALICE, label("api"), 3000).unwrap();
    let closed_web = |port: u16| port != 5173;
    assert!(board.sweep(&closed_web).is_empty());
    assert!(board.sweep(&closed_web).is_empty());
    assert!(board.sweep(&|_| true).is_empty(), "an answer resets");
    assert!(board.sweep(&closed_web).is_empty());
    assert!(board.sweep(&closed_web).is_empty());
    let dropped = board.sweep(&closed_web);
    assert_eq!(dropped.len(), 1);
    assert_eq!(dropped[0].label, label("web"));
    assert_eq!(board.ports(), vec![3000]);
}

struct Tools {
    tools: Vec<Box<dyn Tool>>,
    ctx: ToolContext,
    ports: Arc<Ports>,
    keeper: Arc<LocalPreviews>,
    _dir: tempfile::TempDir,
}

impl Tools {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut ctx = ToolContext::new(Sandbox::new(dir.path()).unwrap(), ToolConfig::default());
        ctx.caller_agent_id = Some(ALICE);
        let ports = Arc::new(Ports::default());
        let keeper = Arc::new(LocalPreviews::with_probe(ports.clone()));
        let shared: Arc<dyn PreviewKeeper> = keeper.clone();
        Self {
            tools: preview_tools(&shared),
            ctx,
            ports,
            keeper,
            _dir: dir,
        }
    }

    async fn call(&self, name: &str, args: serde_json::Value) -> Result<String, ToolError> {
        let tool = self.tools.iter().find(|t| t.name() == name).unwrap();
        let result = tool.execute(&self.ctx, args).await?;
        Ok(String::from_utf8_lossy(&result.stdout).into_owned())
    }
}

#[tokio::test]
async fn publish_refuses_a_port_nothing_answers_on() {
    let tools = Tools::new();
    let err = tools
        .call(
            PUBLISH_PORT_TOOL_NAME,
            serde_json::json!({"port": 5173, "label": "web"}),
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("nothing answers"), "{err}");
}

#[tokio::test]
async fn a_local_link_is_localhost_and_says_so() {
    let tools = Tools::new();
    tools.ports.open(5173);
    let text = tools
        .call(
            PUBLISH_PORT_TOOL_NAME,
            serde_json::json!({"port": 5173, "label": "Web"}),
        )
        .await
        .unwrap();
    assert!(text.contains("http://localhost:5173"), "{text}");
    assert!(text.contains(LOCAL_NOTE), "{text}");
    let listed = tools
        .call(PUBLISHED_PORTS_TOOL_NAME, serde_json::json!({}))
        .await
        .unwrap();
    assert!(
        listed.starts_with("web · port 5173 · http://localhost:5173"),
        "{listed}"
    );
    let links = tools.keeper.links();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].agent_id, ALICE.to_hex());
}

#[tokio::test]
async fn unpublish_takes_the_link_down() {
    let tools = Tools::new();
    tools.ports.open(3000);
    tools
        .call(
            PUBLISH_PORT_TOOL_NAME,
            serde_json::json!({"port": 3000, "label": "api"}),
        )
        .await
        .unwrap();
    let text = tools
        .call(
            UNPUBLISH_PORT_TOOL_NAME,
            serde_json::json!({"label": "api"}),
        )
        .await
        .unwrap();
    assert_eq!(text, "Unpublished `api`.");
    assert!(tools.keeper.links().is_empty());
    assert!(tools
        .call(
            UNPUBLISH_PORT_TOOL_NAME,
            serde_json::json!({"label": "api"})
        )
        .await
        .is_err());
}

#[tokio::test]
async fn raw_tcp_and_bad_arguments_are_refused() {
    let tools = Tools::new();
    tools.ports.open(5432);
    for args in [
        serde_json::json!({"port": 5432, "label": "db", "protocol": "tcp"}),
        serde_json::json!({"port": 70000, "label": "web"}),
        serde_json::json!({"port": 5432, "label": "no spaces"}),
        serde_json::json!({"label": "web"}),
    ] {
        assert!(
            tools
                .call(PUBLISH_PORT_TOOL_NAME, args.clone())
                .await
                .is_err(),
            "{args}"
        );
    }
}

#[tokio::test]
async fn the_local_sweep_drops_a_closed_port() {
    let tools = Tools::new();
    tools.ports.open(5173);
    tools
        .call(
            PUBLISH_PORT_TOOL_NAME,
            serde_json::json!({"port": 5173, "label": "web"}),
        )
        .await
        .unwrap();
    tools.ports.close(5173);
    for _ in 1..MISSES_TO_DROP {
        assert!(tools.keeper.sweep().await.is_empty());
    }
    assert_eq!(tools.keeper.sweep().await.len(), 1);
    assert!(tools.keeper.links().is_empty());
}

#[test]
fn every_tool_has_a_definition() {
    let names: Vec<String> = preview_tool_definitions()
        .into_iter()
        .map(|d| d.name)
        .collect();
    assert_eq!(names, PREVIEW_TOOL_NAMES);
}

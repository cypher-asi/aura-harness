use super::*;
use crate::graph::{Edge, Node, Position};
use crate::node::{Placement, Retry, DEFAULT_TIMEOUT_MS};
use crate::template::Template;

fn id(s: &str) -> NodeId {
    NodeId::new(s).unwrap()
}

fn ignition(name: &str) -> Node {
    Node {
        id: id(name),
        label: String::new(),
        position: Position::default(),
        kind: NodeKind::Ignition(Ignition::Manual),
    }
}

fn agent(name: &str, prompt: &str) -> Node {
    Node {
        id: id(name),
        label: String::new(),
        position: Position::default(),
        kind: NodeKind::Agent(AgentNode {
            definition: "rust-engineer".to_string(),
            instructions: Template(prompt.to_string()),
            placement: Placement::Cloud,
            model: None,
            timeout_ms: DEFAULT_TIMEOUT_MS,
            retry: Retry::default(),
        }),
    }
}

fn edge(name: &str, from: &str, to: &str) -> Edge {
    Edge {
        id: EdgeId::new(name).unwrap(),
        from: id(from),
        to: id(to),
    }
}

fn sequence() -> Graph {
    Graph {
        nodes: vec![
            agent("b", "review {{nodes.a.output}}"),
            ignition("start"),
            agent("a", "do {{ignition.task}}"),
        ],
        edges: vec![edge("e1", "start", "a"), edge("e2", "a", "b")],
    }
}

#[test]
fn a_sequence_is_valid_and_runs_in_edge_order() {
    let valid = sequence().validate().unwrap();
    assert_eq!(valid.order, [id("start"), id("a"), id("b")]);
}

#[test]
fn exactly_one_ignition_and_an_agent_are_needed() {
    let mut graph = sequence();
    graph.nodes.retain(|n| n.id != id("start"));
    graph.edges.retain(|e| e.from != id("start"));
    let problems = graph.validate().unwrap_err();
    assert!(problems.contains(&GraphError::NoIgnition));

    let mut graph = sequence();
    graph.nodes.push(ignition("again"));
    let problems = graph.validate().unwrap_err();
    assert!(problems
        .iter()
        .any(|p| matches!(p, GraphError::ManyIgnitions { nodes } if nodes.len() == 2)));

    let only = Graph {
        nodes: vec![ignition("start")],
        edges: Vec::new(),
    };
    assert!(only
        .validate()
        .unwrap_err()
        .contains(&GraphError::NoAgentNode));
}

#[test]
fn bad_edges_are_each_named() {
    let mut graph = sequence();
    graph.edges.push(edge("dangling", "a", "nowhere"));
    graph.edges.push(edge("self", "a", "a"));
    graph.edges.push(edge("into", "b", "start"));
    graph.edges.push(edge("e2", "start", "b"));
    let problems = graph.validate().unwrap_err();
    for expected in [
        GraphError::DanglingEdge {
            edge: EdgeId::new("dangling").unwrap(),
            missing: id("nowhere"),
        },
        GraphError::SelfLoop {
            edge: EdgeId::new("self").unwrap(),
        },
        GraphError::IntoIgnition {
            edge: EdgeId::new("into").unwrap(),
        },
        GraphError::DuplicateEdgeId {
            edge: EdgeId::new("e2").unwrap(),
        },
    ] {
        assert!(problems.contains(&expected), "{expected:?} in {problems:?}");
    }
}

#[test]
fn loops_branches_and_islands_are_refused() {
    let mut graph = sequence();
    graph.nodes.push(agent("c", "x"));
    graph.edges.push(edge("e3", "b", "c"));
    graph.edges.push(edge("e4", "c", "a"));
    let problems = graph.validate().unwrap_err();
    assert!(
        problems
            .iter()
            .any(|p| matches!(p, GraphError::Cycle { .. })),
        "{problems:?}"
    );

    let mut graph = sequence();
    graph.nodes.push(agent("c", "x"));
    graph.edges.push(edge("e3", "a", "c"));
    let problems = graph.validate().unwrap_err();
    assert!(problems.contains(&GraphError::Branching { node: id("a") }));

    let mut graph = sequence();
    graph.nodes.push(agent("island", "x"));
    let problems = graph.validate().unwrap_err();
    assert!(problems.contains(&GraphError::Unreachable { node: id("island") }));
}

#[test]
fn a_prompt_may_use_only_what_ran_before_it() {
    let mut graph = sequence();
    graph.nodes[2] = agent("a", "do {{nodes.b.output}} and {{nonsense}}");
    let problems = graph.validate().unwrap_err();
    assert!(problems.contains(&GraphError::UnknownSlot {
        node: id("a"),
        slot: "nonsense".to_string()
    }));
    let mut graph = sequence();
    graph.nodes[2] = agent("a", "do {{nodes.b.output}}");
    assert!(graph
        .validate()
        .unwrap_err()
        .contains(&GraphError::NotUpstream {
            node: id("a"),
            upstream: id("b")
        }));
}

#[test]
fn settings_out_of_range_are_refused() {
    let mut graph = sequence();
    if let NodeKind::Agent(agent) = &mut graph.nodes[0].kind {
        agent.timeout_ms = 0;
        agent.retry.max_attempts = 9;
        agent.definition = " ".to_string();
    }
    graph.nodes[1].kind = NodeKind::Ignition(Ignition::Schedule {
        cron: "every hour".to_string(),
        timezone: None,
        catch_up: crate::CatchUp::default(),
    });
    let problems = graph.validate().unwrap_err();
    for expected in [
        GraphError::BadTimeout { node: id("b") },
        GraphError::BadRetry { node: id("b") },
        GraphError::NoDefinition { node: id("b") },
        GraphError::BadCron { node: id("start") },
    ] {
        assert!(problems.contains(&expected), "{expected:?} in {problems:?}");
    }
}

#[test]
fn a_schedule_needs_a_cron_and_a_time_zone_the_scheduler_can_read() {
    let schedule = |cron: &str, zone: Option<&str>| {
        let mut graph = sequence();
        graph.nodes[1].kind = NodeKind::Ignition(Ignition::Schedule {
            cron: cron.to_string(),
            timezone: zone.map(str::to_string),
            catch_up: crate::CatchUp::default(),
        });
        graph.validate().err().unwrap_or_default()
    };
    for zone in [
        None,
        Some(""),
        Some("local"),
        Some("utc"),
        Some("Europe/Paris"),
    ] {
        assert!(schedule("0 9 * * 1-5", zone).is_empty(), "{zone:?}");
    }
    assert_eq!(
        schedule("0 9 * * *", Some("Mars/Olympus")),
        [GraphError::BadTimezone {
            node: id("start"),
            zone: "Mars/Olympus".to_string()
        }]
    );
    assert_eq!(
        schedule("99 * * * *", None),
        [GraphError::BadCron { node: id("start") }],
        "five fields, but not a cron"
    );
    let placed = crate::GraphProblem::from(GraphError::BadTimezone {
        node: id("start"),
        zone: "x".to_string(),
    });
    assert_eq!(placed.field.as_deref(), Some("timezone"));
}

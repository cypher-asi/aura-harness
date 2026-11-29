use super::*;
use std::collections::BTreeMap;

fn workflow() -> Workflow {
    let node = |id: &str, kind: NodeKind| Node {
        id: NodeId::new(id).unwrap(),
        label: id.to_uppercase(),
        position: Position { x: 1.5, y: 2.0 },
        kind,
    };
    Workflow {
        id: WorkflowId::new("wf-1").unwrap(),
        name: "Nightly review".to_string(),
        description: String::new(),
        version: WorkflowVersion(3),
        enabled: false,
        graph: Graph {
            nodes: vec![
                node(
                    "start",
                    NodeKind::Ignition(Ignition::Schedule {
                        cron: "0 9 * * *".to_string(),
                        timezone: Some("Europe/Berlin".to_string()),
                        catch_up: CatchUp::Skip,
                    }),
                ),
                node(
                    "review",
                    NodeKind::Agent(AgentNode {
                        definition: "reviewer".to_string(),
                        instructions: Template("Review {{ignition}}".to_string()),
                        placement: Placement::Local,
                        model: Some("claude/claude-haiku-4-5".to_string()),
                        timeout_ms: 60_000,
                        retry: Retry {
                            max_attempts: 2,
                            backoff_ms: 500,
                        },
                    }),
                ),
            ],
            edges: vec![Edge {
                id: EdgeId::new("e1").unwrap(),
                from: NodeId::new("start").unwrap(),
                to: NodeId::new("review").unwrap(),
            }],
        },
        project_id: None,
        created_at_ms: 1,
        updated_at_ms: 2,
    }
}

#[test]
fn a_workflow_round_trips_through_json() {
    let workflow = workflow();
    let json = serde_json::to_string(&workflow).unwrap();
    let back: Workflow = serde_json::from_str(&json).unwrap();
    assert_eq!(back, workflow);
    let problems = vec![
        GraphError::NoIgnition,
        GraphError::Branching {
            node: NodeId::new("a").unwrap(),
        },
    ];
    let json = serde_json::to_string(&problems).unwrap();
    assert_eq!(
        serde_json::from_str::<Vec<GraphError>>(&json).unwrap(),
        problems
    );
}

#[test]
fn every_ignition_round_trips_and_defaults_fill_in() {
    for ignition in [
        Ignition::Manual,
        Ignition::Webhook {
            hook_id: "h1".to_string(),
        },
        Ignition::AppEvent {
            event: AppEventKind::MergeLanded,
            filter: EventFilter {
                project_id: Some("p".to_string()),
                ..EventFilter::default()
            },
        },
    ] {
        let json = serde_json::to_value(&ignition).unwrap();
        assert_eq!(serde_json::from_value::<Ignition>(json).unwrap(), ignition);
    }
    let bare: AgentNode =
        serde_json::from_str(r#"{"definition":"researcher","instructions":"Look"}"#).unwrap();
    assert_eq!(bare.placement, Placement::Cloud);
    assert_eq!(bare.timeout_ms, DEFAULT_TIMEOUT_MS);
    assert_eq!(bare.retry.max_attempts, 1);
    let schedule: Ignition =
        serde_json::from_str(r#"{"kind":"schedule","cron":"* * * * *"}"#).unwrap();
    assert!(matches!(
        schedule,
        Ignition::Schedule {
            catch_up: CatchUp::RunOnce {
                within_ms: DEFAULT_CATCH_UP_MS
            },
            ..
        }
    ));
}

#[test]
fn ids_are_checked_where_they_come_in() {
    assert!(WorkflowId::new("ok-1").is_ok());
    assert!(matches!(WorkflowId::new(" "), Err(IdError::Empty { .. })));
    assert!(matches!(NodeId::new("a/b"), Err(IdError::BadChar { .. })));
    assert!(matches!(
        RunId::new("x".repeat(MAX_ID_LEN + 1)),
        Err(IdError::TooLong { .. })
    ));
    assert!(serde_json::from_str::<EdgeId>(r#""a/b""#).is_err());
    assert_eq!(WorkflowVersion(1).next(), WorkflowVersion(2));
}

#[test]
fn templates_fill_their_slots_the_same_way_every_time() {
    let template = Template(
        "Do {{ ignition.task }} for {{workflow.name}} ({{run.id}}) after {{nodes.a.output}}; \
         before: {{previous.output}}; {{ignition.missing}}|{{unclosed"
            .to_string(),
    );
    let mut outputs = BTreeMap::new();
    outputs.insert(NodeId::new("a").unwrap(), "built".to_string());
    let ignition = serde_json::json!({ "task": "the release", "n": 3 });
    let inputs = RenderInputs {
        ignition: &ignition,
        outputs: &outputs,
        previous: Some("built"),
        run_id: "r1",
        run_started_at: "2026-11-28T09:00:00Z",
        workflow_name: "Nightly",
    };
    let once = template.render(&inputs);
    assert_eq!(
        once,
        "Do the release for Nightly (r1) after built; before: built; |{{unclosed"
    );
    assert_eq!(template.render(&inputs), once);
    assert_eq!(Template("{{ignition.n}}".into()).render(&inputs), "3");
    assert_eq!(
        Template("{{nodes.z.output}}".into()).render(&inputs),
        "{{nodes.z.output}}"
    );
    assert_eq!(
        Template("{{bogus}}".into()).slots(),
        Err("bogus".to_string())
    );
}

#[test]
fn problems_are_placed_on_their_node_edge_or_setting() {
    use crate::{GraphProblem, Target};
    let mut graph = workflow().graph;
    if let NodeKind::Agent(agent) = &mut graph.nodes[1].kind {
        agent.timeout_ms = 0;
    }
    let problems: Vec<GraphProblem> = graph
        .validate()
        .unwrap_err()
        .into_iter()
        .map(GraphProblem::from)
        .collect();
    let timeout = problems
        .iter()
        .find(|p| p.field.as_deref() == Some("timeout_ms"))
        .unwrap();
    assert_eq!(timeout.target, Target::Node(NodeId::new("review").unwrap()));
    assert!(!timeout.message.is_empty());
    let json = serde_json::to_string(&problems).unwrap();
    let back: Vec<GraphProblem> = serde_json::from_str(&json).unwrap();
    assert_eq!(back, problems);
}

#[test]
fn a_run_log_round_trips_and_summaries_are_cut_at_a_character() {
    use crate::{summary, AgentRef, IgnitionFireKind, RunLog, RunStatus, RunStep, RunSummary};
    use crate::{StepStatus, SUMMARY_BYTES};
    let log = RunLog {
        run: RunSummary {
            run_id: RunId::new("r-1").unwrap(),
            workflow_id: WorkflowId::new("wf-1").unwrap(),
            version: WorkflowVersion(3),
            fired_by: IgnitionFireKind::CatchUp,
            status: RunStatus::Failed,
            started_at_ms: 10,
            ended_at_ms: Some(20),
            cost_usd: Some(0.25),
        },
        steps: vec![RunStep {
            node: NodeId::new("review").unwrap(),
            label: "Review".to_string(),
            attempt: 2,
            agent: Some(AgentRef {
                id: "ab".repeat(32),
                code: Some("REV3".to_string()),
            }),
            started_at_ms: Some(11),
            ended_at_ms: Some(19),
            status: StepStatus::TimedOut,
            input_summary: "Review it".to_string(),
            output_summary: String::new(),
            error: Some("timed out".to_string()),
            tool_calls: 4,
            cost_usd: None,
            record_seqs: Some((7, 12)),
        }],
    };
    let json = serde_json::to_string(&log).unwrap();
    assert_eq!(serde_json::from_str::<RunLog>(&json).unwrap(), log);
    let long = "é".repeat(SUMMARY_BYTES);
    let cut = summary(&long);
    assert!(cut.len() <= SUMMARY_BYTES && cut.ends_with('…'));
    assert_eq!(summary("short"), "short");
}

#[test]
fn a_runs_events_fold_into_its_log_the_same_way_every_time() {
    use crate::{fold, IgnitionFireKind, RunEvent, RunStatus, StepStatus};
    let node = |n: &str| NodeId::new(n).unwrap();
    let events = vec![
        RunEvent::Started {
            run_id: RunId::new("r-1").unwrap(),
            workflow_id: WorkflowId::new("wf-1").unwrap(),
            version: WorkflowVersion(1),
            fired_by: IgnitionFireKind::Manual,
            at_ms: 1,
        },
        RunEvent::NodePending {
            node: node("a"),
            label: "Write".into(),
        },
        RunEvent::NodePending {
            node: node("b"),
            label: "Review".into(),
        },
        RunEvent::node_started(node("a"), 1, None, "do it", 2),
        RunEvent::NodeFinished {
            node: node("a"),
            attempt: 1,
            status: StepStatus::Failed,
            output_summary: String::new(),
            error: Some("model down".into()),
            tool_calls: 0,
            cost_usd: Some(0.5),
            record_seqs: None,
            at_ms: 3,
        },
        RunEvent::node_started(node("a"), 2, None, "do it", 4),
        RunEvent::NodeFinished {
            node: node("a"),
            attempt: 2,
            status: StepStatus::Failed,
            output_summary: String::new(),
            error: Some("model down".into()),
            tool_calls: 0,
            cost_usd: Some(0.25),
            record_seqs: None,
            at_ms: 5,
        },
        RunEvent::Finished {
            status: RunStatus::Failed,
            at_ms: 6,
        },
    ];
    let log = fold(&events).unwrap();
    assert_eq!(fold(&events).unwrap(), log, "replay is deterministic");
    let shape: Vec<(&str, u8, StepStatus)> = log
        .steps
        .iter()
        .map(|s| (s.node.as_str(), s.attempt, s.status))
        .collect();
    assert_eq!(
        shape,
        [
            ("a", 1, StepStatus::Failed),
            ("b", 0, StepStatus::Skipped),
            ("a", 2, StepStatus::Failed),
        ]
    );
    assert_eq!(log.steps[2].label, "Write", "a retry keeps the label");
    assert_eq!(log.run.status, RunStatus::Failed);
    assert_eq!(log.run.cost_usd, Some(0.75));
    assert!(fold(&events[1..]).is_none(), "a run starts with Started");
}

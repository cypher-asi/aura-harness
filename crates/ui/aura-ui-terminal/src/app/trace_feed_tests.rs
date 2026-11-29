use super::*;

fn node(id: &str, kind: &str, status: TraceNodeStatus) -> TraceNode {
    TraceNode {
        id: id.into(),
        kind: kind.into(),
        label: id.into(),
        status,
        ..TraceNode::default()
    }
}

#[test]
fn feed_keeps_steps_updates_in_place_and_follows_the_end() {
    let mut feed = TraceFeed::default();
    feed.push(
        "a",
        "r",
        &[
            node("run", "run", TraceNodeStatus::Ok),
            node("t1", "turn", TraceNodeStatus::Pending),
            node("s2", "iteration", TraceNodeStatus::Ok),
            node("tc:a", "tool_call", TraceNodeStatus::Pending),
        ],
    );
    assert_eq!(feed.len(), 2);
    assert_eq!(feed.selected(), 1);

    feed.push(
        "a",
        "r",
        &[node("tc:a", "tool_call", TraceNodeStatus::Error)],
    );
    assert_eq!(feed.len(), 2);
    assert_eq!(feed.issues(), 1);

    feed.move_by(-1);
    feed.push("a", "r", &[node("d5", "decision", TraceNodeStatus::Warn)]);
    assert_eq!(feed.selected(), 0, "a moved highlight stays put");
    feed.select(usize::MAX);
    feed.push("a", "r", &[node("s6", "iteration", TraceNodeStatus::Ok)]);
    assert_eq!(feed.selected(), 3, "the end highlight follows new rows");
}

#[test]
fn a_wheeled_feed_stays_put_while_new_steps_come_in() {
    let mut app = App::new();
    app.show_side_tab(super::super::SidePanelTab::Trace);
    let steps: Vec<TraceNode> = (0..40)
        .map(|n| node(&format!("d{n}"), "decision", TraceNodeStatus::Ok))
        .collect();
    app.trace_feed.push("a", "r", &steps);
    assert_eq!(app.sync_trace_scroll(10), 30, "on the newest step");

    app.wheel_panel_rows(super::super::PanelFocus::Sandbox, -3);
    assert_eq!(app.sync_trace_scroll(10), 27);
    // The highlight follows the newest step; the rows stay put.
    let newest = [node("d40", "decision", TraceNodeStatus::Ok)];
    app.trace_feed.push("a", "r", &newest);
    assert_eq!(app.trace_feed.selected(), 40);
    assert_eq!(app.sync_trace_scroll(10), 27);

    // A key brings the rows back to the highlight.
    app.follow_highlights();
    assert_eq!(app.sync_trace_scroll(10), 31);
}

#[test]
fn feed_is_capped_for_each_agent() {
    let mut feed = TraceFeed::default();
    feed.push("b", "rb", &[node("b0", "iteration", TraceNodeStatus::Ok)]);
    for i in 0..(FEED_CAP + 5) {
        feed.push(
            "a",
            "r",
            &[node(&format!("s{i}"), "iteration", TraceNodeStatus::Ok)],
        );
    }
    assert_eq!(feed.len(), FEED_CAP + 1);
    let ids: Vec<&str> = feed.entries().take(2).map(|e| e.node.id.as_str()).collect();
    assert_eq!(ids, ["b0", "s5"], "the other agent's step stays");
}

#[test]
fn the_filter_lists_its_agents_steps_and_keeps_the_highlight() {
    let mut feed = TraceFeed::default();
    for (agent, id) in [("a", "a1"), ("b", "b1"), ("a", "a2"), ("b", "b2")] {
        feed.push(agent, "r", &[node(id, "iteration", TraceNodeStatus::Ok)]);
    }
    feed.select(1);
    assert_eq!(
        feed.selected_entry().map(|e| e.node.id.as_str()),
        Some("b1")
    );

    feed.set_filter(Some(["b".to_string()].into()));
    let ids: Vec<&str> = feed.entries().map(|e| e.node.id.as_str()).collect();
    assert_eq!(ids, ["b1", "b2"]);
    assert_eq!(feed.hidden(), 2);
    assert_eq!(
        feed.selected_entry().map(|e| e.node.id.as_str()),
        Some("b1")
    );

    feed.set_filter(None);
    assert_eq!(feed.len(), 4);
    assert_eq!(
        feed.selected_entry().map(|e| e.node.id.as_str()),
        Some("b1")
    );
}

#[test]
fn the_same_step_id_in_two_agents_runs_is_two_rows() {
    let mut feed = TraceFeed::default();
    feed.push("a", "r", &[node("s1", "iteration", TraceNodeStatus::Ok)]);
    feed.push("b", "r", &[node("s1", "iteration", TraceNodeStatus::Ok)]);
    assert_eq!(feed.len(), 2);
}

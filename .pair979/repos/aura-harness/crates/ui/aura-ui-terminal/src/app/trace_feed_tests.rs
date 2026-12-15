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

    app.wheel_panel_rows(super::super::Pane::Side, -3);
    assert_eq!(app.sync_trace_scroll(10), 27);
    // The highlight follows the newest step; the rows stay put.
    let newest = [node("d40", "decision", TraceNodeStatus::Ok)];
    app.trace_feed.push("a", "r", &newest);
    assert_eq!(app.trace_feed.selected(), 40);
    assert_eq!(app.sync_trace_scroll(10), 27);

    // A highlight moved off the newest brings the rows back to it.
    app.trace_feed.select(5);
    assert_eq!(app.sync_trace_scroll(10), 5);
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

fn steps(prefix: &str, count: usize) -> Vec<TraceNode> {
    (0..count)
        .map(|n| node(&format!("{prefix}{n}"), "iteration", TraceNodeStatus::Ok))
        .collect()
}

fn highlighted(feed: &TraceFeed) -> Option<&str> {
    feed.selected_entry().map(|e| e.node.id.as_str())
}

#[test]
fn steps_coming_in_list_the_rows_only_once_they_are_wanted() {
    let mut feed = TraceFeed::default();
    for agent in 0..200 {
        feed.push(&format!("agent{agent}"), "r", &steps("s", FEED_CAP));
    }
    assert_eq!(feed.len(), 200 * FEED_CAP);

    for n in 0..100 {
        let agent = format!("agent{}", n % 7);
        let step = if n % 2 == 0 {
            node(&format!("new{n}"), "tool_call", TraceNodeStatus::Pending)
        } else {
            node("s299", "iteration", TraceNodeStatus::Warn)
        };
        feed.push(&agent, "r", &[step]);
    }
    assert!(feed.listed.get().is_none(), "nothing has listed the rows");

    assert_eq!(feed.len(), 200 * FEED_CAP, "each agent is still capped");
    assert!(feed.listed.get().is_some(), "a read lists them");
    assert_eq!(highlighted(&feed), Some("new98"), "following the newest");
    feed.push(
        "agent0",
        "r",
        &[node("new98", "tool_call", TraceNodeStatus::Ok)],
    );
    assert!(
        feed.listed.get().is_some(),
        "a step updated in place keeps the rows"
    );
}

#[test]
fn a_highlighted_step_keeps_the_highlight_through_steps_not_yet_listed() {
    let mut feed = TraceFeed::default();
    feed.push("a", "r", &steps("s", FEED_CAP));
    feed.select(9);
    for id in ["n0", "n1", "n2"] {
        feed.push("a", "r", &[node(id, "iteration", TraceNodeStatus::Ok)]);
        feed.push("b", "r", &[node(id, "decision", TraceNodeStatus::Ok)]);
    }
    assert!(feed.listed.get().is_none());

    assert_eq!(highlighted(&feed), Some("s9"));
    assert_eq!(feed.selected(), 6, "three older steps were dropped");
}

#[test]
fn a_highlighted_step_dropped_by_the_cap_leaves_the_highlight_on_its_row() {
    let mut feed = TraceFeed::default();
    feed.push("a", "r", &steps("s", FEED_CAP));
    feed.select(1);
    feed.push("a", "r", &[node("n0", "iteration", TraceNodeStatus::Ok)]);
    feed.push("a", "r", &[node("n1", "iteration", TraceNodeStatus::Ok)]);

    assert_eq!(feed.selected(), 1);
    assert_eq!(highlighted(&feed), Some("s3"));
    assert_eq!(
        feed.place(),
        FeedPlace::Step(("a".into(), "r".into(), "s3".into())),
        "not following the newest"
    );
}

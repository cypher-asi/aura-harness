//! Rows of the registry and the diffs that store them.
use super::*;

fn agent(zns_id: &str, parent: Option<&str>) -> RegisteredAgent {
    RegisteredAgent {
        zns_id: zns_id.to_string(),
        parent: parent.map(str::to_string),
        ..super::super::AgentRegistry::new_agent("A".to_string())
    }
}

fn file(agents: Vec<RegisteredAgent>, active: Option<&str>) -> RegistryFile {
    RegistryFile {
        version: 3,
        active: active.map(str::to_string),
        agents,
        ..RegistryFile::default()
    }
}

fn snapshot(rows: &Rows) -> RegistrySnapshot {
    RegistrySnapshot {
        agents: rows.agents.clone(),
        projects: rows.projects.clone(),
        meta: Some(rows.meta.clone()),
    }
}

#[test]
fn parents_are_stored_as_ids_and_read_back_as_zns_ids() {
    let file = file(
        vec![agent("0://a", None), agent("0://b", Some("0://a"))],
        Some("0://b"),
    );
    let rows = to_rows(&file);
    assert_eq!(rows.agents[1].parent, Some(derive_agent_id("0://a")));
    assert_eq!(rows.meta.active, Some(derive_agent_id("0://b")));
    assert_eq!(rows.agents[1].position, POSITION_STEP);
    let appended = agent("0://c", Some("0://b"));
    let row = appended_row(&file, &appended);
    assert_eq!(row.position, 2 * POSITION_STEP);
    assert_eq!(row.parent, Some(derive_agent_id("0://b")));
    let back = from_snapshot(snapshot(&rows));
    assert_eq!(back.agents[1].parent.as_deref(), Some("0://a"));
    assert_eq!(back.active.as_deref(), Some("0://b"));
}

#[test]
fn a_dangling_parent_stays_set_and_round_trips() {
    let file = file(vec![agent("0://b", Some("0://gone"))], Some("0://gone"));
    let rows = to_rows(&file);
    let gone = derive_agent_id("0://gone");
    assert_eq!(rows.agents[0].parent, Some(gone));
    let back = from_snapshot(snapshot(&rows));
    let placeholder = format!("{PLACEHOLDER_PREFIX}{}", gone.to_hex());
    assert_eq!(back.agents[0].parent.as_deref(), Some(placeholder.as_str()));
    assert_eq!(back.active, None);
    assert_eq!(to_rows(&back).agents, rows.agents);
}

#[test]
fn diff_writes_only_changed_rows_and_deletes_dropped_ones() {
    let mut file = file(vec![agent("0://a", None), agent("0://b", None)], None);
    let mut stored = Persisted::of(&to_rows(&file));
    assert!(stored.diff(&file).is_empty());

    file.agents[0].title = Some("t".to_string());
    file.agents.remove(1);
    let diff = stored.diff(&file);
    assert_eq!(diff.agents_put.len(), 1);
    assert_eq!(diff.agents_del, vec![derive_agent_id("0://b")]);
    assert!(diff.meta.is_none());
    stored.applied(diff);
    assert!(stored.diff(&file).is_empty());
}

#[test]
fn a_change_to_one_of_many_agents_writes_only_its_row() {
    let agents = (0..200)
        .map(|i| agent(&format!("0://a{i}"), None))
        .collect();
    let mut file = file(agents, Some("0://a0"));
    let mut stored = Persisted::of(&to_rows(&file));
    file.agents[150].title = Some("Parser escapes".to_string());
    let diff = stored.diff(&file);
    assert_eq!(diff.agents_put.len(), 1);
    assert_eq!(diff.agents_put[0].title.as_deref(), Some("Parser escapes"));
    assert!(diff.agents_del.is_empty() && diff.projects_put.is_empty());
    assert!(diff.meta.is_none());
    stored.applied(diff);
    // Appending one agent writes its row alone.
    file.agents.push(agent("0://new", Some("0://a3")));
    let diff = stored.diff(&file);
    assert_eq!(diff.agents_put.len(), 1);
    assert_eq!(diff.agents_put[0].parent, Some(derive_agent_id("0://a3")));
}

#[test]
fn rows_compared_in_place_match_the_rows_built() {
    let mut file = file(
        vec![agent("0://a", None), agent("0://b", Some("0://gone"))],
        None,
    );
    file.agents[0].title = Some("t".to_string());
    file.agents[1].archived = true;
    let rows = to_rows(&file);
    let by_zns = ids_by_zns(&file);
    for (index, agent) in file.agents.iter().enumerate() {
        assert!(row_matches(&rows.agents[index], agent, index, &by_zns));
        assert!(!row_matches(&rows.agents[index], agent, index + 1, &by_zns));
    }
}

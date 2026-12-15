use super::*;

fn pick(project: &str, agent: &str) -> ProjectPick {
    ProjectPick {
        project: project.to_string(),
        agent: agent.to_string(),
    }
}

fn sample() -> LastSelection {
    LastSelection {
        channels_in_front: true,
        channel: Some("c1".to_string()),
        projects: vec![pick("p1", "a1"), pick("p2", "b2")],
        channel_order: vec!["c2".to_string(), "c1".to_string()],
        channel_groups: vec![
            group("g1", "companies", &["c2"], false),
            group("g2", "personal", &["c1"], true),
        ],
        swarm_view: SwarmView::Graph,
    }
}

fn group(id: &str, name: &str, channels: &[&str], folded: bool) -> ChannelGroup {
    ChannelGroup {
        id: id.to_string(),
        name: name.to_string(),
        channels: channels.iter().map(|&c| c.to_string()).collect(),
        folded,
    }
}

#[test]
fn a_saved_selection_loads_back_the_same() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = LastSelection::file_in(dir.path());
    sample().save(&path).expect("temp dir is writable");
    assert_eq!(LastSelection::load(&path), sample());
    assert!(
        !path.with_extension("json.tmp").exists(),
        "the temporary file is moved into place"
    );
}

#[test]
fn a_file_without_swarms_view_reads_as_the_list() {
    let old = r#"{"channels_in_front": true, "channel": "c1"}"#;
    assert_eq!(LastSelection::parse(old).swarm_view, SwarmView::List);
    let saved = r#"{"swarm_view": "graph"}"#;
    assert_eq!(LastSelection::parse(saved).swarm_view, SwarmView::Graph);
}

#[test]
fn saving_again_replaces_the_selection() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = LastSelection::file_in(dir.path());
    sample().save(&path).expect("temp dir is writable");
    LastSelection::default()
        .save(&path)
        .expect("temp dir is writable");
    assert_eq!(LastSelection::load(&path), LastSelection::default());
}

#[test]
fn a_missing_file_loads_as_nothing_selected() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = LastSelection::file_in(dir.path());
    assert_eq!(LastSelection::load(&path), LastSelection::default());
}

#[test]
fn a_file_that_is_not_a_selection_loads_as_nothing_selected() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = LastSelection::file_in(dir.path());
    for text in [
        "",
        "{",
        "not json",
        "[1, 2]",
        "{\"projects\": 3}",
        "\u{0}\u{1}",
    ] {
        std::fs::write(&path, text).expect("temp dir is writable");
        assert_eq!(
            LastSelection::load(&path),
            LastSelection::default(),
            "{text:?}"
        );
    }
}

#[test]
fn a_directory_in_place_of_the_file_loads_as_nothing_selected() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = LastSelection::file_in(dir.path());
    std::fs::create_dir(&path).expect("temp dir is writable");
    assert_eq!(LastSelection::load(&path), LastSelection::default());
}

#[test]
fn a_huge_file_is_not_read() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = LastSelection::file_in(dir.path());
    let padding = " ".repeat(usize::try_from(MAX_FILE_BYTES).expect("fits") + 1);
    std::fs::write(&path, format!("{{\"channel\": \"c1\"}}{padding}")).expect("writable");
    assert_eq!(LastSelection::load(&path), LastSelection::default());
}

#[test]
fn fields_left_out_or_unknown_still_read() {
    let read = LastSelection::parse(r#"{"channel": "c1", "from_a_later_build": 1}"#);
    assert_eq!(
        read,
        LastSelection {
            channel: Some("c1".to_string()),
            ..LastSelection::default()
        }
    );
}

#[test]
fn reading_drops_empty_ids_and_repeated_projects() {
    let read = LastSelection::parse(
        r#"{
            "channel": "",
            "projects": [
                {"project": "p1", "agent": "a1"},
                {"project": "p1", "agent": "older"},
                {"project": "", "agent": "x"},
                {"project": "p2", "agent": ""}
            ]
        }"#,
    );
    assert_eq!(read.channel, None);
    assert_eq!(read.projects, vec![pick("p1", "a1")]);
}

#[test]
fn a_new_pick_goes_first_and_replaces_its_project() {
    let mut selection = sample();
    selection.note_pick("p2", "b3");
    assert_eq!(selection.projects, vec![pick("p2", "b3"), pick("p1", "a1")]);
}

#[test]
fn picks_are_capped_dropping_the_oldest() {
    let mut selection = LastSelection::default();
    for n in 0..=MAX_PICKS {
        selection.note_pick(&format!("p{n}"), "a");
    }
    assert_eq!(selection.projects.len(), MAX_PICKS);
    assert_eq!(selection.projects[0].project, format!("p{MAX_PICKS}"));
    assert!(selection.projects.iter().all(|pick| pick.project != "p0"));
}

#[test]
fn the_channel_order_keeps_each_id_once_and_a_file_without_it_reads() {
    let parsed = LastSelection::parse(r#"{"channel_order":["c2","","c1","c2"]}"#);
    assert_eq!(parsed.channel_order, ["c2", "c1"]);
    let older = LastSelection::parse(r#"{"channel":"c1"}"#);
    assert!(older.channel_order.is_empty(), "an older file has none");
}

#[test]
fn a_file_from_before_groups_reads_with_none() {
    let read = LastSelection::parse(r#"{"channel_order": ["c1"]}"#);
    assert!(read.channel_groups.is_empty());
    assert_eq!(read.channel_order, ["c1"]);
}

#[test]
fn a_group_missing_fields_reads_with_defaults() {
    let read = LastSelection::parse(r#"{"channel_groups": [{"id": "g1", "name": "work"}]}"#);
    assert_eq!(read.channel_groups, [group("g1", "work", &[], false)]);
}

#[test]
fn reading_keeps_only_usable_groups_and_each_channel_once() {
    let read = LastSelection::parse(
        r#"{"channel_groups": [
            {"id": "g1", "name": "  work  ", "channels": ["c1", "c1", "", "c2"]},
            {"id": "g1", "name": "again"},
            {"id": "", "name": "no id"},
            {"id": "g3", "name": "   "},
            {"id": "g4", "name": "home", "channels": ["c2", "c3"], "folded": true}
        ]}"#,
    );
    assert_eq!(
        read.channel_groups,
        [
            group("g1", "work", &["c1", "c2"], false),
            group("g4", "home", &["c3"], true),
        ]
    );
}

#[test]
fn reading_keeps_at_most_sixty_four_groups() {
    let groups: Vec<ChannelGroup> = (0..100)
        .map(|n| group(&format!("g{n}"), &format!("group {n}"), &[], false))
        .collect();
    let text = serde_json::to_string(&LastSelection {
        channel_groups: groups,
        ..LastSelection::default()
    })
    .expect("serializes");
    assert_eq!(LastSelection::parse(&text).channel_groups.len(), 64);
}

use super::*;
use crate::host::PlacementView;

const HOME: &str = "/home/n3o";

fn member(code: &str, title: &str, branch: Option<&str>) -> AgentSummary {
    AgentSummary {
        id: code.to_lowercase(),
        name: code.into(),
        code: Some(code.into()),
        title: Some(title.into()),
        workspace: Some(WorkspaceView {
            repo: Some("cypher-asi/aura-harness".into()),
            branch: branch.map(Into::into),
            folder: Some(format!("{HOME}/code/aura-harness")),
        }),
        ..AgentSummary::default()
    }
}

/// The card's lines for `members`, each at its placement, with room for
/// all of them.
fn card(members: &[(AgentSummary, PlacementView)]) -> Vec<String> {
    let theme = Theme::default();
    let groups = group_by_place(members.iter().map(|(member, placement)| {
        let view = member.workspace.clone().unwrap_or_default();
        (WorkspacePlace::of(&view, *placement), member)
    }));
    let look = CardLook {
        width: MAX_WIDTH - FRAME_COLUMNS,
        icons: false,
        home: Some(Path::new(HOME)),
    };
    fit(card_pieces(&groups, look, &theme), usize::MAX, &theme)
        .iter()
        .map(ToString::to_string)
        .collect()
}

fn count(lines: &[String], text: &str) -> usize {
    lines.iter().filter(|line| line.contains(text)).count()
}

fn branch(name: &str) -> String {
    let glyph = Icon::Branch.fallback();
    let pad = " ".repeat(WORKSPACE_TEXT_COLUMN - display_width(glyph));
    format!("{glyph}{pad}{name}")
}

fn folder(name: &str) -> String {
    let glyph = Icon::Folder.fallback();
    let pad = " ".repeat(WORKSPACE_TEXT_COLUMN - display_width(glyph));
    format!("{glyph}{pad}{name}")
}

#[test]
fn one_place_is_shown_once_then_the_count_then_each_agent_with_its_branch() {
    let cloud = PlacementView::Cloud;
    let lines = card(&[
        (
            member("RUS441", "Group the card", Some("aura/group-rus441")),
            cloud,
        ),
        (
            member("RUS442", "Menu shift", Some("aura/menu-rus442")),
            cloud,
        ),
        (
            member("RUS443", "Popup frame", Some("aura/popup-rus443")),
            cloud,
        ),
    ]);
    assert_eq!(
        lines,
        vec![
            branch("cypher-asi/aura-harness"),
            folder("~/code/aura-harness"),
            "   Cloud".to_owned(),
            "3 agents".to_owned(),
            String::new(),
            "RUS441 Group the card".to_owned(),
            branch("aura/group-rus441"),
            "RUS442 Menu shift".to_owned(),
            branch("aura/menu-rus442"),
            "RUS443 Popup frame".to_owned(),
            branch("aura/popup-rus443"),
        ]
    );
}

#[test]
fn several_places_make_one_group_each_with_its_own_count() {
    let lines = card(&[
        (
            member("RUS441", "Local work", Some("aura/a")),
            PlacementView::Local,
        ),
        (
            member("RUS442", "Cloud work", Some("aura/b")),
            PlacementView::Cloud,
        ),
        (
            member("RUS443", "More local", Some("aura/c")),
            PlacementView::Local,
        ),
    ]);
    assert_eq!(count(&lines, "cypher-asi/aura-harness"), 2, "{lines:#?}");
    assert_eq!(count(&lines, "~/code/aura-harness"), 2);
    let local = lines
        .iter()
        .position(|line| line.trim() == "Local")
        .unwrap();
    let cloud = lines
        .iter()
        .position(|line| line.trim() == "Cloud")
        .unwrap();
    assert!(local < cloud, "groups in first-seen order");
    assert_eq!(lines[local + 1], "2 agents");
    assert_eq!(lines[cloud + 1], "1 agent");
    // The local group holds both local agents, in list order.
    let first = lines.iter().position(|l| l == "RUS441 Local work").unwrap();
    let third = lines.iter().position(|l| l == "RUS443 More local").unwrap();
    let second = lines.iter().position(|l| l == "RUS442 Cloud work").unwrap();
    assert!(
        first < third && third < cloud && cloud < second,
        "{lines:#?}"
    );
    // A blank line between the groups.
    assert_eq!(lines[cloud - 3], "", "{lines:#?}");
}

#[test]
fn an_agent_without_a_branch_shows_its_heading_alone() {
    let local = PlacementView::Local;
    let lines = card(&[
        (member("RUS441", "Detached", None), local),
        (member("RUS442", "On a branch", Some("aura/b")), local),
    ]);
    let at = lines.iter().position(|l| l == "RUS441 Detached").unwrap();
    assert_eq!(lines[at + 1], "RUS442 On a branch", "{lines:#?}");
    assert_eq!(lines[at + 2], branch("aura/b"));
    assert_eq!(lines.len(), at + 3);
}

#[test]
fn an_agent_with_no_workspace_groups_under_no_folder() {
    let bare = AgentSummary {
        name: "Helper".into(),
        ..AgentSummary::default()
    };
    let lines = card(&[(bare, PlacementView::Local)]);
    assert_eq!(
        lines,
        vec![
            folder(crate::workspace::NO_FOLDER),
            "   Local".to_owned(),
            "1 agent".to_owned(),
            String::new(),
            "Helper".to_owned(),
        ]
    );
}

#[test]
fn agents_that_do_not_fit_give_way_to_a_count_of_them() {
    let theme = Theme::default();
    let rows = |n: usize, tag: &str| vec![Line::from(tag.to_owned()); n];
    let pieces = || {
        vec![
            Piece::Head(rows(2, "h")),
            Piece::Agent(rows(2, "a")),
            Piece::Agent(rows(2, "b")),
            Piece::Head(rows(2, "g")),
            Piece::Agent(rows(2, "c")),
        ]
    };
    let text = |lines: Vec<Line<'_>>| lines.iter().map(ToString::to_string).collect::<Vec<_>>();
    let all = text(fit(pieces(), 20, &theme));
    assert_eq!(
        all,
        ["h", "h", "", "a", "a", "b", "b", "", "g", "g", "", "c", "c"]
    );
    // Room for the first agent and the count, not the second.
    let cut = text(fit(pieces(), 7, &theme));
    assert_eq!(cut, ["h", "h", "", "a", "a", "+2 more"]);
    // Room for the first group, not the second's head with its agent: the
    // head gives way with it.
    let cut = text(fit(pieces(), 8, &theme));
    assert_eq!(cut, ["h", "h", "", "a", "a", "b", "b", "+1 more"]);
}

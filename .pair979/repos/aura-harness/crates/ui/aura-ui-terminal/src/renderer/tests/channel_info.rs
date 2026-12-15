use super::channels::{channel_info_app, info_row};
use super::*;

#[test]
fn test_channel_info_tab_shows_what_the_channel_is() {
    use crate::events::ChannelProjectView;
    let mut app = channel_info_app(Some(ChannelProjectView {
        id: "p1".to_string(),
        name: "zodeproj".to_string(),
        folder: "/src/zodeproj".to_string(),
        github: None,
    }));
    let rows = render_rows(&mut app, 140);
    let description = info_row(&rows, "Ship it");
    let coordinator = info_row(&rows, "COORDINATOR");
    let heading = info_row(&rows, "PROJECT");
    let project = info_row(&rows, "zodeproj");
    assert!(rows[project].contains("/src/zodeproj"), "{}", rows[project]);
    let placement = info_row(&rows, "AGENTS RUN");
    let local = info_row(&rows, "Locally");
    let order = [description, coordinator, heading, project, placement, local];
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
    let screen = rows.join("\n");
    assert!(!screen.contains("LINKED PROJECTS"), "{screen}");
    assert!(!screen.contains("No project"), "{screen}");
}

#[test]
fn test_channel_info_says_a_cloud_channel_needs_a_project_to_run_agents_there() {
    use crate::events::{ChannelProjectView, UiCommand};
    let zodeproj = ChannelProjectView {
        id: "p1".to_string(),
        name: "zodeproj".to_string(),
        folder: "/src/zodeproj".to_string(),
        github: None,
    };
    let missing = ChannelProjectView {
        folder: String::new(),
        ..zodeproj.clone()
    };
    for (project, falls_back) in [(Some(zodeproj), false), (None, true), (Some(missing), true)] {
        let mut app = channel_info_app(project.clone());
        let mut channels = app.channels().to_vec();
        channels[0].placement = crate::host::PlacementView::Cloud;
        app.process_command(UiCommand::SetChannels(channels));
        let rows = render_rows(&mut app, 140);
        let cloud = info_row(&rows, "In the cloud");
        assert!(info_row(&rows, "AGENTS RUN") < cloud, "{project:?}");
        let note = rows.iter().position(|row| row.contains("run locally"));
        assert_eq!(
            note.is_some_and(|note| note > cloud),
            falls_back,
            "{project:?}"
        );
    }
}

#[test]
fn test_channel_info_without_a_project_says_where_agents_work() {
    let mut app = channel_info_app(None);
    let rows = render_rows(&mut app, 140);
    let heading = info_row(&rows, "PROJECT");
    let none = info_row(&rows, "No project —");
    assert!(heading < none, "{heading} {none}");
    let info: String = rows[none..]
        .iter()
        .filter_map(|row| row.split('│').nth(5))
        .map(str::trim)
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        info.contains("No project — agents work in the channel's folder"),
        "{info:?}"
    );
    assert!(!info.contains("……"), "wrapped, not cut: {info:?}");
    assert!(!info.contains("Right-click"), "no keys: {info:?}");
}

#[test]
fn test_channel_info_shows_a_missing_project_by_name_without_a_folder() {
    use crate::events::ChannelProjectView;
    let mut app = channel_info_app(Some(ChannelProjectView {
        id: "gone".to_string(),
        name: "(missing project)".to_string(),
        folder: String::new(),
        github: None,
    }));
    let rows = render_rows(&mut app, 140);
    let heading = info_row(&rows, "PROJECT");
    let project = info_row(&rows, "(missing project)");
    assert!(heading < project, "{heading} {project}");
    let cell = rows[project]
        .split('│')
        .nth(5)
        .map(str::trim)
        .unwrap_or_default();
    assert_eq!(cell, "(missing project)", "{}", rows[project]);
    assert!(!rows.join("\n").contains("No project"));
}

#[test]
fn test_channel_info_top_is_a_foldable_heading_with_its_details_under_its_label() {
    use ratatui::style::Modifier;
    let mut app = channel_info_app(None);
    let rows = render_rows(&mut app, 140);
    let header = info_row(&rows, "▾  CHANNEL ");
    // The last: the left panel's CHANNELS heading may share the row.
    let bytes = rows[header].rfind("CHANNEL").unwrap();
    let column = rows[header][..bytes].chars().count();
    let at = |row: usize| -> String {
        let text: String = rows[row].chars().skip(column).collect();
        text.split('│').next().unwrap_or("").to_string()
    };
    assert!(at(header + 1).starts_with("#zode"), "{:?}", at(header + 1));
    assert!(
        at(header + 2).starts_with("Zode release"),
        "{:?}",
        at(header + 2)
    );
    assert!(
        at(header + 3).starts_with("Ship it"),
        "{:?}",
        at(header + 3)
    );
    assert!(
        rows[header + 4].contains("▾  COORDINATOR"),
        "no blank row after a section's content: {}",
        rows[header + 4]
    );

    // Nothing on INFO is bold, the title included.
    let buffer = render_buffer(&mut app, 140);
    let x = u16::try_from(column).unwrap();
    for y in header..header + 12 {
        for x in x..(x + 30).min(buffer.area.width) {
            let cell = &buffer[(x, u16::try_from(y).unwrap())];
            assert!(
                !cell.modifier.contains(Modifier::BOLD),
                "bold at {x},{y}: {:?}",
                rows[y]
            );
        }
    }
}

#[test]
fn test_channel_info_lists_no_members_only_its_coordinator() {
    let mut app = channel_info_app(None);
    let rows = render_rows(&mut app, 140);
    let screen = rows.join("\n");
    let info = |row: usize| -> String {
        rows[row]
            .rsplit('│')
            .nth(1)
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let first = info_row(&rows, "▾  CHANNEL ");
    let last = info_row(&rows, "Locally");
    let column: Vec<String> = (first..=last).map(info).collect();
    let is_count = |line: &String| {
        line.starts_with(|c: char| c.is_ascii_digit())
            && (line.ends_with(" agents") || line.ends_with(" agent"))
    };
    assert!(
        column
            .iter()
            .all(|line| !line.contains("MEMBERS") && !is_count(line)),
        "no MEMBERS section: {column:#?}"
    );
    assert!(
        column.iter().all(|line| !line.contains("subagent")),
        "the MEMBERS tab lists the rest: {column:#?}"
    );
    // The coordinator is one row with its dot, then PROJECT.
    let heading = info_row(&rows, "▾  COORDINATOR");
    let coordinator = heading + 1;
    assert!(info(coordinator).contains("Coordinator"), "{screen}");
    let name = char_column(&rows[coordinator], "Coordinator");
    let dot: String = rows[coordinator].chars().skip(name - 3).take(1).collect();
    assert_eq!(dot, "●", "{:?}", rows[coordinator]);
    assert!(info(coordinator + 1).contains("PROJECT"), "{screen}");
}

#[test]
fn test_a_click_on_an_info_heading_folds_its_section() {
    use crossterm::event::{MouseButton, MouseEventKind};
    let mut app = channel_info_app(None);
    let rows = render_rows(&mut app, 140);
    let header = info_row(&rows, "CHANNEL ");
    // The last: the left panel's CHANNELS heading may share the row.
    let x = rows[header][..rows[header].rfind("CHANNEL").unwrap()]
        .chars()
        .count();
    let at = (u16::try_from(x).unwrap(), u16::try_from(header).unwrap());
    mouse_at(&mut app, MouseEventKind::Moved, at);
    assert_eq!(
        app.hover(),
        Some(crate::app::HoverTarget::ChannelInfoHeading(
            crate::app::InfoSection::Channel
        ))
    );
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    let rows = render_rows(&mut app, 140);
    assert!(rows[header].contains("▸  CHANNEL"), "{}", rows[header]);
    let screen = rows.join("\n");
    assert!(!screen.contains("Ship it"), "{screen}");
    assert!(screen.contains("COORDINATOR"), "the rest stays: {screen}");
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    let rows = render_rows(&mut app, 140);
    assert!(rows.join("\n").contains("Ship it"), "open again");
}

#[test]
fn test_an_agents_dot_is_red_once_its_work_failed_in_info_and_members() {
    use crate::app::{PaneTab, SidePanelTab};
    use crate::events::UiCommand;
    let theme = test_theme();
    let mut app = channel_info_app(None);
    let dot_color = |app: &mut crate::App| {
        let buffer = render_buffer(app, 140);
        let y = (0..buffer.area.height)
            .find(|&y| find_cell(&buffer, y, "Coordinator").is_some_and(|(x, _)| x > 100))
            .expect("the coordinator's row");
        let (x, _) = find_cell(&buffer, y, "Coordinator").unwrap();
        let dot = &buffer[(x - 3, y)];
        (dot.symbol().to_string(), dot.fg)
    };
    let gray = ("●".to_string(), theme.colors.muted);
    assert_eq!(dot_color(&mut app), gray, "neutral at rest");

    let mut channels = app.channels().to_vec();
    channels[0].members[0].error = Some("model refused".to_string());
    app.process_command(UiCommand::SetChannels(channels));
    let red = ("●".to_string(), theme.colors.error);
    assert_eq!(dot_color(&mut app), red, "INFO");
    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelMembers));
    assert_eq!(dot_color(&mut app), red, "MEMBERS");
}

#[test]
fn test_no_blank_row_sits_between_a_sections_content_and_the_next_heading() {
    use crate::events::ChannelProjectView;
    let mut app = channel_info_app(Some(ChannelProjectView {
        id: "p1".to_string(),
        name: "zodeproj".to_string(),
        folder: "/src/zodeproj".to_string(),
        github: None,
    }));
    let rows = render_rows(&mut app, 140);
    let info = |row: usize| -> String {
        let text = &rows[row];
        text.rsplit('│')
            .nth(1)
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let first = info_row(&rows, "▾  CHANNEL ");
    let last = info_row(&rows, "Locally");
    assert_eq!(info(first + 1), "#zode", "reads INFO's column");
    let blanks: Vec<usize> = (first..=last).filter(|&row| info(row).is_empty()).collect();
    assert!(
        blanks.is_empty(),
        "blank rows {blanks:?}:\n{}",
        rows.join("\n")
    );
    for heading in ["COORDINATOR", "PROJECT", "AGENTS RUN"] {
        let row = info_row(&rows, &format!("▾  {heading}"));
        assert!(!info(row - 1).is_empty(), "{heading}");
    }
}

#[test]
fn test_channel_info_names_the_branch_its_queue_lands_on() {
    use crate::events::{ChannelProjectView, TargetBranchSource, TargetBranchView, UiCommand};
    let mut app = channel_info_app(Some(ChannelProjectView {
        id: "p1".to_string(),
        name: "grid".to_string(),
        folder: "/src/grid".to_string(),
        github: None,
    }));
    let mut channels = app.channels().to_vec();
    channels[0].target = Some(TargetBranchView {
        branch: "master".to_string(),
        source: TargetBranchSource::RemoteDefault,
        ..TargetBranchView::default()
    });
    app.process_command(UiCommand::SetChannels(channels));
    let rows = render_rows(&mut app, 140);
    let project = info_row(&rows, "grid");
    let target = info_row(&rows, "Target branch master");
    assert!(project < target);
}

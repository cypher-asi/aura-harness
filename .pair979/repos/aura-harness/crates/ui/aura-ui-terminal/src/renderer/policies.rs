//! The Kernel panel's POLICIES tab: what the kernel of the agent on screen
//! lets it do. An info document in sections: STATUS, CAPABILITIES, TOOLS,
//! ALWAYS ALLOW, SESSION GRANTS and INTEGRATIONS.

use super::chrome::Body;
use super::header::HeaderInfo;
use super::processes::format_elapsed;
use super::side_list::render_empty;
use crate::app::Pane;
use crate::components::{Info, InfoDoc, Value};
use crate::events::{PolicyView, ToolPolicyState};
use crate::mode_command::ApprovalLevel;
use crate::{App, PaneTab, RecordsTab, Theme};
use ratatui::{layout::Rect, text::Line, Frame};
use unicode_width::UnicodeWidthStr;

/// The header's info cell: `AGENT/ASK`, secondary terminal text.
pub(super) fn header_info(app: &App, theme: &Theme) -> Option<HeaderInfo> {
    let view = app.policies()?;
    Some(HeaderInfo::fact(
        format!("{}/{}", view.mode.name(), view.approval.name()).to_ascii_uppercase(),
        view.approval.name().to_ascii_uppercase(),
        theme,
    ))
}

/// Draw the policy into `inner`, the body below the tab bar of the panel
/// bordered by `area`.
pub(super) fn render_policies(
    frame: &mut Frame,
    area: Rect,
    inner: Rect,
    app: &mut App,
    theme: &Theme,
) {
    if app.policies().is_none() {
        render_empty(frame, inner, "No kernel open for this agent.", theme);
        return;
    }
    let body = Body::document(app, area, inner);
    let Some(view) = app.policies() else {
        return;
    };
    let (lines, doc) = policy_doc(view, body.text_width(), theme);
    let first = app.sync_policies_scroll(lines.len(), body.visible());
    app.set_document_rows(Pane::Records, body.rows(), first);
    let tab = PaneTab::Records(RecordsTab::Policies);
    body.draw_doc(frame, app, (tab, first), (lines, doc), theme);
}

/// Every line of the document for a body `width` columns wide, and the
/// document they are.
fn policy_doc(view: &PolicyView, width: usize, theme: &Theme) -> (Vec<Line<'static>>, InfoDoc) {
    let mut info = Info::new(width, theme).side_panel().list_headings();

    push_status(&mut info, view);
    push_status_rules(&mut info, view);
    push_capabilities(&mut info, view);
    push_tools(&mut info, view, width, theme);
    push_lists(&mut info, view);
    info.into_parts()
}

/// STATUS, first half: mode, approval, commands and prompts.
fn push_status(info: &mut Info<'_>, view: &PolicyView) {
    info.section("STATUS", None);
    info.fact(
        "Mode",
        &format!("{} · {}", view.mode.name(), view.mode.description()),
        Value::Plain,
    );
    info.fact(
        "Approval",
        &format!("{} · {}", view.approval.name(), view.approval.description()),
        Value::flag_if(matches!(
            view.approval,
            ApprovalLevel::Yolo | ApprovalLevel::Xyolo
        )),
    );
    let commands = commands_text(view);
    info.fact(
        "Commands",
        commands,
        Value::flag_if(view.host_access || !view.commands_confined),
    );
    let prompts = if view.live_prompts {
        format!(
            "live, denied after {}",
            format_elapsed(view.prompt_timeout_secs.saturating_mul(1000))
        )
    } else {
        "none: ask calls are denied".to_string()
    };
    info.fact("Prompts", &prompts, Value::flag_if(!view.live_prompts));
}

/// What the Commands fact says the agent's commands can reach.
const fn commands_text(view: &PolicyView) -> &'static str {
    if view.host_access {
        HOST_ACCESS_TEXT
    } else if view.commands_confined {
        "confined to the folder"
    } else {
        "can't be confined here"
    }
}

/// The Commands fact of an agent with host access.
const HOST_ACCESS_TEXT: &str = "unconfined · commands and files reach anything you can";

/// STATUS, second half: hooks, actions and the policy hash.
fn push_status_rules(info: &mut Info<'_>, view: &PolicyView) {
    let (hooks, hooks_kind) = match view.permission_hooks {
        0 => ("none".to_string(), Value::Quiet),
        1 => ("1 permission hook".to_string(), Value::Plain),
        n => (format!("{n} permission hooks"), Value::Plain),
    };
    info.fact("Hooks", &hooks, hooks_kind);
    let kinds = if view.action_kinds.is_empty() {
        "none".to_string()
    } else {
        view.action_kinds.join(", ")
    };
    info.fact(
        "Actions",
        &format!("{kinds} · up to {} per reply", view.max_proposals),
        Value::Plain,
    );
    let hash: String = view.policy_hash.chars().take(8).collect();
    info.fact("Hash", &hash, Value::Quiet);
}

/// CAPABILITIES: the ones held, out of all, and their scope.
fn push_capabilities(info: &mut Info<'_>, view: &PolicyView) {
    let held = format!("{}/{}", view.capabilities.len(), view.capability_total);
    info.section("CAPABILITIES", Some(&held));
    if view.capabilities.is_empty() {
        info.none();
    } else {
        info.text(&view.capabilities.join(", "), Value::Plain);
    }
    info.fact("Scope", &view.scope, Value::Plain);
}

/// TOOLS: every tool's state and what decided it.
fn push_tools(info: &mut Info<'_>, view: &PolicyView, width: usize, theme: &Theme) {
    let (on, ask, off) = view.tool_counts();
    info.section("TOOLS", Some(&format!("{on} on · {ask} ask · {off} off")));
    info.text("per tool, before arguments", Value::Quiet);
    let name_width = view
        .tools
        .iter()
        .map(|tool| tool.name.width())
        .max()
        .unwrap_or(0)
        .min(width / 2);
    for tool in &view.tools {
        // Every state's glyph is the accent; the glyph tells them apart.
        let glyph = match tool.state {
            ToolPolicyState::On => "✓",
            ToolPolicyState::Ask => "?",
            ToolPolicyState::Off => "✗",
        };
        let detail = format!("{:<3}  {}", tool.state.label(), tool.decided_by);
        info.marked(
            (glyph, theme.colors.success),
            (&tool.name, name_width),
            &detail,
        );
    }
}

/// ALWAYS ALLOW, SESSION GRANTS and INTEGRATIONS.
fn push_lists(info: &mut Info<'_>, view: &PolicyView) {
    let ignored = (view.approval == ApprovalLevel::Strict).then_some("ignored at strict");
    info.section("ALWAYS ALLOW", ignored);
    info.items(&view.always_allow);
    info.section("SESSION GRANTS", None);
    info.items(&view.session_grants);
    info.section("INTEGRATIONS", None);
    info.items(&view.integrations);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::{AgentSummary, ToolPolicyView, UiCommand};
    use crate::mode_command::PermissionMode;
    use crate::{PaneTab, RecordsTab};
    use ratatui::style::Modifier;
    use ratatui::{backend::TestBackend, buffer::Buffer, Terminal};

    fn render(app: &mut App, width: u16, height: u16) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| crate::renderer::render(frame, app, &Theme::cyber()))
            .unwrap();
        terminal.backend().buffer().clone()
    }

    fn rows_of(buffer: &Buffer) -> Vec<String> {
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect()
            })
            .collect()
    }

    fn render_rows(app: &mut App, width: u16, height: u16) -> Vec<String> {
        rows_of(&render(app, width, height))
    }

    /// The style of the first cell of `needle` on screen.
    fn style_of(buffer: &Buffer, needle: &str) -> ratatui::style::Style {
        let rows = rows_of(buffer);
        let (y, row) = rows
            .iter()
            .enumerate()
            .find(|(_, row)| row.contains(needle))
            .unwrap_or_else(|| panic!("no {needle:?} in:\n{}", rows.join("\n")));
        let before = &row[..row.find(needle).unwrap()];
        let x = UnicodeWidthStr::width(before);
        buffer[(u16::try_from(x).unwrap(), u16::try_from(y).unwrap())].style()
    }

    fn tool(name: &str, state: ToolPolicyState, rule: &str) -> ToolPolicyView {
        ToolPolicyView {
            name: name.into(),
            state,
            decided_by: rule.into(),
        }
    }

    fn view(approval: ApprovalLevel) -> PolicyView {
        PolicyView {
            mode: PermissionMode::Agent,
            approval,
            policy_hash: "0123456789abcdef".into(),
            action_kinds: vec!["delegate".into(), "reason".into()],
            max_proposals: 8,
            capabilities: vec!["SpawnAgent".into(), "InvokeProcess".into()],
            capability_total: 12,
            scope: "all orgs, projects and agents".into(),
            tools: vec![
                tool(
                    "read_file",
                    ToolPolicyState::On,
                    "user_default.per_tool[read_file]=on",
                ),
                tool(
                    "write_file",
                    ToolPolicyState::Ask,
                    "user_default.fallback=ask",
                ),
                tool("git_push", ToolPolicyState::Off, "mode.plan"),
            ],
            always_allow: vec!["`cargo test` commands".into()],
            commands_confined: true,
            live_prompts: true,
            prompt_timeout_secs: 600,
            ..PolicyView::default()
        }
    }

    fn app_on_policies() -> App {
        let mut app = App::new();
        app.process_command(UiCommand::SetAgents(vec![AgentSummary {
            id: "aa".into(),
            name: "Lead".into(),
            ..AgentSummary::default()
        }]));
        app.process_command(UiCommand::SetActiveAgent("aa".into()));
        app.select_pane_tab(PaneTab::Records(RecordsTab::Policies));
        app
    }

    /// Turn the wheel over the Kernel panel down to the document's end.
    fn wheel_to_the_end(app: &mut App) {
        let panel = app.areas.records.expect("the Kernel panel is drawn");
        for _ in 0..40 {
            app.handle_mouse(crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: panel.x + 2,
                row: panel.y + 2,
                modifiers: crossterm::event::KeyModifiers::NONE,
            });
        }
    }

    #[test]
    fn the_tab_lists_status_capabilities_and_how_each_tool_resolves() {
        let mut app = app_on_policies();
        app.process_command(UiCommand::SetPolicies(view(ApprovalLevel::Ask)));
        let rows = render_rows(&mut app, 300, 50);
        let screen = rows.join("\n");
        assert!(screen.contains("POLICIES"), "{screen}");
        assert!(screen.contains("AGENT/ASK"), "{screen}");
        for section in [
            "STATUS",
            "CAPABILITIES  2/12",
            "TOOLS  1 on · 1 ask · 1 off",
        ] {
            assert!(screen.contains(section), "{section}\n{screen}");
        }
        assert!(screen.contains("0123456"), "{screen}");
        assert!(!screen.contains("0123456789"), "the hash is shortened");
        let write = rows.iter().find(|row| row.contains("write_file")).unwrap();
        assert!(write.contains('?') && write.contains("ask"), "{write}");
        assert!(write.contains("user_default.fallback=ask"), "{write}");
        let push = rows.iter().find(|row| row.contains("git_push")).unwrap();
        assert!(push.contains('✗') && push.contains("mode.plan"), "{push}");
        assert!(!screen.contains("⇧←→ tabs"), "no tab spells out its keys");

        // The panel is short: the last sections are further down.
        wheel_to_the_end(&mut app);
        let screen = render_rows(&mut app, 240, 50).join("\n");
        assert!(screen.contains("`cargo test` commands"), "{screen}");
        assert!(screen.contains("INTEGRATIONS"), "{screen}");
    }

    #[test]
    fn sections_and_the_info_cell_are_gray_and_only_flags_take_the_accent() {
        let theme = Theme::cyber();
        let mut app = app_on_policies();
        app.process_command(UiCommand::SetPolicies(view(ApprovalLevel::Yolo)));
        let buffer = render(&mut app, 240, 50);
        let status = style_of(&buffer, "STATUS");
        assert_eq!(
            status.fg,
            Some(theme.colors.list_secondary),
            "a list heading"
        );
        assert!(!status.add_modifier.contains(Modifier::BOLD));
        assert_eq!(
            style_of(&buffer, "YOLO │").fg,
            Some(theme.colors.muted),
            "yolo shows in its fact, not the header"
        );
        assert_eq!(style_of(&buffer, "yolo · ").fg, Some(theme.colors.success));
        assert_eq!(
            style_of(&buffer, "Approval").fg,
            Some(theme.colors.muted),
            "labels are muted"
        );
        assert_eq!(
            style_of(&buffer, "ask  user_default").fg,
            Some(theme.colors.muted),
            "a tool's state is not colored, only its glyph"
        );
    }

    #[test]
    fn host_access_reads_unconfined_and_is_flagged() {
        let theme = Theme::cyber();
        let mut app = app_on_policies();
        app.process_command(UiCommand::SetPolicies(PolicyView {
            host_access: true,
            ..view(ApprovalLevel::Yolo)
        }));
        let buffer = render(&mut app, 240, 50);
        let screen = rows_of(&buffer).join("\n");
        // The panel is narrow: a long fact is cut with an ellipsis.
        assert!(
            screen.contains("Commands  unconfined · commands"),
            "{screen}"
        );
        assert!(!screen.contains("confined to the folder"), "{screen}");
        assert_eq!(
            style_of(&buffer, "unconfined · ").fg,
            Some(theme.colors.success),
            "host access takes the flag's accent"
        );
    }

    #[test]
    fn the_host_access_text_names_what_it_reaches() {
        assert_eq!(
            commands_text(&PolicyView {
                host_access: true,
                commands_confined: true,
                ..PolicyView::default()
            }),
            HOST_ACCESS_TEXT
        );
        assert!(HOST_ACCESS_TEXT.contains("anything you can"));
    }

    #[test]
    fn without_host_access_yolo_still_reads_confined() {
        let mut app = app_on_policies();
        app.process_command(UiCommand::SetPolicies(view(ApprovalLevel::Yolo)));
        let screen = render_rows(&mut app, 240, 50).join("\n");
        assert!(screen.contains("confined to the folder"), "{screen}");
        assert!(!screen.contains("unconfined"), "{screen}");
    }

    #[test]
    fn strict_flags_the_always_allow_rules_as_ignored() {
        let mut app = app_on_policies();
        app.process_command(UiCommand::SetPolicies(view(ApprovalLevel::Strict)));
        let screen = render_rows(&mut app, 240, 50).join("\n");
        assert!(screen.contains("STRICT │"), "the header names the level");
        wheel_to_the_end(&mut app);
        let screen = render_rows(&mut app, 240, 50).join("\n");
        assert!(screen.contains("ignored at strict"), "{screen}");
    }

    #[test]
    fn an_agent_without_a_kernel_says_so() {
        let mut app = app_on_policies();
        let screen = render_rows(&mut app, 200, 30).join("\n");
        assert!(
            screen.contains("No kernel open for this agent."),
            "{screen}"
        );
    }

    #[test]
    fn sections_are_list_headings_with_no_blank_row_before_them() {
        let theme = Theme::cyber();
        let (lines, _) = policy_doc(&view(ApprovalLevel::Ask), 80, &theme);
        let rows: Vec<String> = lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect()
            })
            .collect();
        for title in [
            "STATUS",
            "CAPABILITIES",
            "TOOLS",
            "ALWAYS ALLOW",
            "SESSION GRANTS",
        ] {
            let at = rows
                .iter()
                .position(|row| row.starts_with(&format!("  {title}")))
                .unwrap_or_else(|| panic!("{title} in the facts' column: {rows:#?}"));
            let label = lines[at].spans.iter().find(|span| span.content == title);
            assert_eq!(
                label.map(|span| span.style),
                Some(crate::design::heading_text(&theme)),
                "{title}"
            );
            if at > 0 {
                assert!(
                    !rows[at - 1].trim().is_empty(),
                    "no blank row above {title}"
                );
            }
        }
        assert!(rows.iter().all(|row| !row.trim().is_empty()), "{rows:#?}");
    }
}

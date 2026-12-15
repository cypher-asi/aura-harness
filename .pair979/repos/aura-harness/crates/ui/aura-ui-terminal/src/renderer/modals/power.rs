//! The power menu and what follows it: the menu itself (the standard
//! menu component, below the window's top-right corner), force quit's
//! question, a stop going step by step, and a build check that failed.
//!
//! The menu is a popup, drawn with the others ([`render_menu`], called
//! from `popups`), so a front end paints it over the panels' title bars
//! instead of dropping the bars it overlaps. The dialogs after it are
//! modals, drawn here.

use super::super::text::wrap_words;
use super::with_notice;
use crate::app::{PowerItem, PowerStage};
use crate::components::menu::{self, place_menu};
use crate::components::{choice_line, MenuRow, Modal, ModalArea, Tone};
use crate::events::{PowerStop, StopStage};
use crate::renderer::context_menu::menu_hosting;
use crate::{App, Theme};
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::Frame;

/// Most error lines a failed check shows.
const MAX_ERROR_LINES: usize = 12;

/// Draw the power menu below the screen's top-right corner while it is
/// open, recording and returning where it went; `None` while it is not
/// open, or one of its dialogs shows instead.
pub(in crate::renderer) fn render_menu(
    frame: &mut Frame,
    app: &mut App,
    theme: &Theme,
) -> Option<Rect> {
    let Some(&PowerStage::Menu { selected }) = app.power_stage() else {
        return None;
    };
    let screen = frame.area();
    let rows: Vec<MenuRow> = PowerItem::ALL
        .iter()
        .map(|item| MenuRow::new(item.label()))
        .collect();
    let corner = Position::new(screen.right().saturating_sub(1), screen.y);
    let area = place_menu(corner, screen, &rows);
    menu::render_menu(frame, area, &rows, (selected, menu_hosting(app)), theme);
    app.set_power_area(Some(area));
    Some(area)
}

/// Draw the power menu's dialog, if one shows. The menu itself is a
/// popup ([`render_menu`]) and is left alone here.
pub(super) fn render(frame: &mut Frame, app: &mut App, theme: &Theme) -> Option<ModalArea> {
    let stage = app.power_stage()?.clone();
    let screen = frame.area();
    if let PowerStage::Menu { .. } = stage {
        return None;
    }
    app.set_power_area(None);
    let (modal, lines) = match stage {
        PowerStage::ConfirmForceQuit { .. } => confirm(theme),
        PowerStage::Stopping { stop, stage } => stopping(stop, &stage, theme),
        PowerStage::CheckFailed {
            stop,
            command,
            errors,
        } => {
            let modal = Modal::new("BUILD CHECK FAILED", theme).tone(Tone::Attention);
            let width = modal.body_width(screen).max(1);
            (modal, failed(stop, &command, &errors, width, theme))
        }
        PowerStage::Menu { .. } => return None,
    };
    let modal = with_notice(modal, app, theme);
    Some(modal.render(frame.buffer_mut(), screen, &lines))
}

fn text(content: impl Into<String>, color: Color) -> Line<'static> {
    Line::from(Span::styled(content.into(), Style::default().fg(color)))
}

/// Force quit's question.
fn confirm(theme: &Theme) -> (Modal<'_>, Vec<Line<'static>>) {
    let modal = Modal::new("FORCE QUIT", theme).tone(Tone::Attention);
    let lines = vec![
        text("Quit now, without stopping work", theme.colors.text),
        text("or checking the build?", theme.colors.text),
        Line::default(),
        choice_line('y', "Force quit", theme.colors.error),
        choice_line('n', "Back", theme.colors.muted),
    ];
    (modal, lines)
}

/// What `stop` will do once the build is checked.
const fn ending(stop: PowerStop) -> &'static str {
    match stop {
        PowerStop::Shutdown => "Quit",
        PowerStop::Restart => "Restart",
    }
}

/// The stop's steps: done, under way or waiting.
fn stopping<'t>(
    stop: PowerStop,
    stage: &StopStage,
    theme: &'t Theme,
) -> (Modal<'t>, Vec<Line<'static>>) {
    let title = match stop {
        PowerStop::Shutdown => "SHUTTING DOWN",
        PowerStop::Restart => "RESTARTING",
    };
    let (done, now, next) = (theme.colors.success, theme.colors.text, theme.colors.muted);
    let step = |mark: &str, label: String, color: Color| text(format!("{mark} {label}"), color);
    let mut lines = match stage {
        StopStage::Stopping { running } => {
            let label = match running {
                0 => "Stopping work".to_string(),
                1 => "Stopping work: 1 turn still ending".to_string(),
                n => format!("Stopping work: {n} turns still ending"),
            };
            vec![
                step("●", label, now),
                step("○", "Check the build".into(), next),
            ]
        }
        StopStage::Checking { command } => vec![
            step("✓", "Work stopped and saved".into(), done),
            step("●", format!("Checking the build: {command}"), now),
        ],
        StopStage::Stopped { .. } => vec![step("✓", "Work stopped and saved".into(), done)],
    };
    lines.push(step("○", ending(stop).into(), next));
    lines.push(Line::default());
    lines.push(choice_line('f', "Force quit", theme.colors.error));
    (Modal::new(title, theme), lines)
}

/// The failed check: its command, its errors, and the two ways on.
fn failed(
    stop: PowerStop,
    command: &str,
    errors: &[String],
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut lines = vec![
        text(format!("`{command}` failed:"), theme.colors.text),
        Line::default(),
    ];
    let error_lines = errors.iter().flat_map(|error| wrap_words(error, width));
    lines.extend(
        error_lines
            .take(MAX_ERROR_LINES)
            .map(|line| text(line, theme.colors.error)),
    );
    lines.push(Line::default());
    let quit = match stop {
        PowerStop::Shutdown => "Quit anyway",
        PowerStop::Restart => "Quit without restarting",
    };
    lines.push(choice_line('q', quit, theme.colors.warning));
    lines.push(choice_line(
        'c',
        "Cancel: reopen aura on the build it runs now",
        theme.colors.primary,
    ));
    lines
}

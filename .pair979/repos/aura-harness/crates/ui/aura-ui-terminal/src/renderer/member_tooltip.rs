//! A member's hosted placement marks, their tooltip and its startup status.

use super::hover_card;
use crate::app::MemberCardSpot;
use crate::components::RowCloud;
use crate::events::{AgentSummary, StartStep};
use crate::view::ItemCloud;
use crate::{App, Icon, Theme};
use ratatui::{layout::Rect, text::Line, Frame};

/// The hosted chip occupies the first icon slot. Keep the cloud's warning
/// and color, and don't reserve a slot for a pod the member doesn't own.
pub(super) fn member_marks(
    app: &App,
    member: &AgentSummary,
    cloud: Option<RowCloud<'_>>,
    theme: &Theme,
) -> Option<ItemCloud> {
    if app.member_runpod_label(member).is_none() {
        return cloud.map(|cloud| ItemCloud {
            text: cloud.text.to_owned(),
            color: cloud.color,
        });
    }
    let chip = Icon::Chip.hosted();
    let (text, color) = match cloud {
        // The placement column has three cells after its inset. Keep the
        // failure mark in the third instead of truncating it to an ellipsis.
        Some(cloud) if member.update_failed.is_some() => {
            let vm = Icon::Cloud.hosted();
            let warning = super::agents::UPDATE_FAILED_MARK;
            (format!("{chip}{vm}{warning}"), cloud.color)
        }
        Some(cloud) => (format!("{chip} {}", cloud.text.trim_end()), cloud.color),
        None => (chip.to_owned(), theme.colors.success),
    };
    Some(ItemCloud { text, color })
}

/// Show the GPU only over the chip, not over the member's code or name.
pub(super) fn render(
    frame: &mut Frame,
    app: &App,
    spot: MemberCardSpot<'_>,
    theme: &Theme,
) -> Option<Rect> {
    let label = app.member_runpod_label(spot.member)?;
    let columns = super::display_width(&label) + hover_card::FRAME_COLUMNS;
    let size = (
        u16::try_from(columns).unwrap_or(u16::MAX),
        hover_card::height_of(1),
    );
    let area = hover_card::left_of(frame.area(), (spot.row, spot.rows), size);
    hover_card::draw(frame, area, vec![Line::from(label)], app, theme);
    Some(area)
}

/// What a member starting on its cloud machine is doing: the step its
/// start panel is at, its place in the plan and for how long, those first
/// so a narrow row keeps them; else that it starts.
pub(super) fn starting_status(member: &AgentSummary) -> String {
    member
        .start_step
        .as_ref()
        .map_or_else(|| super::channel_side::STARTING.to_string(), step_status)
}

/// `Reconnecting 3/9 · Uploading build 42% · 18s`: what a start, a
/// reconnect or a node update is at, its place in the plan first, then
/// the step and how far it has got, then for how long.
pub(super) fn step_status(step: &StartStep) -> String {
    let title = if step.title.is_empty() {
        "Starting"
    } else {
        step.title.as_str()
    };
    let since = aura_core_types::time::now_ms().saturating_sub(step.since_ms);
    let elapsed = super::chat_panel::format_elapsed(std::time::Duration::from_millis(since));
    let percent = step
        .percent
        .map_or_else(String::new, |percent| format!(" {percent}%"));
    format!(
        "{title} {}/{} · {}{percent} · {elapsed}",
        step.index, step.total, step.label
    )
}

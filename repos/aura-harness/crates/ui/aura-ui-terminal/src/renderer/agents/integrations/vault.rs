//! The VAULT screen's list, in the Integrations app's place: a heading,
//! a row per entry, and "+ Add secret…" pinned under them; or the audit,
//! with "‹ Vault" pinned. No value is ever drawn: there is none here.
//!
//! ```text
//!  VAULT
//!  ●  integration.render-network
//!  ○  notes.pin
//!  +  Add secret…
//! ```
//!
//! An entry's dot: usable `Ok`, expiring `Busy` (warning), expired or
//! failing to reach cloud machines
//! `Failed`, not used in 90 days `Off`. The row under the pointer and
//! the row whose menu is open are lit.

use crate::app::{AgentsTab, HoverTarget, MenuTarget, PaneTab};
use crate::components::{format_ago, CellState, ListHeading, StatusDot, StatusIcon};
use crate::events::{VaultAuditRow, VaultEntryState, VaultEntryView};
use crate::renderer::agents::{new_row, row_mark, split_pinned};
use crate::renderer::chrome::Body;
use crate::view::{ListItem, ListRow, ListView};
use crate::{App, Theme};
use aura_core_types::time::now_ms;
use ratatui::{layout::Rect, Frame};

/// Draw the vault into `body`, the inside of the panel bordered by
/// `area`, recording where its rows went.
pub(super) fn render_vault(
    frame: &mut Frame,
    area: Rect,
    body: Rect,
    app: &mut App,
    theme: &Theme,
) {
    let (rows, pinned) = split_pinned(app, area, body);
    app.set_vault_areas(rows, pinned);
    // The heading takes the first row.
    let visible = usize::from(rows.height).saturating_sub(1);
    let first = app.sync_vault_scroll(visible);
    let list = if app.vault_shows_audit() {
        audit_list(app, (first, visible), theme)
    } else {
        entries_list(app, (first, visible), theme)
    };
    let tab = PaneTab::Agents(AgentsTab::Integrations);
    Body::new(area, rows)
        .with_pinned(pinned)
        .draw_list(frame, app, (tab, list), theme);
}

fn hovered(app: &App, index: usize) -> bool {
    app.hover() == Some(HoverTarget::IntegrationRow(index))
}

/// The entries from `first`, `visible` of them, under the heading.
fn entries_list(app: &App, (first, visible): (usize, usize), theme: &Theme) -> ListView {
    let menu_target = app.context_menu().map(|menu| &menu.target);
    let now = now_ms();
    let entries = app.vault_entries();
    let (loaded, persistent) = app.vault_loaded();
    let heading = if loaded && !persistent {
        "VAULT · THIS SESSION ONLY"
    } else {
        "VAULT"
    };
    let mut rows = vec![ListRow::Heading(ListHeading::plain(heading))];
    rows.extend(
        entries
            .iter()
            .enumerate()
            .skip(first)
            .take(visible)
            .map(|(index, entry)| {
                let menu = matches!(menu_target, Some(MenuTarget::VaultEntry(name)) if *name == entry.name);
                let state = CellState::of(false, hovered(app, index) || menu);
                ListRow::Item(entry_item(entry, state, now, theme))
            }),
    );
    let add = new_row(
        app,
        CellState::of(false, hovered(app, entries.len())),
        "Add secret…",
        theme,
    );
    let empty = if loaded {
        "No secrets yet."
    } else {
        "Loading…"
    };
    ListView {
        rows,
        first,
        total: entries.len() + 1,
        note: entries.is_empty().then(|| empty.to_owned()),
        pinned: Some(add),
        ..ListView::default()
    }
}

/// The shared dot for an entry's `state`.
pub(crate) const fn state_dot(state: VaultEntryState) -> StatusDot {
    match state {
        VaultEntryState::Ok => StatusDot::Ok,
        VaultEntryState::Expiring => StatusDot::Busy,
        VaultEntryState::Expired | VaultEntryState::DeliveryFailing => StatusDot::Failed,
        VaultEntryState::Unused => StatusDot::Off,
    }
}

/// An entry's item: its dot and name, then what it is, who may use it
/// and its fingerprint, muted. Nothing at the row's end, so the name
/// keeps the narrow panel's width.
fn entry_item(entry: &VaultEntryView, state: CellState, now: u64, theme: &Theme) -> ListItem {
    let dot = state_dot(entry.state);
    let icon = StatusIcon::new(dot.glyph(), dot.color(theme));
    ListItem {
        detail: Some(entry_detail(entry, now)),
        ..ListItem::new(state, icon, entry.name.clone())
    }
}

/// `token · render-network · all agents · never to cloud · used 3m ago ·
/// 3f9a0c12`.
pub(crate) fn entry_detail(entry: &VaultEntryView, now: u64) -> String {
    let integrations = if entry.integrations.is_empty() {
        "no integration".to_string()
    } else {
        entry.integrations.join(", ")
    };
    let used = entry.last_used_ms.map_or_else(
        || "never used".to_string(),
        |ms| format!("used {}", format_ago(ms, now)),
    );
    format!(
        "{} · {integrations} · {} · {} · {used} · {}",
        entry.kind.label().to_lowercase(),
        entry.access.describe(),
        entry.cloud.describe(),
        entry.fingerprint,
    )
}

/// The audit from `first`, `visible` rows of it, under its heading, with
/// "‹ Vault" pinned.
fn audit_list(app: &App, (first, visible): (usize, usize), theme: &Theme) -> ListView {
    let now = now_ms();
    let audit = app.vault_audit();
    let heading = match audit.and_then(|audit| audit.name.as_deref()) {
        Some(name) => format!("AUDIT · {name}"),
        None => "AUDIT · EVERY ENTRY".to_string(),
    };
    let audit_rows = audit.map_or(&[][..], |audit| audit.rows.as_slice());
    let mut rows = vec![ListRow::Heading(ListHeading::plain(heading))];
    rows.extend(
        audit_rows
            .iter()
            .skip(first)
            .take(visible)
            .map(|row| ListRow::Item(audit_item(row, now, theme))),
    );
    // The icons have no back arrow, and a new one would need new icon
    // data, so the mark stays a glyph, in the icon column and gray.
    let back = ListItem::new(
        CellState::of(false, hovered(app, audit_rows.len())),
        row_mark("‹", theme),
        "Vault",
    );
    ListView {
        rows,
        first,
        total: audit_rows.len() + 1,
        note: audit_rows
            .is_empty()
            .then(|| "Nothing recorded.".to_owned()),
        pinned: Some(back),
        ..ListView::default()
    }
}

/// An audit row: `!` on a refusal, the action and entry, then how long
/// ago, who did it and the fingerprints, muted.
fn audit_item(row: &VaultAuditRow, now: u64, theme: &Theme) -> ListItem {
    let icon = if row.action == "deny" {
        StatusIcon::new("!", theme.colors.error)
    } else {
        StatusIcon::new("·", theme.colors.muted)
    };
    let name = match &row.name {
        Some(entry) => format!("{} {entry}", row.action),
        None => row.action.clone(),
    };
    let mut detail = format!("{} · {}", format_ago(row.ms, now), row.principal);
    if let Some(more) = &row.detail {
        detail = format!("{detail} · {more}");
    }
    if row.count > 1 {
        detail = format!("{detail} · ×{}", row.count);
    }
    ListItem {
        detail: Some(detail),
        ..ListItem::new(CellState::of(false, false), icon, name)
    }
}

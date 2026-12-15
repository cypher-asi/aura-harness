//! INTEGRATIONS with an integration picked: its list in the left panel,
//! and in the main panel, from the top of the chat column down to the
//! footer, its page: the integration's name over zui's kit `FormPanel` of
//! its facts, settings, key, actions and Save and Cancel
//! (`app::apps::integrations::page`). No input, plan bar, queue or right
//! column, as a Settings page.
//!
//! ```text
//! ┌──────────────┐ ┌──────────────────────────────────────┐
//! │ INTEGRATIONS │ │ RUNPOD                               │
//! ├──────────────┤ ├──────────────────────────────────────┤
//! │ ●  GitHub    │ │ Status connected · API key           │
//! │▓●  Runpod   ▓│ │ › Most dollars an hour               │
//! │ ○  boxd      │ │     2.5                              │
//! │              │ │   API key                            │
//! │              │ │     stored · type a new one to …     │
//! │              │ │                       Cancel   Save  │
//! └──────────────┘ └──────────────────────────────────────┘
//! ```
//!
//! The form panel is laid out at the body's width and painted into its
//! cells (`zui_form`), scrolled by the wheel and so a focus moved shows.

use super::panel_themes::PanelThemes;
use super::shell::titled_panel;
use super::zui_form::{cells, field_cells, lay_out, paint_body, text_room};
use crate::app::form_modal::FormView;
use crate::app::{FieldId, PanelAreas};
use crate::{App, Pane, Theme};
use aura_ui_widgets::zui_look;
use ratatui::{layout::Rect, Frame};
use std::time::Instant;
use zui::kit::{FormPanel, FormPanelProps, ModalFocus, ModalState};
use zui::{Component, ViewCx};

/// Draw the agents panel in `swarm` and the page in the chat column
/// `main`, returning the page panel's body.
pub(super) fn render_integration_screen(
    frame: &mut Frame,
    (swarm, main): (Option<Rect>, Rect),
    app: &mut App,
    themes: &PanelThemes,
) -> Rect {
    app.set_panel_areas(PanelAreas {
        swarm,
        chat: Some(main),
        ..PanelAreas::default()
    });
    if let Some(swarm) = swarm {
        super::agents::render_agents_panel(frame, swarm, app, &themes.left);
    }
    render_page(frame, main, app, &themes.main)
}

/// The page panel in `area`: titled with the integration's name, the
/// form panel in its body. Returns the body.
fn render_page(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) -> Rect {
    let Some(title) = app
        .integration_page()
        .map(|page| page.form.kind.form().title())
    else {
        return area;
    };
    let Some((body, inner)) = titled_panel(frame, (Pane::Chat, area), &title, app, theme) else {
        return area;
    };
    if inner.width == 0 || inner.height == 0 {
        return body;
    }
    draw_form(frame, inner, app, theme);
    body
}

/// What the page draws from: its props, each text cut to its room, and
/// its modal state.
struct Drawn {
    view: FormView,
    panel: FormPanelProps,
    state: ModalState,
}

/// The page's form panel with each text in `room` columns.
fn page_props(app: &App, room: Option<usize>) -> Option<Drawn> {
    let page = app.integration_page()?;
    let form = page.form.kind.form();
    let view = app.view_of(&page.form, FieldId::Page, room);
    let panel = FormPanelProps {
        form: view.props.clone(),
        facts: form.facts(),
        changed: form.changed(),
    };
    Some(Drawn {
        view,
        panel,
        state: page.form.modal.clone(),
    })
}

/// The form panel of `drawn`, `width` cells wide, row `top` at the top.
fn laid(drawn: &Drawn, look: &zui::Theme, width: usize, top: u16) -> zui::Frame {
    let node = FormPanel::view(
        &drawn.panel,
        &drawn.state,
        &ViewCx::new(Instant::now(), look),
    );
    lay_out(&node, look, width, top)
}

/// Lay the form panel out in `inner`, scrolled, paint it, and record
/// where its text fields and its body went.
fn draw_form(frame: &mut Frame, inner: Rect, app: &mut App, theme: &Theme) {
    let look = zui_look::theme(theme);
    let width = usize::from(inner.width);
    let Some(whole) = page_props(app, None) else {
        return;
    };
    let room = text_room(&whole.view.props, &laid(&whole, &look, width, 0));
    let Some(drawn) = page_props(app, Some(room.unwrap_or(width))) else {
        return;
    };
    let top = scroll(app, &drawn, &laid(&drawn, &look, width, 0), inner.height);
    let shown = laid(&drawn, &look, width, top);
    paint_body(frame.buffer_mut(), inner, &shown, theme);
    for &(field, start) in &drawn.view.starts {
        let at = (field, start, FieldId::Page(field));
        if let Some(cells) = field_cells(&drawn.view.props, &shown, at, inner) {
            app.record_text_field(cells);
        }
    }
    if let Some(page) = app.integration_page_mut() {
        page.area = Some(inner);
        page.scroll = top;
        page.shown_focus = Some(drawn.state.focus);
        page.form.drawn = Some(crate::app::form_modal::DrawnForm {
            frame: shown,
            origin: (inner.x, inner.y),
        });
    }
}

/// The rows scrolled off the top: the page's own, within what there is
/// to show, moved so a focus that moved since last frame is in view.
/// `whole` is the panel laid out from its top, `rows` tall.
fn scroll(app: &App, drawn: &Drawn, whole: &zui::Frame, rows: u16) -> u16 {
    let Some(page) = app.integration_page() else {
        return 0;
    };
    let props = &drawn.panel.form;
    let height = cells(whole.bounds(&props.buttons_key()).bottom());
    let most = height.saturating_sub(rows);
    let top = page.scroll.min(most);
    let focus = drawn.state.focus;
    if page.shown_focus == Some(focus) {
        return top;
    }
    let key = match focus {
        ModalFocus::Field(index) => props.field_key(index),
        ModalFocus::Cancel | ModalFocus::Confirm => props.buttons_key(),
    };
    let bounds = whole.bounds(&key);
    let (y, bottom) = (cells(bounds.y), cells(bounds.bottom()));
    if y < top {
        y
    } else if bottom > top.saturating_add(rows) {
        bottom.saturating_sub(rows).min(most)
    } else {
        top
    }
}

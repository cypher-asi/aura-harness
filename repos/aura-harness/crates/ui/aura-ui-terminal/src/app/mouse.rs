//! The mouse: clicks, the wheel and hover, each sent to the panel under
//! the pointer.

use super::{contains, tab_at, App, AppState, DetailView, HoverTarget, Pane, RecordsTab};
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Position;

/// Rows a notch of the wheel scrolls a panel.
pub(super) const WHEEL_ROWS: usize = 3;

/// [`WHEEL_ROWS`], signed, for the lists.
#[allow(clippy::cast_possible_wrap)]
const WHEEL_DELTA: isize = WHEEL_ROWS as isize;

impl App {
    pub fn panel_at(&self, column: u16, row: u16) -> Option<Pane> {
        if contains(self.areas.swarm, column, row) {
            Some(Pane::Agents)
        } else if contains(self.areas.records, column, row) {
            Some(Pane::Records)
        } else if contains(self.areas.sandbox, column, row) {
            Some(Pane::Side)
        } else if contains(self.areas.chat, column, row) {
            Some(Pane::Chat)
        } else {
            None
        }
    }

    /// Clickable item under the pointer, if it is over one.
    #[must_use]
    pub(crate) const fn hover(&self) -> Option<HoverTarget> {
        self.hover
    }

    /// Forget what the pointer was over, as when it left the window or
    /// went on to what the front end handles itself (the desktop's chat):
    /// what it lit goes back to rest, the drawers under the chat and the
    /// plan bar included, and the context card closes. Returns whether
    /// anything was lit.
    pub fn clear_hover(&mut self) -> bool {
        let before = self.pointer_look();
        self.hover = None;
        self.keep_context_card_with_hover();
        self.drop_todo_drawer_hover();
        self.drop_queue_hover();
        self.drop_plan_bar_hover();
        before != self.pointer_look()
    }

    /// Handle a mouse event: the wheel scrolls the panel under the pointer,
    /// or the input box's text while it has more rows than the box shows,
    /// clicking an agent row switches to it, clicking a record shows it
    /// over the chat panel, and clicking a
    /// sandbox row selects it and opens or closes a directory, or shows a
    /// file over the chat panel.
    /// Dragging with the left button selects text inside the panel the
    /// drag started in and copies it when the button is released; in the
    /// chat panel, unless it shows the graph or an image, holding the
    /// pointer past its top or bottom scrolls it (see [`Self::tick`]), and
    /// the wheel scrolls it under the selection. A press on a panel's
    /// scrollbar, the chat's or any other's, takes hold of it instead, and
    /// dragging then scrolls what the panel shows.
    /// Moving over a clickable item highlights it until the pointer leaves.
    ///
    /// Returns whether the screen may look different: false for a move or
    /// a drag that left the highlight and the selection as they were.
    pub fn handle_mouse(&mut self, mouse: MouseEvent) -> bool {
        let pointing = matches!(mouse.kind, MouseEventKind::Moved | MouseEventKind::Drag(_));
        let before = self.pointer_look();
        self.mouse_placing_menu(mouse);
        self.keep_context_card_with_hover();
        !pointing || before != self.pointer_look()
    }

    pub(super) fn mouse(&mut self, mouse: MouseEvent) {
        if self.mouse_taken_first(mouse) || self.input_drag_mouse(mouse) || self.pty_mouse(mouse) {
            return;
        }
        let Some(mouse) = self.route_wheel(mouse) else {
            return;
        };
        if self.mouse_on_chrome(mouse) {
            return;
        }
        match mouse.kind {
            MouseEventKind::Drag(MouseButton::Left) => {
                self.panel_drag(mouse.column, mouse.row);
            }
            MouseEventKind::Up(MouseButton::Left) => self.panel_release(mouse.column, mouse.row),
            MouseEventKind::Moved => self.panel_hover_at(mouse.column, mouse.row),
            _ => self.mouse_on_panel(mouse),
        }
    }

    /// What takes the event before anything on screen: the modal on top,
    /// the stop button, the placement switch, a sign-in prompt, and an
    /// open context menu. Returns whether one took it.
    fn mouse_taken_first(&mut self, mouse: MouseEvent) -> bool {
        // The modal takes every event whole: a press that closes it must
        // not also land on what is under it.
        if let Some(modal) = self.modal() {
            self.modal_mouse(modal, mouse);
            return true;
        } else if self.text_field_mouse_first(mouse) || self.mouse_before_panels(mouse) {
            return true;
        }
        if self.context_menu.is_none() && self.context_card_mouse(mouse) {
            return true;
        }
        // An open context menu takes the click instead, as it may cover
        // the button.
        let free = self.context_menu.is_none();
        if free && (self.click_stop_button(mouse) || self.click_attach_button(mouse)) {
            return true;
        }
        if self.context_menu.is_none()
            && (self.click_placement_switch(mouse) || self.click_footer_button(mouse))
        {
            return true;
        }
        if self.state() != AppState::Idle && self.state() != AppState::Processing {
            if !self.prompt_mouse(mouse) {
                self.release_pointer();
            }
            return true;
        }
        if self.context_menu_mouse(mouse.kind, mouse.column, mouse.row) {
            self.hover = None;
            return true;
        }
        false
    }

    /// The side column's toggle, the queue, the plan bar, the to-do
    /// drawer, the bench panel, right clicks and the panels' scrollbars.
    /// Returns whether one took the event.
    fn mouse_on_chrome(&mut self, mouse: MouseEvent) -> bool {
        let (column, row) = (mouse.column, mouse.row);
        if mouse.kind == MouseEventKind::Down(MouseButton::Left)
            && self.click_context_ring(column, row)
        {
            return true;
        }
        if mouse.kind == MouseEventKind::Down(MouseButton::Left)
            && contains(self.areas.side_toggle, column, row)
        {
            self.toggle_side_column();
            self.clear_selection();
            self.hover = self.hover_target(column, row);
            return true;
        }
        if self.queue_mouse(mouse.kind, column, row)
            || self.plan_bar_mouse(mouse.kind, column, row)
            || self.review_bar_mouse(mouse.kind, column, row)
            || self.todo_drawer_mouse(mouse.kind, column, row)
            || self.bench_panel_mouse(mouse.kind, column, row)
            || self.status_line_mouse(mouse.kind, column, row)
            || self.middle_click_paste(mouse)
        {
            self.hover = None;
            return true;
        }
        if mouse.kind == MouseEventKind::Down(MouseButton::Right) && self.right_click(column, row) {
            return true;
        }
        if self.scrollbar_mouse(mouse.kind, column, row) {
            self.hover = self.hover_target(column, row);
            return true;
        }
        false
    }

    /// Dragging with the left button moves a project or the flow view, or
    /// extends the selection.
    pub(super) fn drag_left(&mut self, mouse: MouseEvent) {
        // What a selection is dragged over stays lit as it was pressed.
        if self.select.selecting.is_none() {
            self.hover = None;
        }
        if self.drag_project(mouse.row)
            || self.drag_channel(mouse.row)
            || self.drag_flow(mouse.column, mouse.row)
            || self.drag_swarm(mouse.column, mouse.row)
        {
            return;
        }
        let at = Position::new(mouse.column, mouse.row);
        if let Some(selection) = self
            .select
            .selection
            .as_mut()
            .filter(|_| self.select.selecting.is_some())
        {
            selection.extend_to(at);
            self.select.selecting = Some(at);
            self.drag_selection_to(at);
        }
    }

    /// Releasing the left button drops a project or the flow view, or
    /// ends the selection.
    pub(super) fn release_left(&mut self, mouse: MouseEvent) {
        if self.release_project() || self.release_channel() {
            self.hover = self.hover_target(mouse.column, mouse.row);
            return;
        }
        if self.release_flow() || self.release_swarm() {
            return;
        }
        if self.select.selecting.take().is_some() {
            self.finish_selection(mouse.column, mouse.row);
        }
        self.hover = self.hover_target(mouse.column, mouse.row);
    }

    /// A left press on the input box clears the screen's selection; keys
    /// go to the input wherever the pointer is. On the text it puts the
    /// cursor there or selects (`input_pointer`), on an image's token it
    /// opens the image, and elsewhere in the box it drops the input's
    /// selection. A front end that draws the text placed the cursor or
    /// selected before it passed the press on, so that stays. Returns
    /// whether the press was on the box.
    pub(in crate::app) fn press_input(&mut self, mouse: MouseEvent) -> bool {
        let pressed = mouse.kind == MouseEventKind::Down(MouseButton::Left)
            && contains(self.areas.input, mouse.column, mouse.row);
        if !pressed {
            return false;
        }
        self.clear_selection();
        let hosted = self.hosted_input().is_some();
        let placed = !self.click_input_token(mouse.column, mouse.row)
            && (hosted || self.press_input_cells(mouse));
        if !placed {
            self.input.selection = None;
        }
        true
    }

    /// The wheel over the input box or a panel, or a press on the input
    /// box or a panel.
    fn mouse_on_panel(&mut self, mouse: MouseEvent) {
        if self.scroll_input(mouse) {
            return;
        } else if self.press_input(mouse) {
            self.hover = self.hover_target(mouse.column, mouse.row);
            return;
        }
        let Some(panel) = self.panel_at(mouse.column, mouse.row) else {
            return;
        };
        match mouse.kind {
            MouseEventKind::ScrollUp
            | MouseEventKind::ScrollDown
            | MouseEventKind::ScrollLeft
            | MouseEventKind::ScrollRight => self.wheel_panel(panel, mouse),
            MouseEventKind::Down(MouseButton::Left) if self.on_notice(mouse.column, mouse.row) => {
                self.hover = None;
            }
            MouseEventKind::Down(MouseButton::Left) => self.press_panel(panel, mouse),
            _ => self.hover = self.hover_target(mouse.column, mouse.row),
        }
    }

    /// Whether a screen cell is on the notice under the lowest right
    /// panel, or the border raised over it: the panel's rows there are
    /// hidden, so they take no hover, press or menu. The wheel still
    /// scrolls the panel.
    pub(super) fn on_notice(&self, column: u16, row: u16) -> bool {
        contains(self.areas.notice, column, row)
    }

    /// The wheel over `panel` scrolls the detail view, the flow view or
    /// the panel.
    fn wheel_panel(&mut self, panel: Pane, mouse: MouseEvent) {
        let step = WHEEL_ROWS;
        let over_detail = panel == Pane::Chat && self.detail.view.is_some();
        if matches!(
            mouse.kind,
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
        ) && !self.wheel_keeps_selection(panel)
        {
            self.clear_selection();
        }
        match mouse.kind {
            MouseEventKind::ScrollUp if over_detail => self.scroll_detail_up(step),
            MouseEventKind::ScrollDown if over_detail => self.scroll_detail_down(step),
            _ if panel == Pane::Chat && self.flow.is_open() => {
                self.clear_selection();
                self.scroll_flow(mouse.kind, mouse.modifiers, step);
            }
            // SWARM's rows scroll, and its graph pans.
            _ if panel == Pane::Chat && self.swarm.is_open() => {
                self.wheel_swarm(mouse.kind, mouse.modifiers);
            }
            // Lists scroll their rows and keep their highlight.
            MouseEventKind::ScrollUp => self.wheel_panel_rows(panel, -WHEEL_DELTA),
            MouseEventKind::ScrollDown => self.wheel_panel_rows(panel, WHEEL_DELTA),
            _ => {}
        }
        // The hover stays put: rows scrolling under a still pointer don't move it.
    }

    /// A left press opens an image or copies code in the chat panel, or
    /// starts a selection and clicks what is under it in `panel`; a side
    /// or Record panel's row or link clicks on the release instead
    /// (`App::press_or_hold`). The keys stay with the input.
    fn press_panel(&mut self, panel: Pane, mouse: MouseEvent) {
        let (column, row) = (mouse.column, mouse.row);
        // A copy button takes the press before what it is drawn on, so a
        // copy never also folds the heading under it.
        if self.press_copy_button(column, row) {
            self.clear_selection();
            self.hover = self.hover_target(column, row);
            return;
        }
        if panel == Pane::Chat
            && (self.remove_attachment_at(column, row) || self.open_image_at(column, row))
        {
            self.clear_selection();
            self.hover = None;
            return;
        }
        // A code block's copy button stays lit while it shows the check.
        if panel == Pane::Chat && self.copy_code_at(column, row) {
            self.clear_selection();
            self.hover = self.hover_target(column, row);
            return;
        }
        self.start_selection(panel, Position::new(column, row));
        match panel {
            Pane::Agents => {
                if !self.press_project(column, row) && !self.press_channel(column, row) {
                    self.panel_press_at(panel, column, row);
                }
            }
            Pane::Side | Pane::Records => self.press_or_hold(panel, column, row),
            Pane::Chat => self.click_chat_panel(column, row),
        }
        self.hover = self.hover_target(column, row);
    }

    /// Start selecting text in `panel` at `at`, if it has selectable text.
    fn start_selection(&mut self, panel: Pane, at: Position) {
        self.select.selection = self.new_selection(panel, at);
        self.select.selecting = self.select.selection.is_some().then_some(at);
    }

    /// A left click in the chat panel: its close, expand and tab buttons,
    /// the graph, a thread or merge, the log, the flow view or the bench.
    fn click_chat_panel(&mut self, column: u16, row: u16) {
        if self.detail_close_at(column, row) {
            self.close_chat_view();
            self.clear_selection();
        } else if contains(self.areas.chat_expand, column, row) {
            self.toggle_chat_expanded();
            self.clear_selection();
        } else if self.click_chat_tabs(column, row) {
            self.clear_selection();
        } else if self.detail.view == Some(DetailView::Graph) {
            self.click_graph(column, row);
        } else if self.play_open_media() {
            // A media file's card is all the view shows: a click on it plays.
            self.clear_selection();
        } else if self.click_over_chat(column, row)
            || (self.detail.view.is_none()
                && ((self.log.is_open() && self.click_log(column, row))
                    || (self.flow.is_open() && self.click_flow(column, row))
                    || (self.swarm.is_open() && self.click_swarm(column, row))
                    || (self.bench_draws_center() && self.click_bench(column, row))))
        {
            self.clear_selection();
        }
    }

    /// A left press on the input box's stop button cancels the running
    /// turn, as Ctrl+C does. Returns whether the press was on it.
    fn click_stop_button(&mut self, mouse: MouseEvent) -> bool {
        let pressed = mouse.kind == MouseEventKind::Down(MouseButton::Left)
            && self.is_busy()
            && contains(self.areas.input_stop, mouse.column, mouse.row);
        if !pressed {
            return false;
        }
        self.cancel();
        self.clear_selection();
        self.hover = None;
        true
    }

    /// Clickable item at a screen cell, using the areas from the last frame.
    pub(super) fn hover_target(&self, column: u16, row: u16) -> Option<HoverTarget> {
        if self.on_notice(column, row) {
            return None;
        }
        if self.on_context_card(column, row) {
            return Some(HoverTarget::ContextRing);
        }
        // A copy button lights itself, not the heading or row under it.
        if let Some(key) = self.copy_button_at(column, row).map(|spot| spot.key) {
            return Some(HoverTarget::CopyButton(key));
        }
        if self.on_agent_tabs(column, row) {
            return self.agent_tab_at(column, row).map(HoverTarget::AgentTab);
        }
        if let Some(target) = self.hovered_chat_tab(column, row) {
            return Some(target);
        }
        if self.detail_close_at(column, row) {
            return Some(HoverTarget::CloseDetail);
        }
        if let Some(target) = self.hovered_button(column, row) {
            return Some(target);
        }
        if let Some(target) = self.hovered_agents_panel(column, row) {
            return Some(target);
        }
        if contains(self.areas.record_tabs, column, row) {
            return tab_at(self.areas.record_tabs, column, row, RecordsTab::layout)
                .map(HoverTarget::RecordTab);
        }
        if let Some(target) = self.hovered_record_row(column, row) {
            return Some(target);
        }
        if let Some(target) = self.hovered_swarm(column, row) {
            return Some(target);
        }
        if let Some(target) = self.hovered_inbox_or_memory(column, row) {
            return Some(target);
        }
        if let Some(target) = self
            .workflow_panel_hover(column, row)
            .or_else(|| self.hovered_side_panel(column, row))
        {
            return Some(target);
        }
        self.image_at(column, row)
            .or_else(|| {
                self.code_copy_at(column, row)
                    .map(|hit| HoverTarget::CopyCode(hit.line))
            })
            .or_else(|| self.hovered_link(column, row))
            .or_else(|| self.hovered_activity(column, row))
    }

    /// A row of the Record panel's KERNEL or MEMBERS tab at a cell.
    fn hovered_record_row(&self, column: u16, row: u16) -> Option<HoverTarget> {
        self.record_row_at(column, row)
            .map(HoverTarget::RecordRow)
            .or_else(|| self.member_row_at(column, row).map(HoverTarget::MemberRow))
    }

    /// The chat's expand button, the input's stop button, the context
    /// ring, the placement switch, the approval button or the side panel
    /// toggle at a cell.
    fn hovered_button(&self, column: u16, row: u16) -> Option<HoverTarget> {
        if contains(self.areas.chat_expand, column, row) {
            return Some(HoverTarget::ExpandChat);
        }
        if contains(self.areas.input_attach, column, row) {
            return Some(HoverTarget::AttachButton);
        }
        if contains(self.areas.input_stop, column, row) {
            return Some(HoverTarget::StopTurn);
        }
        if contains(self.context_ring_button(), column, row) {
            return Some(HoverTarget::ContextRing);
        }
        if self.on_placement_switch(column, row) {
            return Some(HoverTarget::PlacementSwitch);
        }
        if let Some(target) = self.footer_button_at(column, row) {
            return Some(target);
        }
        contains(self.areas.side_toggle, column, row).then_some(HoverTarget::SideToggle)
    }

    fn record_row_at(&self, column: u16, row: u16) -> Option<usize> {
        let rows = self
            .areas
            .record_rows
            .filter(|&rows| contains(Some(rows), column, row))?;
        let index = self.records.scroll + usize::from(row - rows.y);
        (index < self.records.items.len()).then_some(index)
    }

    /// Clicking a record highlights it and shows it over the chat panel.
    pub(super) fn click_record_row(&mut self, column: u16, row: u16) {
        if let Some(index) = self.record_row_at(column, row) {
            self.records.selected = index;
            self.open_detail(DetailView::Record);
        }
    }

    pub(super) fn hovered_activity(&self, column: u16, row: u16) -> Option<HoverTarget> {
        if self.detail.view.is_some() {
            return None;
        }
        self.toggle_row_at(column, row)
            .map(|toggle| HoverTarget::Activity(toggle.target))
    }
}

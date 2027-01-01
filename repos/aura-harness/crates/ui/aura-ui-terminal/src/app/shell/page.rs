//! What Profile, Dev and Settings show: a list of areas in the left panel and
//! the chosen area's page of rows in the main panel, and what working a
//! row does.
//!
//! A page is a list of [`PageRow`]s: headings, read-only facts, and
//! controls. Only controls can be picked; the arrow keys and the pointer
//! skip the rest. Each app builds its rows from what the UI already holds
//! every time they are drawn or worked, so a page never shows a stale
//! value.

use super::{App, ShellApp};
use crate::components::Value;

/// Which of the two panels takes the arrow keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ScreenFocus {
    /// The list of areas in the left panel
    #[default]
    List,
    /// The chosen area's page
    Page,
}

/// Which way a choice steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// The next value: Enter, Space, a click, or Right
    Next,
    /// The value before: Left
    Back,
}

/// What a control row does when worked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowAction {
    /// Ask for the ZID email and password on the input line, on Home
    SignIn,
    /// Sign out of ZID
    SignOut,
    /// Print what `/whoami` prints in the chat, on Home
    AccountDetails,
    /// Link a plan of the provider named by its `/login` id, as `/login
    /// <provider>` does, on Home
    LinkPlan(&'static str),
    /// Grok's masked sign-in field and its actions on the Plans page.
    GrokCode,
    SubmitGrok,
    CancelGrok,
    /// Ask before removing one linked account, or cancel the request.
    RemovePlan(usize),
    /// Confirm the account by stable link id before dispatch.
    ConfirmRemovePlan(usize),
    /// Bring Settings › Models to the front
    OpenModelSettings,
    /// Check the linked account at this index.
    RefreshPlan(usize),
    /// Day or night mode
    Night,
    /// How the panels' tabs are drawn
    TabStyle,
    /// One top-level panel's border lines
    PanelBorder(aura_ui::BorderPanel),
    /// Whether the terminal's font draws Carbon's icons
    IconFont,
    /// Open the model selector
    Model,
    /// Step the thinking level
    Thinking,
    /// Step where `claude/*` calls go once the plan's limit is reached
    PlanFallback,
    /// Step the work mode of the agent on screen
    Mode,
    /// Step the approval level of the agent on screen
    Approval,
    /// Show the POLICIES tab, on Home
    Policies,
    /// Ring the terminal bell
    Bell,
    /// Desktop notifications
    DesktopNotify,
    /// How long a turn runs before it alerts when it finishes
    NotifyAfter,
    /// Share this app with the user's phone (the phone link)
    PhoneLink,
}

/// What kind of row it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowKind {
    /// A non-interactive spacer between groups.
    Gap,
    /// A group's name, drawn as a `ListHeading` (which writes it in
    /// capitals)
    Heading,
    /// A fact that can't be changed here
    Info,
    /// A row that does something when worked
    Control(RowAction),
}

/// One row of a page: a label, and a value said after it. The renderer
/// draws it as a shared list item, the label its name and the value its
/// detail, the tone a status dot in its icon column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PageRow {
    pub(crate) label: String,
    pub(crate) value: String,
    pub(crate) tone: Value,
    pub(crate) kind: RowKind,
}

impl PageRow {
    pub(crate) fn gap() -> Self {
        Self {
            kind: RowKind::Gap,
            ..Self::heading("")
        }
    }

    pub(crate) fn heading(label: &str) -> Self {
        Self {
            label: label.to_string(),
            value: String::new(),
            tone: Value::Quiet,
            kind: RowKind::Heading,
        }
    }

    pub(crate) fn info(label: &str, value: impl Into<String>) -> Self {
        Self {
            label: label.to_string(),
            value: value.into(),
            tone: Value::Plain,
            kind: RowKind::Info,
        }
    }

    pub(crate) fn control(label: &str, value: impl Into<String>, action: RowAction) -> Self {
        Self {
            label: label.to_string(),
            value: value.into(),
            tone: Value::Plain,
            kind: RowKind::Control(action),
        }
    }

    /// This row with its value in `tone`, shown as its status dot.
    pub(crate) const fn tone(mut self, tone: Value) -> Self {
        self.tone = tone;
        self
    }

    /// The action of a control row.
    pub(crate) const fn action(&self) -> Option<RowAction> {
        match self.kind {
            RowKind::Control(action) => Some(action),
            RowKind::Gap | RowKind::Heading | RowKind::Info => None,
        }
    }
}

/// A control row that turns something on or off, its value `on` or
/// `off`, with the accent dot while on.
pub(crate) fn on_off_row(label: &str, on: bool, action: RowAction) -> PageRow {
    PageRow::control(label, if on { "on" } else { "off" }, action).tone(Value::flag_if(on))
}

impl App {
    /// The names of the areas of the app in front, in the left panel's
    /// order; none on Home.
    pub(crate) fn shell_area_names(&self) -> &'static [&'static str] {
        match self.shell.app {
            ShellApp::Home | ShellApp::Notes => &[],
            ShellApp::Profile => super::super::profile::AREAS,
            ShellApp::Dev => super::super::dev::AREAS,
            ShellApp::Settings => super::super::settings::SettingsArea::NAMES,
        }
    }

    /// The rows of the area picked in the app in front.
    pub(crate) fn shell_page_rows(&self) -> Vec<PageRow> {
        let Some(screen) = self.shell_screen() else {
            return Vec::new();
        };
        match self.shell.app {
            // Features is the release feed, drawn by its own component,
            // not rows of a page.
            ShellApp::Home | ShellApp::Notes | ShellApp::Dev => Vec::new(),
            ShellApp::Profile => self.profile_rows(screen.area),
            ShellApp::Settings => self.settings_rows(screen.area),
        }
    }

    /// Work `action`, stepping a choice `step`.
    pub(crate) fn run_row_action(&mut self, action: RowAction, step: Step) {
        let pending = self.account.pending_unlink.take();
        match action {
            RowAction::GrokCode => {}
            RowAction::SubmitGrok => self.send_grok_code(false),
            RowAction::CancelGrok => self.send_grok_code(true),
            RowAction::RemovePlan(at) if step == Step::Next => {
                if let Some(plan) = self.account.linked.get(at) {
                    if pending.as_ref() != Some(&plan.id) {
                        self.account.pending_unlink = Some(plan.id.clone());
                    }
                }
            }
            RowAction::ConfirmRemovePlan(at) if step == Step::Next => {
                if let Some(plan) = self.account.linked.get(at) {
                    if pending.as_ref() == Some(&plan.id) && !plan.id.is_empty() {
                        if plan.provider_id == "grok" {
                            self.pending.grok = Default::default();
                        }
                        self.send_command_event(crate::events::UiEvent::Unlink(format!(
                            "{} {}",
                            plan.provider_id, plan.id
                        )));
                    }
                }
            }
            RowAction::RemovePlan(_) | RowAction::ConfirmRemovePlan(_) => {}
            RowAction::SignIn
            | RowAction::SignOut
            | RowAction::AccountDetails
            | RowAction::LinkPlan(_)
            | RowAction::OpenModelSettings => {
                self.run_account_action(action);
            }
            RowAction::RefreshPlan(at) => {
                if step == Step::Next {
                    if let Some(plan) = self.account.linked.get(at) {
                        self.refresh_usage(plan.id.clone());
                    }
                }
            }
            _ => self.run_setting(action, step),
        }
        self.request_redraw();
    }

    /// The indexes of the rows that can be picked on the page shown.
    pub(crate) fn pickable_rows(&self) -> Vec<usize> {
        self.shell_page_rows()
            .iter()
            .enumerate()
            .filter(|(_, row)| row.action().is_some())
            .map(|(index, _)| index)
            .collect()
    }

    /// Pick area `area` of the app in front, its page from the top.
    pub(crate) fn pick_shell_area(&mut self, area: usize) {
        if self.on_plans_page() && area != 1 {
            self.leave_grok_sign_in();
        }
        self.account.pending_unlink = None;
        let count = self.shell_area_names().len();
        if let Some(screen) = self.shell_screen_mut() {
            if area < count && screen.area != area {
                screen.area = area;
                screen.row = 0;
            }
        }
        self.show_billing();
        self.request_redraw();
    }

    /// Work the row `row` of the page shown, when it is a control, and
    /// keep it picked.
    pub(crate) fn work_shell_row(&mut self, row: usize, step: Step) {
        let Some(action) = self.shell_page_rows().get(row).and_then(PageRow::action) else {
            return;
        };
        if let Some(screen) = self.shell_screen_mut() {
            screen.row = row;
            screen.focus = ScreenFocus::Page;
        }
        self.run_row_action(action, step);
    }
}

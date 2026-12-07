//! Profile › Billing: the page's state on `App`, when it loads, and the
//! session's answers (`UiCommand::Billing`). The page itself is the
//! widgets' `Billing` zui component, drawn by `renderer/shell/billing.rs`
//! from [`App::billing_body`]; [`summary`] turns the session's snapshot
//! into its texts.
//!
//! # When it loads
//!
//! * Billing coming into view loads it when nothing is loaded, the last
//!   load is [`RELOAD_AFTER`] old or more, or the last one failed.
//! * `r` loads it again.
//! * A change of who is signed in forgets it, and loads it again if the
//!   page is in view.
//! * While a load is under way the last page loaded stays on screen; an
//!   answer that comes when no load is under way is dropped.
//!
//! The plan's subscribe, manage and cancel buttons are [`actions`].

pub(crate) mod actions;
mod keys;
pub(crate) mod summary;

#[cfg(test)]
mod action_tests;
#[cfg(test)]
pub(crate) mod tests;

use super::BILLING_AREA;
use crate::app::shell::{ScreenFocus, ShellApp, ShellHover};
use crate::app::App;
use crate::components::billing::BillingBody;
use crate::events::{
    BillingRequest, BillingScope, BillingSnapshot, BillingUpdate, UiEvent, ZosAccountView,
};
use actions::PlanActionsState;
use std::time::{Duration, Instant};

/// How old a loaded page may be before coming into view loads it again.
pub(crate) const RELOAD_AFTER: Duration = Duration::from_secs(60);

/// A page that loaded, and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Loaded {
    pub(crate) snapshot: Box<BillingSnapshot>,
    pub(crate) at: Instant,
}

/// Where the page's read stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum BillingState {
    /// Never asked for, or forgotten
    #[default]
    Idle,
    /// Asked for; the last page loaded, if any, still shows
    Loading(Option<Loaded>),
    /// Loaded
    Loaded(Loaded),
    /// Nobody is signed in to zOS
    SignedOut,
    /// The read failed: why
    Failed(String),
}

impl BillingState {
    /// Whether coming into view at `now` loads the page.
    pub(crate) fn needs_load(&self, now: Instant) -> bool {
        match self {
            Self::Idle | Self::SignedOut | Self::Failed(_) => true,
            Self::Loading(_) => false,
            Self::Loaded(loaded) => now.saturating_duration_since(loaded.at) >= RELOAD_AFTER,
        }
    }

    /// The page loaded last, if one shows.
    const fn shown(&self) -> Option<&Loaded> {
        match self {
            Self::Loading(Some(loaded)) | Self::Loaded(loaded) => Some(loaded),
            _ => None,
        }
    }
}

/// The page: its read and how far it is scrolled.
#[derive(Debug, Default)]
pub(crate) struct BillingPage {
    pub(crate) scope: BillingScope,
    pub(crate) state: BillingState,
    /// Rows scrolled off the top; the renderer keeps it in range
    pub(crate) scroll: u16,
    /// The plan's subscribe, manage and cancel buttons
    pub(crate) actions: PlanActionsState,
}

impl App {
    /// Whether Profile › Billing is the page in front.
    pub(crate) fn is_billing_page(&self) -> bool {
        self.shell.app == ShellApp::Profile && self.shell.profile.area == BILLING_AREA
    }

    /// Billing came into view: load it if it needs it.
    pub(crate) fn show_billing(&mut self) {
        if self.is_billing_page() && self.shell.billing.state.needs_load(Instant::now()) {
            self.load_billing();
        }
    }

    /// Ask the session for the page, keeping the last one on screen.
    pub(crate) fn load_billing(&mut self) {
        let shown = self.shell.billing.state.shown().cloned();
        self.shell.billing.state = BillingState::Loading(shown);
        self.send_command_event(UiEvent::Billing(
            self.shell.billing.scope.clone(),
            BillingRequest::Load,
        ));
        self.request_redraw();
    }

    /// The session's answer to a load; dropped when none is under way.
    pub(crate) fn billing_update(&mut self, generation: u64, update: BillingUpdate) {
        if generation != self.shell.billing.scope.generation {
            return;
        }
        if let BillingUpdate::Action { action, outcome } = update {
            self.billing_action_update(action, outcome);
            return;
        }
        if !matches!(self.shell.billing.state, BillingState::Loading(_)) {
            return;
        }
        self.shell.billing.state = match update {
            BillingUpdate::Loaded(snapshot) => BillingState::Loaded(Loaded {
                snapshot,
                at: Instant::now(),
            }),
            BillingUpdate::SignedOut => BillingState::SignedOut,
            BillingUpdate::Failed { message } => BillingState::Failed(message),
            // Taken above.
            BillingUpdate::Action { .. } => return,
        };
        self.request_redraw();
    }

    /// Forget the page when who is signed in changes from what the UI
    /// holds to `user` and `zos`, loading it again if it is in view.
    pub(crate) fn note_sign_in(&mut self, user: Option<&str>, zos: Option<&ZosAccountView>) {
        let was = &self.shell.billing.scope;
        let session = zos.map(|z| (z.user_id.clone(), z.signed_in_at_ms));
        if was.user.as_deref() == user && was.session == session {
            return;
        }
        self.shell.billing = BillingPage {
            scope: BillingScope {
                generation: was.generation + 1,
                user: user.map(str::to_owned),
                session,
            },
            ..BillingPage::default()
        };
        // The new identity is applied after this returns; the load reads
        // the session's token, which already changed.
        self.show_billing();
    }

    /// The snapshot on screen, if a page shows.
    pub(crate) fn shown_billing(&self) -> Option<&BillingSnapshot> {
        self.shell
            .billing
            .state
            .shown()
            .map(|loaded| &*loaded.snapshot)
    }

    /// What the page shows now.
    pub(crate) fn billing_body(&self) -> BillingBody {
        match &self.shell.billing.state {
            BillingState::Idle | BillingState::Loading(None) => BillingBody::Loading,
            BillingState::Loading(Some(loaded)) | BillingState::Loaded(loaded) => {
                let mut page = summary::summary(&loaded.snapshot);
                let focused = self.shell.profile.focus == ScreenFocus::Page;
                let hovered = match self.shell.hover {
                    Some(ShellHover::Row(index)) => Some(index),
                    _ => None,
                };
                page.plan.actions =
                    self.billing_plan_actions(&loaded.snapshot.subscription, focused, hovered);
                BillingBody::Loaded(Box::new(page))
            }
            BillingState::SignedOut => BillingBody::SignedOut,
            BillingState::Failed(why) => BillingBody::Failed(why.clone()),
        }
    }

    /// Rows the page is scrolled down by.
    pub(crate) const fn billing_scroll(&self) -> u16 {
        self.shell.billing.scroll
    }

    /// Keep the page scrolled `top` rows down, as the renderer drew it.
    pub(crate) fn set_billing_scroll(&mut self, top: u16) {
        self.shell.billing.scroll = top;
    }

    /// Scroll the page `rows` down (up when negative).
    pub(crate) fn scroll_billing(&mut self, rows: i32) {
        let scroll = i32::from(self.shell.billing.scroll).saturating_add(rows);
        self.shell.billing.scroll = u16::try_from(scroll.max(0)).unwrap_or(u16::MAX);
        self.request_redraw();
    }
}

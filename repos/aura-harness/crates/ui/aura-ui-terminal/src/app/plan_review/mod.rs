//! Plans waiting for the user's review in a channel (`/plan <request>` in
//! its coordinator's chat), as the hub last sent them
//! ([`ChannelCommand::PlanReviews`](crate::events::ChannelCommand)), and
//! what the user does with them in the coordinator's chat.
//!
//! The review bar above the input (`renderer::review_bar`) lists them,
//! newest first, each with four buttons:
//!
//! - **Open plan** shows the plan as a document over the chat.
//! - **Edit** puts the plan, as a person reads it, in the input
//!   ([`edit`]): Enter proceeds with the edits, Esc stops editing.
//! - **Proceed** builds it as written.
//! - **Cancel** asks first, by arming: a second press cancels it, which
//!   archives its member; any other button disarms it.
//!
//! Proceed, Edit and Cancel do nothing while the member revises its plan.
//! A typed "proceed" (or "go ahead", "implement" and the like) or
//! `/build [CODE]` in the coordinator's chat proceeds too, when one plan
//! waits or CODE names one ([`App::typed_review_go`]).

mod edit;

pub(crate) use edit::ReviewEdit;

use super::{App, DetailView, NotificationType};
use crate::app::plan_doc::PlanDoc;
use crate::events::{PlanDecision, PlanReviewAnswer, PlanReviewView, UiEvent};
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::layout::Rect;
use std::collections::HashMap;
use std::path::Path;

/// What a button of the review bar does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReviewAction {
    Open,
    Edit,
    Proceed,
    Cancel,
}

impl ReviewAction {
    /// Every button, in the order the bar draws them.
    pub(crate) const ALL: [Self; 4] = [Self::Open, Self::Edit, Self::Proceed, Self::Cancel];

    /// The button's label.
    #[must_use]
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Open => "Open plan",
            Self::Edit => "Edit",
            Self::Proceed => "Proceed",
            Self::Cancel => "Cancel",
        }
    }

    /// Whether the button acts while the member revises its plan.
    #[must_use]
    pub(crate) const fn while_revising(self) -> bool {
        matches!(self, Self::Open)
    }
}

/// Each channel's plans waiting for review, and the bar's state.
#[derive(Debug, Default)]
pub(crate) struct PlanReviews {
    /// Newest first, by channel id
    by_channel: HashMap<String, Vec<PlanReviewView>>,
    /// Where the bar drew each button last frame, with its member's hex id
    buttons: Vec<(Rect, String, ReviewAction)>,
    /// The member whose Cancel was pressed once, waiting for a second
    armed: Option<String>,
    /// The plan the input holds for editing
    pub(super) editing: Option<ReviewEdit>,
}

impl App {
    /// Keep `reviews`, every plan waiting for review in channel
    /// `channel_id`; none forgets the channel's. An edit or an armed
    /// Cancel of a plan no longer waiting ends.
    pub(in crate::app) fn set_plan_reviews(
        &mut self,
        channel_id: String,
        mut reviews: Vec<PlanReviewView>,
    ) {
        reviews.sort_by_key(|review| std::cmp::Reverse(review.at_ms));
        if reviews.is_empty() {
            self.plan_reviews.by_channel.remove(&channel_id);
        } else {
            self.plan_reviews.by_channel.insert(channel_id, reviews);
        }
        let waits = |member: &str| {
            self.plan_reviews
                .by_channel
                .values()
                .flatten()
                .any(|review| review.member == member)
        };
        if (self.plan_reviews.armed.as_deref()).is_some_and(|member| !waits(member)) {
            self.plan_reviews.armed = None;
        }
        let edited = self.plan_reviews.editing.as_ref().map(ReviewEdit::member);
        if edited.is_some_and(|member| !waits(member)) {
            self.stop_review_edit();
        }
    }

    /// The plans waiting for review in the channel whose coordinator's
    /// chat is on screen, newest first; none in any other chat.
    #[must_use]
    pub(crate) fn chat_plan_reviews(&self) -> &[PlanReviewView] {
        self.coordinated_channel()
            .and_then(|channel| self.plan_reviews.by_channel.get(&channel.id))
            .map_or(&[], Vec::as_slice)
    }

    /// The member whose Cancel waits for a second press, if any.
    #[must_use]
    pub(crate) fn armed_review_cancel(&self) -> Option<&str> {
        self.plan_reviews.armed.as_deref()
    }

    /// Record where the bar drew its buttons this frame.
    pub(crate) fn set_review_buttons(&mut self, buttons: Vec<(Rect, String, ReviewAction)>) {
        self.plan_reviews.buttons = buttons;
    }

    /// Take a mouse event aimed at the bar: a left press on a button
    /// does what it says. Returns whether the bar used it.
    pub(super) fn review_bar_mouse(&mut self, kind: MouseEventKind, column: u16, row: u16) -> bool {
        if kind != MouseEventKind::Down(MouseButton::Left) {
            return false;
        }
        let hit = (self.plan_reviews.buttons.iter())
            .find(|(area, _, _)| super::contains(Some(*area), column, row))
            .map(|(_, member, action)| (member.clone(), *action));
        let Some((member, action)) = hit else {
            return false;
        };
        self.clear_selection();
        self.review_action(&member, action);
        true
    }

    /// Do `action` to the plan of `member` waiting in the chat on screen.
    pub(crate) fn review_action(&mut self, member: &str, action: ReviewAction) {
        let Some(review) = self.chat_review(member).cloned() else {
            return;
        };
        if action != ReviewAction::Cancel {
            self.plan_reviews.armed = None;
        }
        if review.revising && !action.while_revising() {
            self.review_notice(format!("{} is revising its plan: wait for it", review.code));
            return;
        }
        match action {
            ReviewAction::Open => self.open_review_plan(&review),
            ReviewAction::Edit => self.start_review_edit(&review),
            ReviewAction::Proceed => {
                self.send_review(&review, PlanDecision::Proceed { edited: None });
            }
            ReviewAction::Cancel => self.cancel_review(&review),
        }
    }

    /// The plan of `member` waiting in the chat on screen.
    fn chat_review(&self, member: &str) -> Option<&PlanReviewView> {
        self.chat_plan_reviews()
            .iter()
            .find(|review| review.member == member)
    }

    /// Show `review`'s plan as a document over the chat.
    fn open_review_plan(&mut self, review: &PlanReviewView) {
        let doc = PlanDoc::parse(&review.text, Path::new(&review.path), &review.path);
        self.open_detail(DetailView::Plan(Box::new(doc)));
    }

    /// Cancel: the first press arms it, the second sends it.
    fn cancel_review(&mut self, review: &PlanReviewView) {
        if self.plan_reviews.armed.as_deref() == Some(review.member.as_str()) {
            self.plan_reviews.armed = None;
            self.send_review(review, PlanDecision::Cancel);
            return;
        }
        self.plan_reviews.armed = Some(review.member.clone());
        self.review_notice(format!(
            "Press Cancel again to cancel {}'s plan: nothing is built and the member is archived",
            review.code
        ));
    }

    /// Tell the hub the user's `decision` on `review`.
    pub(super) fn send_review(&mut self, review: &PlanReviewView, decision: PlanDecision) {
        let Some(coordinator) = self.coordinated_channel().map(|c| c.coordinator_id.clone()) else {
            return;
        };
        let said = match &decision {
            PlanDecision::Proceed { edited: Some(_) } => "Proceeding with your edits",
            PlanDecision::Proceed { edited: None } => "Proceeding: the plan is built now",
            PlanDecision::Cancel => "Plan cancelled",
        };
        self.try_send_event(UiEvent::ReviewPlan(PlanReviewAnswer {
            coordinator,
            member: review.member.clone(),
            decision,
        }));
        self.notifications
            .show(Some((said.to_string(), NotificationType::Success)));
    }

    fn review_notice(&mut self, text: String) {
        self.notifications
            .show(Some((text, NotificationType::Warning)));
    }

    /// `text`, typed in a coordinator's chat with plans waiting for
    /// review, when it says go: a bare "proceed", "go ahead", "implement"
    /// and the like, or `/build [CODE]`. Proceeds with the one plan
    /// waiting, or the one CODE names; with several and no CODE, asks
    /// which. Returns whether `text` was taken.
    pub(crate) fn typed_review_go(&mut self, text: &str) -> bool {
        if self.chat_plan_reviews().is_empty() {
            return false;
        }
        let code = match text.trim().strip_prefix("/build") {
            Some(rest) if rest.is_empty() || rest.starts_with(char::is_whitespace) => rest.trim(),
            Some(_) => return false,
            None if super::slash::is_go_phrase(text) => "",
            None => return false,
        };
        let reviews = self.chat_plan_reviews();
        let named: Vec<&PlanReviewView> = reviews
            .iter()
            .filter(|review| code.is_empty() || review.code.eq_ignore_ascii_case(code))
            .collect();
        match named.as_slice() {
            [review] => {
                let member = review.member.clone();
                self.review_action(&member, ReviewAction::Proceed);
            }
            [] => self.review_notice(format!("No plan of {code} waits for your review")),
            _ => {
                let codes: Vec<&str> = named.iter().map(|review| review.code.as_str()).collect();
                let codes = codes.join(", ");
                self.review_notice(format!("Several plans wait ({codes}): type /build CODE"));
            }
        }
        true
    }
}

//! Editing a plan waiting for review in the input, as a queued message is
//! edited (`queue_panel::edit`): the input's draft is set aside, the plan
//! goes in as a person reads it, Enter proceeds with the edits and Esc
//! puts the draft back.

use super::super::queue_panel::Draft;
use super::super::App;
use crate::app::plan_doc::PlanDoc;
use crate::events::{PlanDecision, PlanReviewView};
use crate::terminal::KeyResult;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::path::Path;

/// A plan waiting for review that the input holds for editing.
#[derive(Debug)]
pub(crate) struct ReviewEdit {
    /// The member whose plan it is (hex id)
    member: String,
    /// Its code, for the input's title
    code: String,
    /// The text the edit started from: unchanged, nothing was edited
    original: String,
    /// What the input held before
    draft: Draft,
}

impl ReviewEdit {
    pub(crate) fn member(&self) -> &str {
        &self.member
    }
}

/// `review`'s plan as a person reads and edits it: its title, overview,
/// todos and body, without the frontmatter the plan tools keep.
#[must_use]
pub(crate) fn editable_plan(review: &PlanReviewView) -> String {
    let doc = PlanDoc::parse(&review.text, Path::new(&review.path), &review.path);
    let mut out = format!("# {}\n", doc.title.trim());
    if !doc.overview.trim().is_empty() {
        out.push_str(&format!("\n{}\n", doc.overview.trim()));
    }
    if !doc.todos.is_empty() {
        out.push_str("\n## Todos\n\n");
        for todo in &doc.todos {
            out.push_str(&format!("- {}\n", todo.content.trim()));
        }
    }
    if !doc.body.trim().is_empty() {
        out.push_str(&format!("\n{}\n", doc.body.trim()));
    }
    // The cursor ends on the last line, not under it.
    out.trim_end().to_string()
}

impl App {
    /// Put `review`'s plan in the input for editing, keeping what was
    /// typed there for afterwards.
    pub(super) fn start_review_edit(&mut self, review: &PlanReviewView) {
        self.stop_review_edit();
        self.cancel_queue_edit();
        let original = editable_plan(review);
        let draft = self.take_draft(original.clone());
        self.input.slash_dismissed = true;
        self.plan_reviews.editing = Some(ReviewEdit {
            member: review.member.clone(),
            code: review.code.clone(),
            original,
            draft,
        });
    }

    /// Stop editing, putting back the draft the edit set aside.
    pub(in crate::app) fn stop_review_edit(&mut self) {
        if let Some(edit) = self.plan_reviews.editing.take() {
            self.restore_draft(edit.draft);
        }
    }

    /// The code of the member whose plan the input holds, for its title.
    #[must_use]
    pub(crate) fn review_edit_code(&self) -> Option<&str> {
        self.plan_reviews
            .editing
            .as_ref()
            .map(|edit| edit.code.as_str())
    }

    /// Proceed with the plan as the input holds it: edited, or as written
    /// when nothing changed, then put the draft back.
    fn finish_review_edit(&mut self) {
        let Some(edit) = self.plan_reviews.editing.take() else {
            return;
        };
        let text = std::mem::take(&mut self.input.text);
        self.restore_draft(edit.draft);
        let Some(review) = self.chat_review(&edit.member).cloned() else {
            return;
        };
        let edited = (text.trim() != edit.original.trim() && !text.trim().is_empty())
            .then(|| text.trim().to_string());
        self.send_review(&review, PlanDecision::Proceed { edited });
    }

    /// Keys while the input holds a plan for editing: Enter proceeds, Esc
    /// stops editing. `None` for the keys the input edits with.
    pub(in crate::app) fn handle_review_edit_key(&mut self, key: KeyEvent) -> Option<KeyResult> {
        self.plan_reviews.editing.as_ref()?;
        match key.code {
            KeyCode::Esc => self.stop_review_edit(),
            KeyCode::Enter if !key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.finish_review_edit();
            }
            _ => return None,
        }
        Some(KeyResult::continue_running())
    }
}

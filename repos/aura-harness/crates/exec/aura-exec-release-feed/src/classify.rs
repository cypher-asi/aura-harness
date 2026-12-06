//! Asking a model what a landing is, and reading its answer.

use crate::input::LandingInput;
use crate::landing::Landing;
use async_trait::async_trait;
use aura_context_prompts::auxiliary::release_note::{
    release_note_user_prompt, ReleaseNoteInput, RELEASE_NOTE_SYSTEM_PROMPT,
};
use aura_core_types::release_feed::ReleaseKind;
use serde::Deserialize;
use std::time::Duration;

/// Longest title kept, in characters.
pub const MAX_TITLE: usize = 80;
/// Longest summary kept, in characters.
pub const MAX_SUMMARY: usize = 400;
/// Longest area kept, in characters.
pub const MAX_AREA: usize = 40;

/// A model the release feed asks. The app implements it with a kernel's
/// model gateway, so every call is recorded; tests with a stub.
#[async_trait]
pub trait LandingClassifier: Send + Sync {
    /// The model's reply to `system` and `user`, as text.
    ///
    /// # Errors
    /// The model can't be reached, refuses or fails.
    async fn ask(&self, system: &str, user: String) -> Result<String, ClassifyError>;

    /// The model it asks now, for the record.
    fn model(&self) -> String;
}

/// What a model said a landing is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Classified {
    /// Its kind
    pub kind: ReleaseKind,
    /// A short title a user can read
    pub title: String,
    /// One or two sentences for the user
    pub summary: String,
    /// The app or part it touches
    pub area: String,
}

/// Why a landing could not be classified by a model.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClassifyError {
    /// The model couldn't be reached or failed.
    #[error("model failed: {0}")]
    Unavailable(String),
    /// It took longer than its limit.
    #[error("model took longer than {0} s")]
    TimedOut(u64),
    /// Its answer isn't a valid release note.
    #[error("invalid answer: {0}")]
    Invalid(String),
}

impl ClassifyError {
    /// A few words for a fallback record's reason. Never the reply.
    #[must_use]
    pub fn reason(&self) -> String {
        match self {
            Self::Unavailable(_) => "model failed".to_string(),
            Self::TimedOut(_) => "model timed out".to_string(),
            Self::Invalid(why) => format!("invalid answer: {why}"),
        }
    }
}

/// What `classifier` says `landing` is, read from `input`, within `limit`.
///
/// # Errors
/// The model failed, took longer than `limit` or gave no valid answer.
pub async fn classify(
    classifier: &dyn LandingClassifier,
    landing: &Landing,
    input: &LandingInput,
    limit: Duration,
) -> Result<Classified, ClassifyError> {
    let body = input.body();
    let prompt = release_note_user_prompt(&ReleaseNoteInput {
        branch: landing.branch.as_deref().unwrap_or_default(),
        pr_title: if input.title().is_empty() {
            &landing.subject
        } else {
            input.title()
        },
        pr_body: &body,
        commit_bodies: &input.bodies,
        fragments: &input.fragments,
        diff_stat: &input.diff_stat,
    });
    let asked = classifier.ask(RELEASE_NOTE_SYSTEM_PROMPT, prompt);
    let reply = tokio::time::timeout(limit, asked)
        .await
        .map_err(|_| ClassifyError::TimedOut(limit.as_secs()))??;
    parse_reply(&reply)
}

/// The answer as the model gives it, before it is checked.
#[derive(Debug, Deserialize)]
struct Answer {
    kind: String,
    title: String,
    summary: String,
    area: String,
}

/// The release note in `reply`: its first JSON object with `kind`,
/// `title`, `summary` and `area`, also inside a code fence, checked.
///
/// # Errors
/// [`ClassifyError::Invalid`] when there is none, or it breaks a rule:
/// an unknown kind, or a title, summary or area empty or too long.
pub fn parse_reply(reply: &str) -> Result<Classified, ClassifyError> {
    let answer = reply
        .match_indices('{')
        .find_map(|(at, _)| first_object(reply.get(at..)?))
        .ok_or_else(|| ClassifyError::Invalid("no JSON object".to_string()))?;
    let kind = answer
        .kind
        .parse::<ReleaseKind>()
        .map_err(|_| ClassifyError::Invalid("unknown kind".to_string()))?;
    Ok(Classified {
        kind,
        title: checked("title", &answer.title, MAX_TITLE)?,
        summary: checked("summary", &answer.summary, MAX_SUMMARY)?,
        area: checked("area", &answer.area, MAX_AREA)?.to_lowercase(),
    })
}

/// The [`Answer`] `text` starts with, if it starts with one.
fn first_object(text: &str) -> Option<Answer> {
    let mut values = serde_json::Deserializer::from_str(text).into_iter::<Answer>();
    values.next()?.ok()
}

/// `text` trimmed, without a trailing period on a title, when it is 1 to
/// `max` characters.
fn checked(field: &str, text: &str, max: usize) -> Result<String, ClassifyError> {
    let mut text = text.trim();
    if field == "title" {
        text = text.trim_end_matches('.').trim_end();
    }
    let len = text.chars().count();
    if len == 0 {
        return Err(ClassifyError::Invalid(format!("empty {field}")));
    }
    if len > max {
        return Err(ClassifyError::Invalid(format!("{field} too long")));
    }
    Ok(text.to_string())
}

#[cfg(test)]
mod tests;

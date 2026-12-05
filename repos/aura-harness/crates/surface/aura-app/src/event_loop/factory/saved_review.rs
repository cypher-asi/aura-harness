//! A plan-only task's review as the inbox's file keeps it
//! ([`super::saved`]), so a plan waiting for the user's review still waits
//! after a restart.

use super::flow::{Review, ReviewMark, ReviewedPlan};
use aura_core_types::AgentId;
use serde::{Deserialize, Serialize};

/// Where the review stood, as the file says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum SavedReviewState {
    Requested,
    Waiting,
    Approved,
}

/// The plan under review, as the file keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SavedReviewedPlan {
    pub path: String,
    pub name: String,
    /// The plan file; empty when it didn't fit the file's budget
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub at_ms: u64,
    #[serde(default)]
    pub channel_id: String,
}

/// A plan-only task's review, as the file keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SavedReview {
    pub state: SavedReviewState,
    /// Hex id of the coordinator that handed the work out
    pub coordinator: String,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub plan: Option<SavedReviewedPlan>,
}

/// What the file keeps of `mark`, its plan's text only within `budget`
/// bytes, which it uses up.
pub(crate) fn saved_review(mark: ReviewMark, budget: &mut usize) -> SavedReview {
    let plan = mark.plan.map(|plan| {
        let fits = plan.text.len() <= *budget;
        let text = if fits { plan.text } else { String::new() };
        *budget -= text.len();
        SavedReviewedPlan {
            path: plan.path,
            name: plan.name,
            text,
            at_ms: plan.at_ms,
            channel_id: plan.channel_id,
        }
    });
    SavedReview {
        state: match mark.review {
            Review::Requested => SavedReviewState::Requested,
            Review::Waiting => SavedReviewState::Waiting,
            Review::Approved => SavedReviewState::Approved,
        },
        coordinator: mark.coordinator.to_hex(),
        subject: mark.subject,
        plan,
    }
}

/// The review `saved` keeps; `None` when its coordinator can't be read.
pub(crate) fn review_of(saved: SavedReview) -> Option<ReviewMark> {
    let coordinator = AgentId::from_hex(&saved.coordinator).ok()?;
    Some(ReviewMark {
        review: match saved.state {
            SavedReviewState::Requested => Review::Requested,
            SavedReviewState::Waiting => Review::Waiting,
            SavedReviewState::Approved => Review::Approved,
        },
        coordinator,
        subject: saved.subject,
        plan: saved.plan.map(|plan| ReviewedPlan {
            path: plan.path,
            name: plan.name,
            text: plan.text,
            at_ms: plan.at_ms,
            channel_id: plan.channel_id,
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(text: &str) -> ReviewMark {
        ReviewMark {
            review: Review::Waiting,
            coordinator: AgentId::generate(),
            subject: "Login".to_string(),
            plan: Some(ReviewedPlan {
                path: ".aura/plans/login.plan.md".to_string(),
                name: "Login".to_string(),
                text: text.to_string(),
                at_ms: 7,
                channel_id: "c1".to_string(),
            }),
        }
    }

    #[test]
    fn a_review_round_trips_through_the_file() {
        let mark = mark("---\nname: Login\n---\n");
        let mut budget = 100;
        let saved = saved_review(mark.clone(), &mut budget);
        assert_eq!(budget, 100 - "---\nname: Login\n---\n".len());
        let json = serde_json::to_string(&saved).unwrap();
        let read: SavedReview = serde_json::from_str(&json).unwrap();
        assert_eq!(review_of(read), Some(mark));
    }

    #[test]
    fn a_plan_past_the_budget_keeps_its_path_without_its_text() {
        let mut budget = 3;
        let saved = saved_review(mark("a long plan"), &mut budget);
        assert_eq!(budget, 3);
        let plan = saved.plan.unwrap();
        assert!(plan.text.is_empty());
        assert_eq!(plan.path, ".aura/plans/login.plan.md");
    }
}

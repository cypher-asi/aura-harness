//! Plan-only work: `/plan <request>` in a coordinator's chat hands the
//! request out as usual, but the member's plan waits for the user's review
//! instead of being built right away.
//!
//! ```text
//! Planning ─plan written─> Reviewing ─user proceeds─> Building (as written)
//!    ^                        │    └─user edits──────> Planning (Approved):
//!    └── a turn revises it ───┘                        its rewrite is built
//! ```
//!
//! # Invariants
//!
//! * Only the user starts the build of a reviewed plan ([`Flows::approve`],
//!   or "implement" typed in the member's own chat). No turn of the member
//!   leaves `Reviewing` for `Building` on its own.
//! * A turn that revises a plan under review and writes none leaves the
//!   plan waiting as it was, whether the turn ended well or not.
//! * The mark goes with the flow: leaving the flow, or starting the build,
//!   drops it.

use super::{locked, Flows, Next, Stage, TurnEnd};
use aura_core_types::AgentId;
use std::collections::HashSet;
use std::sync::atomic::Ordering;

/// Where plan-only work stands with its review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Review {
    /// Its first plan goes to the user for review
    Requested,
    /// A plan of it waits for review, or its member revises it
    Waiting,
    /// The user approved an edited version: the plan its member rewrites
    /// from it is built
    Approved,
}

/// A plan waiting for review, as the user reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReviewedPlan {
    /// Workspace-relative path of the plan file
    pub path: String,
    /// The plan's title
    pub name: String,
    /// The whole plan file
    pub text: String,
    /// When it came for review, in Unix milliseconds
    pub at_ms: u64,
    /// The channel it waits in
    pub channel_id: String,
}

/// Plan-only work's review: who asked for it, and the plan it waits with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReviewMark {
    pub review: Review,
    /// The coordinator that handed the work out
    pub coordinator: AgentId,
    /// What the work is about
    pub subject: String,
    /// The plan under review, once there is one
    pub plan: Option<ReviewedPlan>,
}

/// What a turn's end needs to know of the review ([`advance_reviewed`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ReviewAt {
    Requested,
    Waiting,
    /// Approved with edits: the plan at this path is built if the rewrite
    /// writes none
    Approved(String),
}

/// [`super::advance`] for plan-only work under `review`: a plan written
/// for review waits for it, a turn that revises it without a new plan
/// leaves it waiting, and an approved rewrite that wrote no plan builds
/// the approved one. Anything else goes as for any work.
pub(crate) fn advance_reviewed(
    stage: Option<Stage>,
    end: TurnEnd<'_>,
    review: Option<&ReviewAt>,
) -> (Option<Stage>, Next) {
    let Some(review) = review else {
        return super::advance(stage, end);
    };
    if stage != Some(Stage::Planning) || end.shipped {
        return super::advance(stage, end);
    }
    match (review, end.wrote_plan) {
        (ReviewAt::Requested | ReviewAt::Waiting, Some(plan)) if end.ok => {
            (Some(Stage::Reviewing), Next::AwaitReview(plan.to_string()))
        }
        (ReviewAt::Waiting, None) => (Some(Stage::Reviewing), Next::Normal),
        (ReviewAt::Approved(plan), None) if end.ok && !end.asked => {
            (Some(Stage::Building), Next::Build(plan.clone()))
        }
        _ => super::advance(stage, end),
    }
}

impl Flows {
    /// The UI's reviews changed: [`Flows::review_generation`] goes up.
    pub(super) fn review_changed(&self) {
        self.review_generation.fetch_add(1, Ordering::Relaxed);
    }

    /// A count that goes up with every change of any review.
    pub(crate) fn review_generation(&self) -> u64 {
        self.review_generation.load(Ordering::Relaxed)
    }

    /// Whether any review changed since the last call: the UI's are sent
    /// again then.
    pub(crate) fn take_review_change(&self) -> bool {
        let now = self.review_generation();
        self.review_sent.swap(now, Ordering::Relaxed) != now
    }

    /// Note `channels` as those whose reviews the UI was sent; returns
    /// those it was sent before.
    pub(crate) fn swap_review_channels(&self, channels: HashSet<String>) -> HashSet<String> {
        std::mem::replace(&mut *locked(&self.review_channels), channels)
    }

    /// `agent`'s review, if its work is plan-only.
    pub(crate) fn review_of(&self, agent: AgentId) -> Option<ReviewMark> {
        locked(&self.reviews).get(&agent).cloned()
    }

    /// Every review with a plan, oldest id first, with whether its member
    /// revises it (its plan isn't waiting at `Reviewing` now).
    pub(crate) fn reviews(&self) -> Vec<(AgentId, ReviewMark, bool)> {
        let marks: Vec<(AgentId, ReviewMark)> = locked(&self.reviews)
            .iter()
            .filter(|(_, mark)| mark.plan.is_some())
            .map(|(agent, mark)| (*agent, mark.clone()))
            .collect();
        let mut reviews: Vec<(AgentId, ReviewMark, bool)> = marks
            .into_iter()
            .map(|(agent, mark)| {
                let revising = self.stage(agent) != Some(Stage::Reviewing);
                (agent, mark, revising)
            })
            .collect();
        reviews.sort_by_cached_key(|(agent, _, _)| agent.to_hex());
        reviews
    }

    /// `agent` was handed plan-only work by `coordinator`, about
    /// `subject`: the plan it writes waits for the user's review.
    pub(crate) fn request_review(&self, agent: AgentId, coordinator: AgentId, subject: &str) {
        let mark = ReviewMark {
            review: Review::Requested,
            coordinator,
            subject: subject.to_string(),
            plan: None,
        };
        locked(&self.reviews).insert(agent, mark);
        self.review_changed();
    }

    /// The plan `agent` wrote for review is `plan`, as the user reads it.
    pub(crate) fn set_reviewed(&self, agent: AgentId, plan: ReviewedPlan) {
        if let Some(mark) = locked(&self.reviews).get_mut(&agent) {
            mark.plan = Some(plan);
        }
        self.review_changed();
    }

    /// The user approved `agent`'s plan under review, `edited` or as
    /// written. As written, it is built next; edited, its member rewrites
    /// it first and the rewrite is built. Returns the plan's path; `None`
    /// when no plan of `agent` waits for review.
    pub(crate) fn approve(&self, agent: AgentId, edited: bool) -> Option<String> {
        let path = {
            let mut stages = self.stages();
            let stage = stages.get_mut(&agent).filter(|s| **s == Stage::Reviewing)?;
            let mut reviews = locked(&self.reviews);
            let mark = reviews.get_mut(&agent)?;
            let path = mark.plan.as_ref()?.path.clone();
            if edited {
                *stage = Stage::Planning;
                mark.review = Review::Approved;
            } else {
                *stage = Stage::Building;
                reviews.remove(&agent);
            }
            path
        };
        if !edited {
            locked(&self.plans).insert(agent, path.clone());
        }
        self.review_changed();
        Some(path)
    }

    /// What `agent`'s turn end needs to know of its review.
    pub(super) fn review_at(&self, agent: AgentId) -> Option<ReviewAt> {
        let reviews = locked(&self.reviews);
        let mark = reviews.get(&agent)?;
        Some(match mark.review {
            Review::Requested => ReviewAt::Requested,
            Review::Waiting => ReviewAt::Waiting,
            Review::Approved => match &mark.plan {
                Some(plan) => ReviewAt::Approved(plan.path.clone()),
                None => ReviewAt::Waiting,
            },
        })
    }

    /// `agent`'s turn wrote a plan for review: it waits now.
    pub(super) fn await_review(&self, agent: AgentId) {
        if let Some(mark) = locked(&self.reviews).get_mut(&agent) {
            mark.review = Review::Waiting;
        }
        self.review_changed();
    }

    /// `agent`'s work is plan-only no more.
    pub(crate) fn drop_review(&self, agent: AgentId) {
        if locked(&self.reviews).remove(&agent).is_some() {
            self.review_changed();
        }
    }

    /// Put `agent`'s saved review back.
    pub(super) fn restore_review(&self, agent: AgentId, mark: ReviewMark) {
        locked(&self.reviews).insert(agent, mark);
        self.review_changed();
    }
}

#[cfg(test)]
mod tests;

//! What a job will cost: Render's own estimate when the backend can ask
//! for one, else Render's documented formula worked out locally.
//!
//! The formula (Render's cost calculator): OctaneBench score x hours per
//! frame x frames x the tier's rate in credits per OctaneBench-hour.
//! Estimates are not quotes: the final price follows the actual render
//! time. Whatever is missing makes the estimate unknown, never a guess.

use super::api::JobRequest;
use super::limits::SpendLimits;
use serde::Serialize;

/// Where an estimate came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EstimateSource {
    /// Render's API
    Render,
    /// Render's formula, worked out here
    Local,
}

/// A job's estimated cost.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Estimate {
    /// Credits, when known
    pub credits: Option<f64>,
    /// Where it came from
    pub source: EstimateSource,
    /// What a local estimate lacked, when unknown
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<&'static str>,
}

impl Estimate {
    /// Render's figure.
    #[must_use]
    pub const fn from_render(credits: Option<f64>) -> Self {
        Self {
            credits,
            source: EstimateSource::Render,
            missing: Vec::new(),
        }
    }

    /// The local formula for `request`, rendering a frame in
    /// `seconds_per_frame` on a machine of the configured OctaneBench
    /// score (or `ob_score` when given).
    #[must_use]
    pub fn local(
        limits: &SpendLimits,
        request: &JobRequest,
        seconds_per_frame: Option<f64>,
        ob_score: Option<f64>,
    ) -> Self {
        let positive = |n: Option<f64>| n.filter(|n| n.is_finite() && *n > 0.0);
        let seconds = positive(seconds_per_frame);
        let score = positive(ob_score.or(limits.ob_score));
        let rate = positive(limits.rate(request.tier));
        let missing: Vec<&'static str> = [
            (seconds.is_none(), "seconds_per_frame"),
            (score.is_none(), "ob_score"),
            (rate.is_none(), rate_key(request)),
        ]
        .into_iter()
        .filter_map(|(lacking, key)| lacking.then_some(key))
        .collect();
        let credits = match (seconds, score, rate) {
            (Some(seconds), Some(score), Some(rate)) => {
                Some(score * (seconds / 3600.0) * f64::from(request.frames.count()) * rate)
            }
            _ => None,
        };
        Self {
            credits,
            source: EstimateSource::Local,
            missing,
        }
    }
}

const fn rate_key(request: &JobRequest) -> &'static str {
    match request.tier {
        super::Tier::Economy => "economy_credits_per_obh",
        super::Tier::Priority => "priority_credits_per_obh",
    }
}

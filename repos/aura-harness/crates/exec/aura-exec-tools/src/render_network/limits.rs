//! Spending limits: the guardrail on Render calls that cost credits.
//!
//! Checked inside the tools before anything that spends is sent, so they
//! hold at every approval level, `yolo` included. Unknown estimates and
//! balances are refused, never guessed. Credits can't be refunded.

use super::api::{JobRequest, Tier};
use super::RenderError;

/// How far past `max_credits_per_job` a job's reported cost may go
/// before the watchdog cancels it.
pub const WATCHDOG_FACTOR: f64 = 1.5;

/// Limits on what the Render tools may spend, from integration config.
#[derive(Debug, Clone, PartialEq)]
pub struct SpendLimits {
    /// Most one job may be estimated at, in credits
    /// (`max_credits_per_job`).
    pub max_credits_per_job: f64,
    /// Most the jobs aura created this month may add up to, in credits
    /// (`max_credits_per_month`).
    pub max_credits_per_month: f64,
    /// Most frames in one job (`max_frames_per_job`).
    pub max_frames: u32,
    /// Tiers a job may use (`allowed_tiers`, comma-separated).
    pub allowed_tiers: Vec<Tier>,
    /// Most GPUs per node a job may ask for (`max_gpus`).
    pub max_gpus: u32,
    /// Highest minimum-VRAM a job may ask for, in GB (`max_vram_gb`).
    pub max_vram_gb: u32,
    /// Whether a job may turn on Render's Auto Approve
    /// (`auto_approve`). Off: frames wait for review.
    pub allow_auto_approve: bool,
    /// The user's OctaneBench score, for local estimates (`ob_score`).
    pub ob_score: Option<f64>,
    /// Economy's rate in credits per OctaneBench-hour
    /// (`economy_credits_per_obh`), as its tier card shows it. Render
    /// publishes no rates.
    pub economy_rate: Option<f64>,
    /// Priority's rate in credits per OctaneBench-hour
    /// (`priority_credits_per_obh`).
    pub priority_rate: Option<f64>,
}

impl Default for SpendLimits {
    fn default() -> Self {
        Self {
            max_credits_per_job: 25.0,
            max_credits_per_month: 100.0,
            max_frames: 250,
            allowed_tiers: vec![Tier::Economy],
            max_gpus: 2,
            max_vram_gb: 11,
            allow_auto_approve: false,
            ob_score: None,
            economy_rate: None,
            priority_rate: None,
        }
    }
}

/// The config keys holding a non-negative number, and whether each must
/// be whole.
const NUMBER_KEYS: [(&str, bool); 8] = [
    ("max_credits_per_job", false),
    ("max_credits_per_month", false),
    ("max_frames_per_job", true),
    ("max_gpus", true),
    ("max_vram_gb", true),
    ("ob_score", false),
    ("economy_credits_per_obh", false),
    ("priority_credits_per_obh", false),
];

fn number(value: &str) -> Option<f64> {
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.0)
}

fn whole(value: &str) -> Option<u32> {
    value.trim().parse::<u32>().ok()
}

fn tiers(value: &str) -> Option<Vec<Tier>> {
    let mut tiers = Vec::new();
    for name in value.split(',').filter(|name| !name.trim().is_empty()) {
        let tier = Tier::parse(name)?;
        if !tiers.contains(&tier) {
            tiers.push(tier);
        }
    }
    Some(tiers)
}

impl SpendLimits {
    /// Limits from config values looked up by key. Missing or unreadable
    /// values keep their defaults ([`Self::validate`] reports them).
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Self {
        let defaults = Self::default();
        let set = |key: &str| get(key).filter(|v| !v.trim().is_empty());
        let credits =
            |key: &str, default: f64| set(key).and_then(|v| number(&v)).unwrap_or(default);
        let count = |key: &str, default: u32| set(key).and_then(|v| whole(&v)).unwrap_or(default);
        let rate = |key: &str| set(key).and_then(|v| number(&v)).filter(|n| *n > 0.0);
        Self {
            max_credits_per_job: credits("max_credits_per_job", defaults.max_credits_per_job),
            max_credits_per_month: credits("max_credits_per_month", defaults.max_credits_per_month),
            max_frames: count("max_frames_per_job", defaults.max_frames),
            allowed_tiers: set("allowed_tiers")
                .and_then(|v| tiers(&v))
                .unwrap_or(defaults.allowed_tiers),
            max_gpus: count("max_gpus", defaults.max_gpus),
            max_vram_gb: count("max_vram_gb", defaults.max_vram_gb),
            allow_auto_approve: set("auto_approve").is_some_and(|v| v.trim() == "true"),
            ob_score: rate("ob_score"),
            economy_rate: rate("economy_credits_per_obh"),
            priority_rate: rate("priority_credits_per_obh"),
        }
    }

    /// Why a value set for one of the keys isn't usable, if one isn't:
    /// what the Integrations panel shows instead of quietly keeping the
    /// default.
    ///
    /// # Errors
    /// The first key set to something it can't take.
    pub fn validate(get: impl Fn(&str) -> Option<String>) -> Result<(), String> {
        let set = |key: &str| get(key).filter(|v| !v.trim().is_empty());
        for (key, integer) in NUMBER_KEYS {
            let Some(value) = set(key) else { continue };
            let fits = if integer {
                whole(&value).is_some()
            } else {
                number(&value).is_some()
            };
            if !fits {
                let kind = if integer {
                    "a whole number"
                } else {
                    "a number, 0 or more"
                };
                return Err(format!("{key} must be {kind}, not {value:?}"));
            }
        }
        if let Some(value) = set("allowed_tiers") {
            if tiers(&value).is_none_or(|tiers| tiers.is_empty()) {
                return Err(format!(
                    "allowed_tiers must be economy, priority or both, not {value:?}"
                ));
            }
        }
        if let Some(value) = set("auto_approve") {
            if !matches!(value.trim(), "true" | "false") {
                return Err(format!("auto_approve must be true or false, not {value:?}"));
            }
        }
        Ok(())
    }

    /// The rate of `tier` in credits per OctaneBench-hour, if set.
    #[must_use]
    pub const fn rate(&self, tier: Tier) -> Option<f64> {
        match tier {
            Tier::Economy => self.economy_rate,
            Tier::Priority => self.priority_rate,
        }
    }

    /// The reported cost past which the watchdog cancels a job.
    #[must_use]
    pub fn watchdog_credits(&self) -> f64 {
        self.max_credits_per_job * WATCHDOG_FACTOR
    }

    /// Refuse a job whose shape the limits or the tier don't allow:
    /// frames, tier, GPUs, VRAM and Auto Approve.
    ///
    /// # Errors
    /// [`RenderError::Limit`] naming the limit, or
    /// [`RenderError::InvalidArgs`] for a value the tier doesn't offer.
    pub fn check_request(&self, tool: &str, request: &JobRequest) -> Result<(), RenderError> {
        let frames = request.frames.count();
        if frames > self.max_frames {
            return Err(over(
                tool,
                &format!("{frames} frames"),
                "max_frames_per_job",
                self.max_frames,
            ));
        }
        if !self.allowed_tiers.contains(&request.tier) {
            return Err(RenderError::limit(
                tool,
                format!(
                    "the {} tier isn't allowed (allowed_tiers is {}); add it under \
                     Integrations > Render Network to use it",
                    request.tier.name(),
                    self.allowed_tier_names()
                ),
            ));
        }
        self.check_gpus(tool, request)?;
        self.check_vram(tool, request)?;
        if request.auto_approve && !self.allow_auto_approve {
            return Err(RenderError::limit(
                tool,
                "Auto Approve is off (auto_approve under Integrations > Render Network), so \
                 frames are reviewed before they are approved; leave auto_approve out",
            ));
        }
        Ok(())
    }

    fn check_gpus(&self, tool: &str, request: &JobRequest) -> Result<(), RenderError> {
        let tier_max = request.tier.max_gpus(request.renderer);
        if request.max_gpus == 0 || request.max_gpus > tier_max {
            return Err(RenderError::invalid(
                tool,
                format!(
                    "the {} tier takes 1 to {tier_max} GPUs per node",
                    request.tier.name()
                ),
            ));
        }
        if request.max_gpus > self.max_gpus {
            let what = format!("{} GPUs per node", request.max_gpus);
            return Err(over(tool, &what, "max_gpus", self.max_gpus));
        }
        Ok(())
    }

    fn check_vram(&self, tool: &str, request: &JobRequest) -> Result<(), RenderError> {
        let Some(vram) = request.min_vram_gb else {
            return Ok(());
        };
        let choices = request.tier.vram_choices();
        if !choices.contains(&vram) {
            let listed: Vec<String> = choices.iter().map(u32::to_string).collect();
            return Err(RenderError::invalid(
                tool,
                format!(
                    "the {} tier's minimum VRAM is one of {} GB",
                    request.tier.name(),
                    listed.join(", ")
                ),
            ));
        }
        if vram > self.max_vram_gb {
            return Err(over(
                tool,
                &format!("{vram} GB of VRAM"),
                "max_vram_gb",
                self.max_vram_gb,
            ));
        }
        Ok(())
    }

    /// Refuse a job whose cost isn't known, is over the per-job limit,
    /// would take this month past its limit with `month_spent` already
    /// spent, or is more than the `balance`, unknown balances included.
    ///
    /// # Errors
    /// [`RenderError::Limit`] naming the limit.
    pub fn check_cost(
        &self,
        tool: &str,
        estimate: Option<f64>,
        month_spent: f64,
        balance: Option<f64>,
    ) -> Result<f64, RenderError> {
        let Some(credits) = estimate.filter(|c| c.is_finite() && *c >= 0.0) else {
            return Err(RenderError::limit(
                tool,
                "the job's cost can't be estimated, so it can't be checked; give \
                 seconds_per_frame and set ob_score and the tier's rate under \
                 Integrations > Render Network",
            ));
        };
        if credits > self.max_credits_per_job {
            return Err(RenderError::limit(
                tool,
                format!(
                    "the job is estimated at {credits:.2} credits, max_credits_per_job is {:.2}",
                    self.max_credits_per_job
                ),
            ));
        }
        if month_spent + credits > self.max_credits_per_month {
            return Err(RenderError::limit(
                tool,
                format!(
                    "{month_spent:.2} credits are spent this month and the job adds {credits:.2}, \
                     max_credits_per_month is {:.2}",
                    self.max_credits_per_month
                ),
            ));
        }
        check_balance(tool, credits, balance)?;
        Ok(credits)
    }

    fn allowed_tier_names(&self) -> String {
        let names: Vec<&str> = self.allowed_tiers.iter().map(|tier| tier.name()).collect();
        if names.is_empty() {
            "empty".to_string()
        } else {
            names.join(",")
        }
    }
}

fn check_balance(tool: &str, credits: f64, balance: Option<f64>) -> Result<(), RenderError> {
    let Some(balance) = balance.filter(|b| b.is_finite()) else {
        return Err(RenderError::limit(
            tool,
            "Render gave no credit balance, so the job can't be checked against it",
        ));
    };
    if credits > balance {
        return Err(RenderError::limit(
            tool,
            format!(
                "the job is estimated at {credits:.2} credits and the balance is {balance:.2}; \
                 buy credits in Render's web app"
            ),
        ));
    }
    Ok(())
}

fn over(tool: &str, what: &str, key: &str, limit: u32) -> RenderError {
    RenderError::limit(
        tool,
        format!("{what} asked, {key} is {limit}; raise {key} under Integrations > Render Network"),
    )
}

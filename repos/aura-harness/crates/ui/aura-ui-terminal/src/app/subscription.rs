//! The same per-account readings feed Profile, the footer and its hover card.
use super::shell::{PageRow, RowAction};
use super::App;
use crate::events::{LinkedPlanStatus, LinkedPlanView, PlanUsageView, UiEvent};
use ratatui::layout::Rect;

pub(crate) const REFRESH: &str = "[ Refresh usage ]";

#[derive(Debug, Clone, Copy)]
pub(crate) enum Check {
    Pending,
    Failed,
    Updated(u64),
}

pub(crate) fn now() -> u64 {
    aura_core_types::time::now_ms() / 1000
}

pub(crate) fn duration(seconds: u64) -> String {
    match seconds {
        0..=59 => "<1m".into(),
        60..=3599 => format!("{}m", seconds / 60),
        3600..=86399 => format!("{}h {}m", seconds / 3600, seconds / 60 % 60),
        _ => format!("{}d {}h", seconds / 86400, seconds / 3600 % 24),
    }
}

pub(crate) fn label(window: &str) -> String {
    match window {
        "5h" => "5-hour".into(),
        "7d" => "Weekly".into(),
        "7d_opus" => "Weekly · Opus".into(),
        "7d_sonnet" => "Weekly · Sonnet".into(),
        "period" => "Plan period".into(),
        _ => window.replace('_', " "),
    }
}

/// Rank by the full period, independent of how soon a particular window resets.
/// For equal periods prefer the account-wide limit over a model-specific one.
fn window_order(window: &str) -> (u64, bool) {
    let (period, scoped) = window
        .split_once('_')
        .map_or((window, false), |(p, _)| (p, true));
    let seconds = [
        ("s", 1),
        ("m", 60),
        ("h", 3600),
        ("d", 86400),
        ("w", 604800),
    ]
    .into_iter()
    .find_map(|(unit, factor)| {
        period
            .strip_suffix(unit)?
            .parse::<u64>()
            .ok()?
            .checked_mul(factor)
    })
    .filter(|&n| n > 0)
    .unwrap_or(u64::MAX);
    (seconds, scoped)
}

pub(crate) fn bar(percent: u32, width: usize) -> String {
    let filled = (usize::try_from(percent.min(100)).unwrap_or(100) * width + 50) / 100;
    format!("{}{}", "▰".repeat(filled), "▱".repeat(width - filled))
}

impl App {
    pub(crate) fn tracks_usage(plan: &LinkedPlanView) -> bool {
        !plan.id.is_empty()
            && matches!(plan.provider_id.as_str(), "chatgpt" | "claude" | "grok")
            && plan.status == LinkedPlanStatus::Active
    }

    pub(crate) fn usage_plans(&self) -> impl Iterator<Item = (usize, &LinkedPlanView)> {
        self.account
            .linked
            .iter()
            .enumerate()
            .filter(|(_, p)| Self::tracks_usage(p))
    }

    pub(crate) fn plan_reading(&self, id: &str) -> Option<&PlanUsageView> {
        self.account.usage.iter().find(|u| u.link_id == id)
    }

    pub(crate) fn plan_percent(&self) -> Option<u32> {
        let now = now();
        self.usage_plans()
            .filter_map(|(_, p)| self.plan_reading(&p.id))
            .find(|u| u.selected)?
            .windows
            .iter()
            .filter(|w| w.applies && w.resets_at.is_none_or(|end| end > now))
            .min_by_key(|w| window_order(&w.window))
            .map(|w| w.percent)
    }

    pub(crate) fn usage_rows(&self, plan: &LinkedPlanView, at: usize) -> Vec<PageRow> {
        let now = now();
        let mut rows = Vec::new();
        if let Some(usage) = self.plan_reading(&plan.id) {
            for w in &usage.windows {
                if w.resets_at.is_some_and(|end| end <= now) {
                    continue;
                }
                let reset = w.resets_at.map_or_else(
                    || "reset unknown".into(),
                    |end| format!("resets in {}", duration(end - now)),
                );
                rows.push(PageRow::info(
                    &label(&w.window),
                    format!("{:>3}%  {}  {reset}", w.percent, bar(w.percent, 14)),
                ));
            }
        }
        if rows.is_empty() {
            rows.push(PageRow::info("Usage", "No current reading"));
        }
        rows.push(PageRow::control(
            REFRESH,
            self.refresh_label(&plan.id, now),
            RowAction::RefreshPlan(at),
        ));
        rows
    }

    pub(crate) fn refresh_label(&self, id: &str, now: u64) -> String {
        let seen = self.plan_reading(id).map_or(0, |u| u.seen_at);
        let at = match self.account.checks.get(id) {
            Some(Check::Pending) => return "Checking…".into(),
            Some(Check::Failed) => return "Check failed · retry".into(),
            Some(Check::Updated(at)) => seen.max(*at),
            None => seen,
        };
        match (at, now.saturating_sub(at)) {
            (0, _) => "Check provider".into(),
            (_, 0..=59) => "Updated just now".into(),
            (_, age) => format!("Updated {} ago", duration(age)),
        }
    }

    pub(crate) fn refresh_usage(&mut self, id: String) {
        if matches!(self.account.checks.get(&id), Some(Check::Pending))
            || !self.usage_plans().any(|(_, plan)| plan.id == id)
        {
            return;
        }
        let sent = self.try_send_event(UiEvent::RefreshPlanUsage(id.clone()));
        self.account
            .checks
            .insert(id, if sent { Check::Pending } else { Check::Failed });
        self.request_redraw();
    }

    pub(crate) fn checked_plan(&mut self, id: &str, ok: bool) {
        if let Some(check) = self.account.checks.get_mut(id) {
            *check = if ok {
                Check::Updated(now())
            } else {
                Check::Failed
            };
        }
    }

    pub(crate) fn set_plan_ring(&mut self, area: Option<Rect>) {
        self.areas.plan_ring = area;
        self.account.refresh_rows.clear();
    }

    /// Footer subscription indicator's grid cells in the last frame.
    #[must_use]
    pub const fn plan_ring_area(&self) -> Option<Rect> {
        self.areas.plan_ring
    }

    pub(crate) fn set_refresh_rows(&mut self, rows: Vec<(Rect, String)>) {
        self.account.refresh_rows = rows;
    }
}

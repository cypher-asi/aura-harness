//! Project the plan pool's account readings into the native UI.
use super::{ModelSelection, ProviderKind};
use aura_model::plan_pool::{limits_model, AccountStatus};
use aura_ui::events::{PlanUsageView, UsageWindowView};

impl ModelSelection {
    pub(crate) fn grok_plan_ids(&self) -> impl Iterator<Item = &str> {
        self.auth
            .accounts
            .iter()
            .filter(|a| a.provider == ProviderKind::Grok)
            .map(|a| a.id.as_str())
    }

    /// Read the same book and conversation affinity as the model pool.
    pub(crate) fn usage_views(&self, agent: &str) -> Vec<PlanUsageView> {
        let Some(book) = &self.plan_book else {
            return Vec::new();
        };
        if self.auth.accounts.is_empty() {
            return Vec::new();
        }
        let now = aura_core_types::time::now_ms() / 1000;
        let model = self.shown.as_deref().map_or_else(
            || self.turn_model(),
            |id| self.for_choice(Some(id)).turn_model(),
        );
        let provider = model.split('/').next().unwrap_or_default();
        let serving = self
            .auth
            .accounts
            .iter()
            .filter(|a| a.provider.id() == provider)
            .cloned()
            .collect::<Vec<_>>();
        let chosen = book
            .rank(&serving, &model, Some(agent), now)
            .into_iter()
            .next();
        self.auth
            .accounts
            .iter()
            .filter(|a| {
                matches!(
                    a.provider,
                    ProviderKind::Claude | ProviderKind::Chatgpt | ProviderKind::Grok
                )
            })
            .map(|a| {
                let status = book.status(&a.id).unwrap_or_default();
                PlanUsageView {
                    link_id: a.id.clone(),
                    selected: chosen.as_ref().is_some_and(|c| c.id == a.id),
                    seen_at: status.seen_at,
                    windows: windows(status, &model, now),
                }
            })
            .collect()
    }
}

fn windows(status: AccountStatus, model: &str, now: u64) -> Vec<UsageWindowView> {
    let mut rows: Vec<_> = status
        .windows
        .into_iter()
        .filter(|w| w.used.is_finite() && w.used >= 0.0 && w.resets_at.is_none_or(|end| end > now))
        .map(|w| UsageWindowView {
            applies: limits_model(&w.window, model),
            window: w.window,
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            percent: (w.used * 100.0).round() as u32,
            resets_at: w.resets_at,
        })
        .collect();
    for limit in status.limits.into_iter().filter(|l| l.until > now) {
        let Some(window) = limit.window else { continue };
        let exhausted = UsageWindowView {
            applies: limits_model(&window, model),
            window,
            percent: 100,
            resets_at: Some(limit.until),
        };
        if let Some(row) = rows.iter_mut().find(|r| r.window == exhausted.window) {
            *row = exhausted;
        } else {
            rows.push(exhausted);
        }
    }
    rows.sort_by(|a, b| a.window.cmp(&b.window));
    rows
}

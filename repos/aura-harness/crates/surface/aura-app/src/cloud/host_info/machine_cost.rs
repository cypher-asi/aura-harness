//! A cloud machine's cost as a member's card shows it.

use aura_engine_cloud::cost::CostEstimate;
use aura_ui::host::{format_money, MachineCostView};

/// `cost` written out: what it cost so far and, while it is awake and
/// costs anything, what it costs per hour.
#[must_use]
pub fn machine_cost_view(cost: &CostEstimate, asleep: bool) -> MachineCostView {
    let per_hour = (!asleep && cost.per_hour > 0.0)
        .then(|| format!("{}/h", format_money(cost.per_hour, &cost.currency)));
    MachineCostView {
        total: format_money(cost.total(), &cost.currency),
        per_hour,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cost(per_hour: f64) -> CostEstimate {
        CostEstimate {
            metered: 0.4,
            metered_until_ms: 1,
            complete: false,
            estimated: 0.021,
            per_hour,
            currency: "eur".into(),
        }
    }

    #[test]
    fn an_awake_machine_shows_its_rate_and_a_sleeping_one_only_its_total() {
        let awake = machine_cost_view(&cost(0.051), false);
        assert_eq!(awake.total, "€0.42");
        assert_eq!(awake.per_hour.as_deref(), Some("€0.0510/h"));
        let asleep = machine_cost_view(&cost(0.051), true);
        assert_eq!((asleep.total.as_str(), asleep.per_hour), ("€0.42", None));
        assert_eq!(machine_cost_view(&cost(0.0), false).per_hour, None);
    }
}

//! Private, read-only diagnosis after a publisher create was refused.
//! Never log a billing response, activity, account identifier or balance.
use super::{proto, GrpcBoxd};
use std::time::Duration;

impl GrpcBoxd {
    pub(super) async fn check_credits(&self) -> Option<bool> {
        let org = self.org().await.ok()?;
        let reply = self
            .unary(
                "GetOrgBilling",
                &self.home(),
                proto::GetOrgBillingRequest { org: org.clone() },
                Duration::from_secs(2),
                |mut c, r| async move { c.get_org_billing(r).await },
            )
            .await;
        if let Ok(plan) = reply {
            let outcome = depleted(&plan);
            if outcome.is_none() {
                tracing::warn!("Boxd plan does not confirm metered credits");
            }
            return outcome;
        }
        // The harness uses ListBillingActivity for Boxd service keys.
        // Use its smallest page, only in the same org and only when the
        // plan lookup is unavailable. Both calls share the outer deadline.
        let request = proto::ListBillingActivityRequest {
            org,
            page_size: 1,
            ..Default::default()
        };
        let activity = self
            .unary(
                "ListBillingActivity",
                &self.home(),
                request,
                Duration::from_secs(2),
                |mut c, r| async move { c.list_billing_activity(r).await },
            )
            .await;
        match activity {
            Ok(reply) => metered(&reply),
            Err(_) => {
                tracing::warn!("Boxd credit check unavailable");
                None
            }
        }
    }
}

// Subscription plans report a zero balance. Operator-managed accounts
// can be negative and still have access. Neither proves depletion.
fn depleted(reply: &proto::GetOrgBillingResponse) -> Option<bool> {
    (reply.billing_mode == "credits" && !reply.comped).then_some(reply.balance_micro <= 0)
}

// Activity has no billing_mode. Require an actual metered debit before
// interpreting the current balance. Never infer a plan from a grant.
fn metered(reply: &proto::ListBillingActivityResponse) -> Option<bool> {
    let billed = reply
        .entries
        .first()
        .is_some_and(|entry| entry.kind == "usage_charge" && entry.amount_micro < 0);
    (!reply.comped && billed).then_some(reply.balance_micro <= 0)
}

#[cfg(test)]
mod billing_tests {
    use super::{depleted, metered, proto};

    #[test]
    fn only_metered_credit_accounts_can_confirm_depletion() {
        for (mode, comped, balance, expected) in [
            ("credits", false, -10, Some(true)),
            ("credits", false, 0, Some(true)),
            ("credits", false, 1, Some(false)),
            ("credits", true, -10, None),
            ("stripe", false, 0, None),
            ("", false, 0, None),
        ] {
            let reply = proto::GetOrgBillingResponse {
                billing_mode: mode.into(),
                comped,
                balance_micro: balance,
                ..Default::default()
            };
            assert_eq!(depleted(&reply), expected);
        }
    }

    #[test]
    fn an_unmetered_or_unknown_activity_is_inconclusive_even_at_zero() {
        let mut reply = proto::ListBillingActivityResponse::default();
        assert_eq!(metered(&reply), None);
        reply.entries.push(proto::BillingActivityEntry {
            kind: "usage_charge".into(),
            amount_micro: -1,
            ..Default::default()
        });
        assert_eq!(metered(&reply), Some(true));
        reply.balance_micro = 1;
        assert_eq!(metered(&reply), Some(false));
        reply.comped = true;
        assert_eq!(metered(&reply), None);
        reply.comped = false;
        reply.entries[0].kind = "adjustment".into();
        assert_eq!(metered(&reply), None);
    }
}

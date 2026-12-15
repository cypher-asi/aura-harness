//! ZID turns cloud functions on (`docs/aura-in-the-cloud.md` section 4,
//! P3): new cloud work needs a ZID sign-in. The rule lives here, once,
//! for the app's placements and the hub's build provider.
//!
//! ## Invariants
//!
//! - Only new work is refused: placing an agent, a member's machine or
//!   the build provider. Machines already placed keep running, are taken
//!   back at a restart and brought home with `/local` without a sign-in,
//!   so signing out never strands work.
//! - `AURA_CLOUD_REQUIRE_ZID=0` lifts the rule, for development only.

use aura_config::{CloudConfig, ZID_REQUIRED_NOTICE};
use aura_core_auth::Owner;

/// Why `owner` may not start new cloud work under `config`; `None` when
/// they may.
#[must_use]
pub fn zid_refusal(config: &CloudConfig, owner: &Owner) -> Option<&'static str> {
    (config.require_zid && !matches!(owner, Owner::Zid { .. })).then_some(ZID_REQUIRED_NOTICE)
}

/// One authorized provider attempt per app run. Check the owner in the
/// worker, not before scheduling it. An identity refusal never takes or
/// resets the claim, so even a simultaneous restoration can try again.
/// Everything after the claim (including missing source and errors) is final.
#[derive(Default)]
pub struct ProviderStart(std::sync::atomic::AtomicBool);

impl ProviderStart {
    /// An unused claim.
    #[must_use]
    pub const fn new() -> Self {
        Self(std::sync::atomic::AtomicBool::new(false))
    }

    /// A fast path only; `claim` arbitrates simultaneous notifications.
    #[must_use]
    pub fn claimed(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn claim(&self, config: &CloudConfig, owner: &Owner) -> bool {
        let refused = zid_refusal(config, owner).is_some();
        let pid = std::process::id();
        tracing::info!(
            pid,
            require_zid = config.require_zid,
            zid_owner = matches!(owner, Owner::Zid { .. }),
            refused,
            "zid_startup provider_check"
        );
        if refused {
            tracing::info!(
                pid,
                "zid_startup provider_skip reason=identity_required retry_on_restore=true"
            );
            return false;
        }
        if self.0.swap(true, std::sync::atomic::Ordering::Relaxed) {
            return false;
        }
        tracing::info!(pid, "zid_startup provider_claim");
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_restore_can_start_once_and_sign_out_cannot_reset_it() {
        let start = ProviderStart::new();
        let config = CloudConfig::defaults();
        let restored = Owner::Zid {
            user_id: "test".into(),
        };
        for _ in 0..3 {
            assert!(!start.claim(&config, &Owner::Local));
            assert!(!start.claimed());
        }
        assert!(start.claim(&config, &restored));
        assert!(!start.claim(&config, &Owner::Local));
        assert!(!start.claim(&config, &restored));
    }

    #[test]
    fn startup_and_owner_notification_share_one_authorized_attempt() {
        let start = ProviderStart::new();
        let config = CloudConfig::defaults();
        let owner = Owner::Zid {
            user_id: "test".into(),
        };
        let barrier = std::sync::Barrier::new(2);
        let attempt = || {
            barrier.wait();
            start.claim(&config, &owner)
        };
        std::thread::scope(|scope| {
            let first = scope.spawn(attempt);
            assert_ne!(attempt(), first.join().unwrap());
        });
        assert!(start.claimed());
    }

    #[test]
    fn optional_identity_does_not_delay_local_startup() {
        let start = ProviderStart::new();
        let mut config = CloudConfig::defaults();
        config.require_zid = false;
        assert!(start.claim(&config, &Owner::Local));
        assert!(!start.claim(&config, &Owner::Local));
    }

    #[test]
    fn new_cloud_work_needs_a_zid_sign_in_unless_the_rule_is_off() {
        let config = CloudConfig::defaults();
        assert_eq!(
            zid_refusal(&config, &Owner::Local),
            Some(ZID_REQUIRED_NOTICE)
        );
        let signed_in = Owner::Zid {
            user_id: "6f1c0d5e".into(),
        };
        assert_eq!(zid_refusal(&config, &signed_in), None);
        let off = CloudConfig {
            require_zid: false,
            ..CloudConfig::defaults()
        };
        assert_eq!(zid_refusal(&off, &Owner::Local), None);
    }
}

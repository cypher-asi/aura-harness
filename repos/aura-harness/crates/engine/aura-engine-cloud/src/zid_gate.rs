//! zID turns cloud functions on (`docs/aura-in-the-cloud.md` section 4,
//! P3): new cloud work needs a zID sign-in. The rule lives here, once,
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

#[cfg(test)]
mod tests {
    use super::*;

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

//! Phase 1, authorize: may this caller launch? A pure decision over what
//! aura-api read about the caller (ZID freshness, the VM allowlist, the
//! GitHub project writer check). No writes, nothing to clean.

use crate::wire::messages::{self, AccessRule};
use crate::wire::LaunchFailure;

/// What aura-api knows about the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    /// Signed in to ZID less than 10 minutes ago.
    pub fresh: bool,
    pub access: Access,
    /// The `aura.user` label: the tenant's user id.
    pub user: String,
    /// The `aura.owner` label: 8 hex of the owner hash.
    pub owner: String,
    /// The account's primary machine name, `aura-vm-<32 hex>`.
    pub machine_base: String,
}

/// How the caller's access to cloud VMs was decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// On the operators' VM allowlist.
    Allowlisted,
    /// A writer of the linked GitHub project.
    Writer,
    /// Linked, but not a writer.
    NotWriter,
    /// No GitHub account linked.
    NoGithubLink,
    /// GitHub could not be asked.
    GithubUnreachable,
}

/// The caller may launch, or why not.
///
/// # Errors
/// `SIGN_IN_REQUIRED`, `ACCESS_DENIED` naming the rule, or
/// `ACCESS_UNAVAILABLE`.
pub(crate) fn authorize(caller: &Caller) -> Result<(), LaunchFailure> {
    if !caller.fresh {
        return Err(messages::sign_in_required());
    }
    match caller.access {
        Access::Allowlisted | Access::Writer => Ok(()),
        Access::NotWriter => Err(messages::access_denied(AccessRule::NotAllowedOrWriter)),
        Access::NoGithubLink => Err(messages::access_denied(AccessRule::NoGithubLink)),
        Access::GithubUnreachable => Err(messages::access_unavailable()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{Code, Next, Phase};

    fn caller(fresh: bool, access: Access) -> Caller {
        Caller {
            fresh,
            access,
            user: "user".into(),
            owner: "0123abcd".into(),
            machine_base: "aura-vm-0".into(),
        }
    }

    #[test]
    fn each_caller_is_allowed_or_told_why_not() {
        let table = [
            (
                false,
                Access::Allowlisted,
                Some((Code::SignInRequired, Next::SignIn)),
            ),
            (true, Access::Allowlisted, None),
            (true, Access::Writer, None),
            (
                true,
                Access::NotWriter,
                Some((Code::AccessDenied, Next::AskAdmin)),
            ),
            (
                true,
                Access::NoGithubLink,
                Some((Code::AccessDenied, Next::AskAdmin)),
            ),
            (
                true,
                Access::GithubUnreachable,
                Some((Code::AccessUnavailable, Next::Retry)),
            ),
        ];
        for (fresh, access, refused) in table {
            let result = authorize(&caller(fresh, access));
            match refused {
                None => assert_eq!(result, Ok(()), "{access:?}"),
                Some((code, next)) => {
                    let failure = result.unwrap_err();
                    assert_eq!(
                        (failure.phase, &failure.code, failure.next),
                        (Phase::Authorize, &code, next)
                    );
                    assert_eq!(failure.cleanup, crate::wire::CleanupState::Nothing);
                }
            }
        }
    }

    #[test]
    fn a_missing_link_is_named() {
        let failure = authorize(&caller(true, Access::NoGithubLink)).unwrap_err();
        assert!(failure.message.contains("no linked GitHub account"));
    }
}

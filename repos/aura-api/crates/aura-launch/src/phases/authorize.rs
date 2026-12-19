//! Phase 1, authorize: may this caller launch? A pure decision over what
//! aura-api read about the caller (ZID freshness, the account's cloud VM
//! slot grants, the GitHub project writer check). No writes, nothing to
//! clean.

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
    /// Holds a cloud VM slot grant, which only an operator writes.
    Granted,
    /// A writer of the linked GitHub project.
    Writer,
    /// No grant; linked, but not a writer.
    NotWriter,
    /// No grant and no GitHub account linked.
    NoGithubLink,
    /// The grants or GitHub could not be read.
    Unavailable,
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
        Access::Granted | Access::Writer => Ok(()),
        Access::NotWriter => Err(messages::access_denied(AccessRule::NoGrantNotWriter)),
        Access::NoGithubLink => Err(messages::access_denied(AccessRule::NoGithubLink)),
        Access::Unavailable => Err(messages::access_unavailable()),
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
                Access::Granted,
                Some((Code::SignInRequired, Next::SignIn)),
            ),
            (true, Access::Granted, None),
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
                Access::Unavailable,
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
    fn a_refusal_names_the_slot_grant() {
        for access in [Access::NoGithubLink, Access::NotWriter] {
            let failure = authorize(&caller(true, access)).unwrap_err();
            assert!(
                failure.message.contains("no cloud VM slot grant"),
                "{access:?}"
            );
        }
        let failure = authorize(&caller(true, Access::NoGithubLink)).unwrap_err();
        assert!(failure.message.contains("no linked GitHub account"));
    }
}

//! Failures of a managed cloud request that are neither boxd's nor the
//! node's: the Aura API not answering, or this app declining to ask.
//!
//! A managed hub talks to the Aura API, which talks to boxd. These used
//! to be reported with boxd's error variants, so an API that answered
//! HTTP 500, or a shell this app never asked anyone for, read as "boxd
//! ... failed". Each now names who stopped the request.

use std::fmt;
use std::time::Duration;

use aura_launch::wire::{Code, LaunchFailure, Next, Party, Phase};

use super::CloudError;

/// How the Aura API failed to answer a request with a reason to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiFault {
    /// It answered this HTTP status and no reason this app may show.
    Status(u16),
    /// It did not answer in this long. The request may have taken effect.
    TimedOut(Duration),
    /// It could not be reached. The request may have taken effect.
    Unreachable,
    /// It answered something this build cannot read, or that does not
    /// match what was asked.
    Unreadable,
}

impl ApiFault {
    /// Whether the same request may work when sent again: the API was
    /// not reached, or said it is down.
    #[must_use]
    pub const fn is_transient(self) -> bool {
        match self {
            Self::TimedOut(_) | Self::Unreachable => true,
            Self::Status(status) => status == 408 || (status >= 500 && status < 600),
            Self::Unreadable => false,
        }
    }

    /// Whether the API gave no answer at all, so the request may have
    /// taken effect all the same.
    #[must_use]
    pub const fn is_unanswered(self) -> bool {
        self.is_transient()
    }
}

impl fmt::Display for ApiFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Status(status) => write!(f, "it answered HTTP {status} without a reason"),
            Self::TimedOut(after) => write!(f, "it did not answer within {after:?}"),
            Self::Unreachable => {
                f.write_str("it could not be reached; check your connection and try again")
            }
            Self::Unreadable => f.write_str(
                "an answer of its could not be read or does not match what this app asked \
                 for; this app may be older than the API",
            ),
        }
    }
}

/// Whether `text` holds a cloud failure that says who stopped it
/// (`Cloud node claim failed on the node: ...`). The digits in one are
/// its own: a machine's name, a request id or the API's status, never a
/// model's HTTP status.
#[must_use]
pub fn names_its_party(text: &str) -> bool {
    Party::NAMED
        .iter()
        .filter_map(|party| party.place())
        .any(|place| text.contains(&format!(" failed {place}: ")))
}

impl CloudError {
    /// This app declined a managed cloud request at `phase` before asking
    /// anyone, for the reason `message` gives; `next` is what the user
    /// does about it.
    #[must_use]
    pub fn declined(phase: Phase, code: Code, next: Next, message: impl Into<String>) -> Self {
        let failure = LaunchFailure::new(phase, code, next, message.into()).by(Party::App);
        Self::Launch(Box::new(failure))
    }

    /// Who stopped the request, when the error says: a refusal from the
    /// Aura API names its party, and so do this crate's managed errors.
    #[must_use]
    pub fn party(&self) -> Option<Party> {
        match self {
            Self::Launch(failure) => Some(failure.party()).filter(|party| *party != Party::Unknown),
            Self::Api { .. } => Some(Party::Api),
            Self::NotOnManaged(_) | Self::PlanLimit(_) => Some(Party::App),
            Self::Node { .. } => Some(Party::Node),
            _ => None,
        }
    }

    /// Whether this is the Aura API giving no answer, so the request may
    /// have taken effect.
    #[must_use]
    pub fn is_unanswered_api(&self) -> bool {
        matches!(self, Self::Api { fault, .. } if fault.is_unanswered())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_api_fault_says_the_api_stopped_it_and_never_boxd() {
        let faults = [
            (
                ApiFault::Status(500),
                "it answered HTTP 500 without a reason",
            ),
            (
                ApiFault::TimedOut(Duration::from_secs(30)),
                "it did not answer within 30s",
            ),
            (ApiFault::Unreachable, "it could not be reached"),
            (ApiFault::Unreadable, "an answer of its could not be read"),
        ];
        for (fault, said) in faults {
            let error = CloudError::Api { op: "model", fault };
            let text = error.to_string();
            assert!(
                text.starts_with("Cloud model failed at the Aura API: "),
                "{text}"
            );
            assert!(text.contains(said), "{text}");
            assert!(!text.contains("boxd"), "{text}");
            assert_eq!(error.party(), Some(Party::Api));
        }
    }

    #[test]
    fn a_failure_that_names_its_party_is_told_from_other_text() {
        let named = CloudError::Api {
            op: "model",
            fault: ApiFault::Status(403),
        };
        assert!(names_its_party(&named.to_string()));
        let wrapped = format!("Stopped before finishing: {named}");
        assert!(names_its_party(&wrapped));
        assert!(!names_its_party("API error (status 403): forbidden"));
        assert!(!names_its_party(
            "boxd get failed (Unavailable): restarting"
        ));
    }

    #[test]
    fn only_an_api_that_was_down_or_silent_is_worth_asking_again() {
        let table = [
            (ApiFault::Status(503), true),
            (ApiFault::Status(500), true),
            (ApiFault::Status(408), true),
            (ApiFault::Status(404), false),
            (ApiFault::Status(409), false),
            (ApiFault::TimedOut(Duration::from_secs(1)), true),
            (ApiFault::Unreachable, true),
            (ApiFault::Unreadable, false),
        ];
        for (fault, transient) in table {
            assert_eq!(fault.is_transient(), transient, "{fault:?}");
            assert_eq!(fault.is_unanswered(), transient, "{fault:?}");
        }
    }

    #[test]
    fn what_this_app_declines_is_its_own_refusal_with_a_next_step() {
        let error = CloudError::declined(
            Phase::Authorize,
            Code::SignInRequired,
            Next::SignIn,
            "A managed agent needs a ZID account.",
        );
        assert_eq!(error.party(), Some(Party::App));
        assert_eq!(
            error.to_string(),
            "Cloud authorization failed in this app: A managed agent needs a ZID account. Sign \
             in to ZID again, then retry."
        );
        let shell = CloudError::NotOnManaged("exec");
        assert_eq!(shell.party(), Some(Party::App));
        assert_eq!(
            shell.to_string(),
            "Cloud exec failed in this app: managed machines do not offer it, so nothing was \
             asked of the Aura API or the machine."
        );
    }
}

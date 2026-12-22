//! [`LaunchFailure`]: the one value every launch failure is.

use super::{Code, Party, Phase};
use serde::{Deserialize, Serialize};
use std::fmt;
use uuid::Uuid;

/// A launch failure, on the server or the client. It names the phase, the
/// cause and the next action, and reaches the user as written
/// (`docs/cloud-boot/errors.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchFailure {
    /// The phase that failed.
    pub phase: Phase,
    /// The stable machine-readable cause.
    pub code: Code,
    /// One or two sentences for the user, from a template in
    /// [`super::messages`].
    pub message: String,
    /// What the user or the client should do next.
    pub next: Next,
    /// Seconds to wait first, for [`Next::RetryAfter`].
    #[serde(default)]
    pub retry_after: Option<u32>,
    /// What is left behind, if anything.
    #[serde(default)]
    pub cleanup: CleanupState,
    /// The launch, when one was recorded.
    #[serde(default)]
    pub launch: Option<Uuid>,
    /// The server's request id, matching its log line. Boxed to keep the
    /// value under 128 bytes (`a_failure_stays_under_128_bytes`).
    #[serde(default)]
    pub request_id: Option<Box<str>>,
    /// Who stopped the request. Read it with [`Self::party`]: a failure
    /// from a build that sent none has [`Party::Unknown`] here.
    #[serde(default)]
    pub party: Party,
}

impl LaunchFailure {
    /// A failure with nothing to clean and no launch or request yet.
    #[must_use]
    pub fn new(phase: Phase, code: Code, next: Next, message: String) -> Self {
        let code_party = code.party();
        Self {
            phase,
            code,
            message,
            next,
            retry_after: None,
            cleanup: CleanupState::Nothing,
            launch: None,
            request_id: None,
            party: code_party,
        }
    }

    /// The same failure, stopped by `party` instead of the one its code
    /// usually means.
    #[must_use]
    pub const fn by(mut self, party: Party) -> Self {
        self.party = party;
        self
    }

    /// Who stopped the request: the party the failure names, else the
    /// one its code means ([`Code::party`]).
    #[must_use]
    pub fn party(&self) -> Party {
        match self.party {
            Party::Unknown => self.code.party(),
            named => named,
        }
    }

    /// The same failure, attached to `launch`.
    #[must_use]
    pub fn for_launch(mut self, launch: Uuid) -> Self {
        self.launch = Some(launch);
        self
    }

    /// The same failure, answered by request `request_id`.
    #[must_use]
    pub fn with_request_id(mut self, request_id: impl Into<Box<str>>) -> Self {
        self.request_id = Some(request_id.into());
        self
    }

    /// The same failure, with what cleanup did or left. The original cause
    /// stays the headline.
    #[must_use]
    pub fn with_cleanup(mut self, cleanup: CleanupState) -> Self {
        self.cleanup = cleanup;
        self
    }

    /// The HTTP status the server answers this failure with.
    #[must_use]
    pub const fn http_status(&self) -> u16 {
        self.next.http_status()
    }

    /// The body the server answers with: `{"error": {...}}`.
    #[must_use]
    pub fn into_body(self) -> ErrorBody {
        ErrorBody { error: self }
    }
}

/// What the client shows, for known and unknown codes alike: the stage
/// and who stopped it first, then the message, what cleanup left, the
/// sentence for `next`, and the request id to quote.
impl fmt::Display for LaunchFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Cloud {} failed", self.phase.label())?;
        if let Some(place) = self.party().place() {
            write!(f, " {place}")?;
        }
        f.write_str(": ")?;
        f.write_str(self.message.trim_end())?;
        if let CleanupState::Pending { remaining } = &self.cleanup {
            if !remaining.is_empty() {
                write!(f, " Still to clean up: {}.", remaining.join("; "))?;
            }
        }
        if let Some(sentence) = self
            .next
            .sentence(self.retry_after, self.request_id.as_deref())
        {
            write!(f, " {sentence}")?;
        }
        // Support's sentence quotes the id already.
        match &self.request_id {
            Some(id) if self.next != Next::ContactSupport => write!(f, " (request {id})"),
            _ => Ok(()),
        }
    }
}

impl std::error::Error for LaunchFailure {}

/// A failure response body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub error: LaunchFailure,
}

/// What the user or the client should do after a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Next {
    Retry,
    /// The client retries by itself after `retry_after` seconds.
    RetryAfter,
    /// Cleanup is still running; the client is told when it ends.
    Wait,
    SignIn,
    AskAdmin,
    UpdateApp,
    ContactSupport,
    /// Nothing to do; the message says what is true instead.
    None,
    /// A next action newer than this build: show the message alone.
    #[serde(other)]
    Unknown,
}

impl Next {
    /// The status for this next action (`errors.md`, "One HTTP status per
    /// `next`"). The body is the same for every status.
    #[must_use]
    pub const fn http_status(self) -> u16 {
        match self {
            Self::SignIn => 401,
            Self::AskAdmin | Self::None => 403,
            Self::UpdateApp => 410,
            Self::Retry | Self::RetryAfter => 503,
            Self::Wait => 202,
            Self::ContactSupport | Self::Unknown => 409,
        }
    }

    /// The sentence the client adds after the message, if any.
    #[must_use]
    pub fn sentence(self, retry_after: Option<u32>, request_id: Option<&str>) -> Option<String> {
        let sentence = match self {
            Self::Retry => "Try again.".to_owned(),
            Self::RetryAfter => match retry_after {
                Some(seconds) => format!("Aura tries again in {seconds} s."),
                None => "Aura tries again shortly.".to_owned(),
            },
            Self::Wait => "Aura is finishing cleanup and will tell you when it is done.".to_owned(),
            Self::SignIn => "Sign in to ZID again, then retry.".to_owned(),
            Self::AskAdmin => "Ask an administrator of this account.".to_owned(),
            Self::UpdateApp => "Update Aura to launch cloud VMs.".to_owned(),
            Self::ContactSupport => match request_id {
                Some(id) => format!("Contact support with request id {id}."),
                None => "Contact support.".to_owned(),
            },
            Self::None | Self::Unknown => return None,
        };
        Some(sentence)
    }
}

/// What a failed launch left behind.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum CleanupState {
    /// Nothing was made, so nothing needed undoing.
    #[default]
    Nothing,
    /// Everything made was undone and confirmed gone.
    Done,
    /// Cleanup is still running; each entry says what remains, from
    /// [`super::messages::Remaining`].
    Pending { remaining: Vec<String> },
    /// A cleanup state newer than this build.
    #[serde(other)]
    Unknown,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure(next: Next) -> LaunchFailure {
        LaunchFailure::new(Phase::Boot, Code::BootTimeout, next, "It broke.".into())
    }

    #[test]
    fn each_next_has_its_status() {
        let table = [
            (Next::SignIn, 401),
            (Next::AskAdmin, 403),
            (Next::None, 403),
            (Next::UpdateApp, 410),
            (Next::Retry, 503),
            (Next::RetryAfter, 503),
            (Next::Wait, 202),
            (Next::ContactSupport, 409),
        ];
        for (next, status) in table {
            assert_eq!(failure(next).http_status(), status, "{next:?}");
        }
    }

    #[test]
    fn display_adds_the_sentence_for_next() {
        let table = [
            (Next::Retry, None, None, "It broke. Try again."),
            (
                Next::RetryAfter,
                Some(60),
                None,
                "It broke. Aura tries again in 60 s.",
            ),
            (
                Next::SignIn,
                None,
                None,
                "It broke. Sign in to ZID again, then retry.",
            ),
            (
                Next::AskAdmin,
                None,
                None,
                "It broke. Ask an administrator of this account.",
            ),
            (
                Next::UpdateApp,
                None,
                None,
                "It broke. Update Aura to launch cloud VMs.",
            ),
            (
                Next::ContactSupport,
                None,
                Some("r1"),
                "It broke. Contact support with request id r1.",
            ),
            (
                Next::ContactSupport,
                None,
                None,
                "It broke. Contact support.",
            ),
            (Next::None, None, None, "It broke."),
            (Next::Unknown, None, None, "It broke."),
        ];
        for (next, retry_after, request_id, shown) in table {
            let mut failure = failure(next);
            failure.retry_after = retry_after;
            failure.request_id = request_id.map(Into::into);
            let shown = format!("Cloud VM boot failed at boxd: {shown}");
            assert_eq!(failure.to_string(), shown, "{next:?}");
        }
    }

    #[test]
    fn display_leads_with_the_stage_and_party_and_ends_with_the_request() {
        let mut failure = failure(Next::Retry).by(Party::Node);
        failure.request_id = Some("r7".into());
        assert_eq!(
            failure.to_string(),
            "Cloud VM boot failed on the node: It broke. Try again. (request r7)"
        );
        // A failure that names no party says the stage alone: none is guessed.
        let mut unnamed = LaunchFailure::new(
            Phase::Unknown,
            Code::Other("NEWER".into()),
            Next::None,
            "It broke.".into(),
        );
        assert_eq!(unnamed.party(), Party::Unknown);
        assert_eq!(unnamed.to_string(), "Cloud launch failed: It broke.");
        unnamed.request_id = Some("r8".into());
        assert_eq!(
            unnamed.to_string(),
            "Cloud launch failed: It broke. (request r8)"
        );
    }

    #[test]
    fn a_failure_without_a_party_takes_the_one_its_code_means() {
        let older: LaunchFailure = serde_json::from_str(
            r#"{"phase":"claim","code":"CLAIM_REJECTED","message":"m","next":"retry"}"#,
        )
        .unwrap();
        assert_eq!(older.party, Party::Unknown);
        assert_eq!(older.party(), Party::Node);
        let sent = serde_json::to_value(failure(Next::Retry)).unwrap();
        assert_eq!(sent["party"], "boxd");
    }

    #[test]
    fn pending_cleanup_is_shown_after_the_cause() {
        let failure = failure(Next::Retry).with_cleanup(CleanupState::Pending {
            remaining: vec![
                "VM `a` still exists".into(),
                "reservation not yet released".into(),
            ],
        });
        assert_eq!(
            failure.to_string(),
            "Cloud VM boot failed at boxd: It broke. Still to clean up: VM `a` still exists; \
             reservation not yet released. Try again."
        );
    }

    #[test]
    fn cleanup_states_have_a_state_tag() {
        let pending = CleanupState::Pending {
            remaining: vec!["x".into()],
        };
        let json = serde_json::to_value(&pending).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"state":"pending","remaining":["x"]})
        );
        let nothing = serde_json::to_value(CleanupState::Nothing).unwrap();
        assert_eq!(nothing, serde_json::json!({"state":"nothing"}));
        let unknown: CleanupState = serde_json::from_str(r#"{"state":"vaporized"}"#).unwrap();
        assert_eq!(unknown, CleanupState::Unknown);
    }

    /// Every phase returns it in a `Result`; clippy's `result_large_err`
    /// fires from 128 bytes, and boxing it everywhere would hide the type.
    #[test]
    fn a_failure_stays_under_128_bytes() {
        assert!(std::mem::size_of::<LaunchFailure>() < 128);
    }

    #[test]
    fn optional_fields_may_be_missing() {
        let failure: LaunchFailure = serde_json::from_str(
            r#"{"phase":"boot","code":"BOOT_TIMEOUT","message":"m","next":"retry"}"#,
        )
        .unwrap();
        assert_eq!(failure.cleanup, CleanupState::Nothing);
        assert_eq!((failure.launch, failure.retry_after), (None, None));
    }
}

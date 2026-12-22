//! What went wrong with a turn, as far as getting it going again goes:
//! the model refused the sign-in ([`Trouble::SignIn`]), or it could not
//! be reached for a while ([`Trouble::Transient`]), or a plan or credit
//! limit ([`Trouble::PlanLimit`]). Anything else is not trouble a pause
//! fixes, and fails as before.
//!
//! A refused sign-in is a 401 or a 403 that is not Cloudflare's. No
//! credits left (402) and a plan's usage limit are [`Trouble::PlanLimit`]:
//! the owed work waits, and goes on at the reset the limit names (or,
//! naming none, when a model call works again), rather than being dropped
//! and retried on a timer.

use aura_agent::{AgentError, AgentLoopResult};

/// Trouble a pause or a retry may get a turn past, and its reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Trouble {
    /// The model's route refused the sign-in behind the request
    SignIn(String),
    /// The model was out of reach: a timeout, overload, an upstream 5xx,
    /// a dropped connection or stream
    Transient(String),
    /// A plan's usage limit or the account's credits ran out. The work
    /// waits; it is not retried until a model call succeeds.
    PlanLimit(String),
}

impl Trouble {
    /// The trouble of a local turn that ended in `result`, whose events
    /// said the route refused its credentials when `credentials_rejected`.
    pub(crate) fn of_turn(
        result: &Result<AgentLoopResult, AgentError>,
        credentials_rejected: bool,
    ) -> Option<Self> {
        match result {
            Ok(result) if result.insufficient_credits || result.limit_reached => {
                let why = result.llm_error.clone().unwrap_or_else(|| {
                    if result.limit_reached {
                        "plan limit reached".to_string()
                    } else {
                        "insufficient credits".to_string()
                    }
                });
                Some(Self::PlanLimit(why))
            }
            Ok(result) => {
                let why = result.llm_error.clone()?;
                if credentials_rejected {
                    Some(Self::SignIn(why))
                } else if result.llm_unavailable {
                    Some(Self::Transient(why))
                } else {
                    None
                }
            }
            Err(AgentError::Reason(error))
                if error.is_insufficient_credits() || error.limit_reached().is_some() =>
            {
                Some(Self::PlanLimit(error.to_string()))
            }
            Err(AgentError::Reason(error)) if error.rejects_credentials() => {
                Some(Self::SignIn(error.to_string()))
            }
            Err(error) if error.is_unavailable() => Some(Self::Transient(error.to_string())),
            Err(_) => None,
        }
    }

    /// The trouble a cloud turn's failure `message` names, read from its
    /// text: the machine sends only that.
    pub(crate) fn of_message(message: &str) -> Option<Self> {
        let lower = message.to_ascii_lowercase();
        let has = |words: &[&str]| words.iter().any(|word| lower.contains(word));
        if names_a_spent_limit(&lower)
            || has(&["402", "insufficient credits", "insufficient_credits"])
        {
            return Some(Self::PlanLimit(message.to_string()));
        }
        if aura_engine_cloud::error::names_its_party(message) {
            return Self::of_cloud_failure(message, &lower);
        }
        let cloudflare = lower.contains("cloudflare");
        // The machine's provider refusing it is no model sign-in.
        let fleet = has(&["boxd ", "managed fleet"]);
        let refused = !fleet
            && (has(&["401", "unauthorized", "authentication_error", "revoked"])
                || (lower.contains("403") && !cloudflare)
                || (lower.contains("forbidden") && !cloudflare));
        if refused {
            return Some(Self::SignIn(message.to_string()));
        }
        let unreachable = has(&[
            "408",
            "429",
            "529",
            "500",
            "502",
            "503",
            "504",
            "overloaded",
            "rate limit",
            "rate_limit",
            "timed out",
            "timeout",
            "connection",
            "stream",
            "stopped answering",
        ]) || cloudflare;
        unreachable.then(|| Self::Transient(message.to_string()))
    }
}

impl Trouble {
    /// The trouble in a cloud failure that says who stopped it. Its
    /// digits are its own (a machine's name, a request id, the Aura API's
    /// status), so only its words are read: a refused model selection is
    /// no model sign-in, and a request id holding `403` is no status.
    fn of_cloud_failure(message: &str, lower: &str) -> Option<Self> {
        let unanswered = [
            "did not answer",
            "could not be reached",
            "answered http 5",
            "answered http 408",
        ];
        unanswered
            .iter()
            .any(|sign| lower.contains(sign))
            .then(|| Self::Transient(message.to_string()))
    }
}

/// Whether the lowercase error text `lower` says a plan's or an
/// account's usage limit ran out, as [`aura_model::LimitReached`] and
/// ChatGPT word it. Not a rate limit ("Rate limit reached for ...") or a
/// machine limit.
pub(crate) fn names_a_spent_limit(lower: &str) -> bool {
    lower.contains("plan limit reached") || lower.contains("usage limit reached")
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_model::ReasonerError;

    #[test]
    fn a_cloud_turns_failure_is_read_from_its_text() {
        let sign_in = |m: &str| Some(Trouble::SignIn(m.to_string()));
        let transient = |m: &str| Some(Trouble::Transient(m.to_string()));
        let cases = [
            (
                "API error (status 401): OAuth access token has been revoked",
                sign_in("API error (status 401): OAuth access token has been revoked"),
            ),
            (
                "authentication_error: invalid x-api-key",
                sign_in("authentication_error: invalid x-api-key"),
            ),
            (
                "API error (status 403): forbidden",
                sign_in("API error (status 403): forbidden"),
            ),
            (
                "API error (status 408): Request timed out",
                transient("API error (status 408): Request timed out"),
            ),
            (
                "overloaded_error: Overloaded",
                transient("overloaded_error: Overloaded"),
            ),
            (
                "Rate limited: retry after 7 seconds",
                transient("Rate limited: retry after 7 seconds"),
            ),
            (
                "API error (status 503): unavailable",
                transient("API error (status 503): unavailable"),
            ),
            (
                "Cloudflare block (403)",
                transient("Cloudflare block (403)"),
            ),
            (
                "its machine stopped answering before the turn ended",
                transient("its machine stopped answering before the turn ended"),
            ),
            ("API error (status 400): bad request", None),
            (
                "Insufficient credits: 402",
                Some(Trouble::PlanLimit("Insufficient credits: 402".to_string())),
            ),
            ("parse error: bad json", None),
            ("prompt is too long", None),
        ];
        for (message, expected) in cases {
            assert_eq!(Trouble::of_message(message), expected, "{message}");
        }
    }

    #[test]
    fn a_cloud_failure_that_names_its_party_is_read_by_its_words_not_its_digits() {
        use aura_engine_cloud::error::ApiFault;
        use aura_engine_cloud::CloudError;
        // A request id is hex: any status can turn up in one.
        let refused = "Cloud model selection failed on the node: The node on VM \
                       `aura-vm-4010000000000000000000000000403a-21` is a build from before \
                       model selection. This machine needs replacing: start this member on a \
                       new VM. (request 401403500502503504529a0c1d2e3f40)";
        assert_eq!(Trouble::of_message(refused), None);
        let api = |fault| CloudError::Api { op: "model", fault }.to_string();
        for status in [401, 403, 404, 409] {
            let text = api(ApiFault::Status(status));
            assert_eq!(Trouble::of_message(&text), None, "{text}");
        }
        let down = [
            ApiFault::Status(503),
            ApiFault::Status(500),
            ApiFault::Status(408),
            ApiFault::Unreachable,
            ApiFault::TimedOut(std::time::Duration::from_secs(30)),
        ];
        for fault in down {
            let text = api(fault);
            assert_eq!(
                Trouble::of_message(&text),
                Some(Trouble::Transient(text.clone())),
                "{text}"
            );
        }
        // A spent plan stays a plan limit, whoever reports it.
        let spent = "Cloud model selection failed at the model provider: Claude plan limit \
                     reached (weekly window); it resets in 3d 4h.";
        assert!(matches!(
            Trouble::of_message(spent),
            Some(Trouble::PlanLimit(_))
        ));
    }

    #[test]
    fn a_machine_its_provider_refuses_is_no_sign_in() {
        let refused =
            "boxd get failed (PermissionDenied): managed fleet request failed: HTTP 403 Forbidden";
        assert_eq!(Trouble::of_message(refused), None);
    }

    #[test]
    fn a_cloud_turns_rate_limit_is_held_but_its_spent_limit_is_not() {
        let rate = "Rate limit reached for gpt-5 on tokens per min. Please try again in 2s.";
        assert_eq!(
            Trouble::of_message(rate),
            Some(Trouble::Transient(rate.to_string()))
        );
        for spent in [
            "node n1 turn failed: Claude plan limit reached (weekly window); it resets in 3d 4h.",
            "Usage limit reached; it resets in 1d 0h.",
        ] {
            assert_eq!(
                Trouble::of_message(spent),
                Some(Trouble::PlanLimit(spent.to_string())),
                "{spent}"
            );
        }
    }

    /// A turn that ran to its end on the model error `error`.
    fn ended_with(error: &str, unavailable: bool) -> AgentLoopResult {
        AgentLoopResult {
            llm_error: Some(error.to_string()),
            llm_unavailable: unavailable,
            ..AgentLoopResult::default()
        }
    }

    #[test]
    fn a_local_turns_trouble_comes_from_its_result() {
        let revoked = "API error (status 401): OAuth access token has been revoked";
        assert_eq!(
            Trouble::of_turn(&Ok(ended_with(revoked, true)), true),
            Some(Trouble::SignIn(revoked.to_string()))
        );
        assert_eq!(
            Trouble::of_turn(&Ok(ended_with("timeout", true)), false),
            Some(Trouble::Transient("timeout".to_string()))
        );
        assert_eq!(
            Trouble::of_turn(&Ok(ended_with("bad request", false)), false),
            None
        );
        let credits = Ok(AgentLoopResult {
            insufficient_credits: true,
            llm_error: Some("402".to_string()),
            ..AgentLoopResult::default()
        });
        assert!(matches!(
            Trouble::of_turn(&credits, true),
            Some(Trouble::PlanLimit(_))
        ));
        assert_eq!(
            Trouble::of_turn(&Ok(AgentLoopResult::default()), false),
            None
        );

        let refused = Err(AgentError::Reason(ReasonerError::Api {
            status: 401,
            message: "revoked".to_string(),
        }));
        assert!(matches!(
            Trouble::of_turn(&refused, false),
            Some(Trouble::SignIn(_))
        ));
        let timed_out = Err(AgentError::Reason(ReasonerError::Timeout));
        assert!(matches!(
            Trouble::of_turn(&timed_out, false),
            Some(Trouble::Transient(_))
        ));
        let parse = Err(AgentError::Reason(ReasonerError::Parse("x".to_string())));
        assert_eq!(Trouble::of_turn(&parse, false), None);
    }

    /// A spent plan limit parks the turn instead of dropping what it owes.
    /// It is not retried on a timer.
    #[test]
    fn a_spent_limit_is_parked() {
        let limit = aura_model::LimitReached {
            plan: Some(aura_model::Plan::Claude),
            status: 429,
            window: Some("7d".to_string()),
            resets_at: None,
            wait: None,
            message: "429 Too Many Requests".to_string(),
            request_id: None,
            extra_usage: None,
            account: None,
        };
        let ended = Ok(AgentLoopResult {
            limit_reached: true,
            ..ended_with(&limit.to_string(), true)
        });
        assert!(matches!(
            Trouble::of_turn(&ended, false),
            Some(Trouble::PlanLimit(_))
        ));
        let failed = Err(AgentError::Reason(ReasonerError::LimitReached(Box::new(
            limit,
        ))));
        assert!(matches!(
            Trouble::of_turn(&failed, false),
            Some(Trouble::PlanLimit(_))
        ));
    }
}

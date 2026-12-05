//! Which linked plan account holds an agent, as the user is told it.
//!
//! The model layer names the accounts that refused a call in its error
//! ([`aura_core_auth::name_accounts`]); a cloud member's failure text
//! carries that the same. Everything that shows a held agent reads the
//! account back from the hold's reason here, and turns the provider's raw
//! error into a short plain reason.
//!
//! ## Invariants
//!
//! - An account is named only when the error names it. None named is
//!   said plainly ([`UNKNOWN_ACCOUNT`]): it is never guessed, not even
//!   from only one account being linked.
//! - Nothing here reads a credential; the names hold provider, tier and
//!   email only.

use crate::event_loop::subagents::{AgentHub, LiveState};
use aura_core_types::AgentId;

/// What a hold whose error names no account says of its account.
pub(crate) const UNKNOWN_ACCOUNT: &str = "account unknown";

/// Why the account is unknown, for text that has room to say so.
pub(crate) const UNKNOWN_WHY: &str =
    "Aura can't tell which account it was: the error doesn't name one";

/// Most characters of a raw reason kept when no plain one fits.
const RAW_CHARS: usize = 200;

/// The hold reason `why` without the accounts it names, and those
/// accounts (`Claude Max, ann@example.com`); none when it names none.
pub(crate) fn held_accounts(why: &str) -> (String, Vec<String>) {
    aura_core_auth::accounts_named(why)
}

/// `accounts` as one phrase: `Claude Max, ann@example.com`, several
/// joined by ` and `, or [`UNKNOWN_ACCOUNT`] for none.
pub(crate) fn account_text(accounts: &[String]) -> String {
    if accounts.is_empty() {
        return UNKNOWN_ACCOUNT.to_string();
    }
    accounts.join(" and ")
}

/// The sign-in command that links `accounts` again: `/login claude`
/// when they are all of one plan, else `/login`.
pub(crate) fn login_command(accounts: &[String]) -> &'static str {
    let all = |prefix: &str| !accounts.is_empty() && accounts.iter().all(|a| a.starts_with(prefix));
    if all("Claude") {
        "/login claude"
    } else if all("OpenAI ChatGPT") {
        "/login chatgpt"
    } else {
        "/login"
    }
}

/// A short plain reason for the refused sign-in `why`, without the
/// provider's JSON: `the access token was revoked (401)`.
pub(crate) fn sign_in_reason(why: &str) -> String {
    let lower = why.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    let status = ["401", "403"].into_iter().find(|code| lower.contains(code));
    let reason = if has(&["revoked"]) {
        "the access token was revoked"
    } else if has(&["expired"]) {
        "the access token expired"
    } else if has(&["is linked", "not linked", "no account"]) {
        "no account is linked"
    } else if has(&["x-api-key", "api key", "api_key"]) {
        "the API key was refused"
    } else if status == Some("403") || has(&["forbidden", "permission"]) {
        "the provider refused it access"
    } else if status.is_some() || has(&["unauthorized", "authentication", "invalid"]) {
        "the provider refused the sign-in"
    } else {
        return plain_error(why);
    };
    match status {
        Some(code) => format!("{reason} ({code})"),
        None => reason.to_string(),
    }
}

/// `why` without a JSON body the provider sent along, and at most
/// [`RAW_CHARS`] characters, without its final stop.
pub(crate) fn plain_error(why: &str) -> String {
    let why = why.split_once('{').map_or(why, |(before, _)| before);
    let why = why.trim().trim_end_matches(['-', ':', ',', ' ']);
    let why: String = why.chars().take(RAW_CHARS).collect();
    why.trim().trim_end_matches('.').to_string()
}

/// What a chat says while its agent waits for a sign-in, refused for
/// `why`: the account to sign in again and a plain reason.
pub(crate) fn sign_in_note(why: &str) -> String {
    let (why, accounts) = held_accounts(why);
    let reason = sign_in_reason(&why);
    let login = login_command(&accounts);
    let after = "It carries on by itself once a model call works again, and tries again every \
                 15 minutes or so meanwhile.";
    if accounts.is_empty() {
        format!("Waiting for sign-in: {reason}. {UNKNOWN_WHY}; sign in again (`{login}`). {after}")
    } else {
        format!(
            "Waiting for sign-in on {}: {reason}. Sign that account in again (`{login}`). {after}",
            account_text(&accounts)
        )
    }
}

/// The account `agent` is held on, while a refused sign-in or a plan
/// limit holds it: [`account_text`], so [`UNKNOWN_ACCOUNT`] when its
/// error names none.
pub(crate) fn held_account(hub: &AgentHub, agent: AgentId) -> Option<String> {
    match hub.live_state(agent) {
        LiveState::SignIn(why) | LiveState::PlanLimit(why) => {
            Some(account_text(&held_accounts(&why).1))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REVOKED: &str = "API error (status 401): 401 Unauthorized - {\"type\":\"error\",\
        \"error\":{\"type\":\"authentication_error\",\"message\":\"OAuth access token has been \
        revoked.\"}}";

    #[test]
    fn a_sign_in_note_names_the_account_and_a_plain_reason() {
        let why = format!("{REVOKED} (account: Claude Max, ann@example.com)");
        let note = sign_in_note(&why);
        assert!(
            note.starts_with(
                "Waiting for sign-in on Claude Max, ann@example.com: the access token was \
                 revoked (401). Sign that account in again (`/login claude`)."
            ),
            "{note}"
        );
        assert!(!note.contains('{'), "no JSON: {note}");
    }

    #[test]
    fn a_sign_in_note_says_when_the_account_is_unknown() {
        let note = sign_in_note(REVOKED);
        assert!(note.contains(UNKNOWN_WHY), "{note}");
        assert!(note.contains("(`/login`)"), "{note}");
        assert!(!note.contains("Claude"), "nothing guessed: {note}");
    }

    #[test]
    fn reasons_are_short_and_plain() {
        let cases = [
            (REVOKED, "the access token was revoked (401)"),
            (
                "authentication_error: OAuth token has expired",
                "the access token expired",
            ),
            (
                "API error (status 403): forbidden",
                "the provider refused it access (403)",
            ),
            (
                "authentication_error: invalid x-api-key",
                "the API key was refused",
            ),
            (
                "no claude account is linked; run `aura login claude`",
                "no account is linked",
            ),
            ("something odd {\"a\":1}", "something odd"),
        ];
        for (why, expected) in cases {
            assert_eq!(sign_in_reason(why), expected, "{why}");
        }
    }

    #[test]
    fn several_accounts_read_as_one_phrase() {
        let two = vec![
            "Claude Max, ann@example.com".to_string(),
            "OpenAI ChatGPT Plus, bob@example.com".to_string(),
        ];
        assert_eq!(
            account_text(&two),
            "Claude Max, ann@example.com and OpenAI ChatGPT Plus, bob@example.com"
        );
        assert_eq!(login_command(&two), "/login");
        assert_eq!(account_text(&[]), UNKNOWN_ACCOUNT);
        assert_eq!(login_command(&two[1..]), "/login chatgpt");
    }
}

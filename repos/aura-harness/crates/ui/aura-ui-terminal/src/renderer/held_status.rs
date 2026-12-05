//! What a member's second row says while it is held, its work kept: on a
//! refused sign-in or a plan limit, and on which linked account, so the
//! user knows which sign-in to redo or which plan ran out.

use crate::events::AgentSummary;

use super::channel_side::WAITING_FOR_SIGN_IN;

/// What a member's second row says while a plan or credit limit holds it.
pub(super) const WAITING_ON_PLAN_LIMIT: &str = "Waiting on a plan limit";

/// The row of a member held on a refused sign-in or a plan limit:
/// `Waiting for sign-in · Claude Max, ann@example.com`, or `· account
/// unknown` when its error named none. `None` when it is not held so.
pub(super) fn held_status(member: &AgentSummary) -> Option<String> {
    let said = if member.waiting_for_sign_in {
        WAITING_FOR_SIGN_IN
    } else if member.held_on_plan_limit {
        WAITING_ON_PLAN_LIMIT
    } else {
        return None;
    };
    Some(match member.held_account.as_deref() {
        Some(account) => format!("{said} \u{b7} {account}"),
        None => said.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_row_names_its_account_or_says_it_is_unknown() {
        let held = |sign_in: bool, account: Option<&str>| AgentSummary {
            waiting_for_sign_in: sign_in,
            held_on_plan_limit: !sign_in,
            held_account: account.map(str::to_string),
            ..AgentSummary::default()
        };
        let cases = [
            (
                held(true, Some("Claude Max, ann@example.com")),
                Some("Waiting for sign-in \u{b7} Claude Max, ann@example.com"),
            ),
            (
                held(true, Some("account unknown")),
                Some("Waiting for sign-in \u{b7} account unknown"),
            ),
            (
                held(false, Some("OpenAI ChatGPT Plus, bob@example.com")),
                Some("Waiting on a plan limit \u{b7} OpenAI ChatGPT Plus, bob@example.com"),
            ),
            (held(true, None), Some("Waiting for sign-in")),
            (AgentSummary::default(), None),
        ];
        for (member, expected) in cases {
            assert_eq!(held_status(&member).as_deref(), expected);
        }
    }
}

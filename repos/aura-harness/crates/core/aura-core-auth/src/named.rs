//! Naming a plan's linked account in text: an error a plan's account
//! refused carries which account it was, so a held agent's notes can say
//! which sign-in to redo.
//!
//! ## Invariants
//!
//! - The name comes from [`PlanAccount`] alone: provider, tier and label
//!   (an email). It never holds a token.
//! - [`name_accounts`] writes one marker, ` (account: …)` or
//!   ` (accounts: …; …)`, that [`accounts_named`] reads back. Text with no
//!   marker names no account; nothing is guessed.

use crate::{PlanAccount, ProviderKind};

/// Opens the marker naming one account.
const ONE: &str = " (account: ";
/// Opens the marker naming several accounts.
const MANY: &str = " (accounts: ";
/// Separates the accounts of [`MANY`]; a name holds `, ` already.
const BETWEEN: &str = "; ";

impl PlanAccount {
    /// The account as the user knows it: provider, tier when known and
    /// email, e.g. `Claude Max, ann@example.com` or `OpenAI ChatGPT Plus,
    /// bob@example.com`. Holds nothing secret.
    #[must_use]
    pub fn describe(&self) -> String {
        let provider = provider_name(self.provider);
        let plan = match self.plan.as_deref().map(str::trim) {
            Some(tier) if !tier.is_empty() => format!("{provider} {tier}"),
            _ => provider.to_string(),
        };
        match self.label.trim() {
            "" => plan,
            label => format!("{plan}, {label}"),
        }
    }
}

/// The provider as an account's name says it: the ChatGPT plan is
/// OpenAI's.
fn provider_name(provider: ProviderKind) -> &'static str {
    match provider {
        ProviderKind::Chatgpt => "OpenAI ChatGPT",
        other => other.label(),
    }
}

/// `message` naming `accounts` ([`PlanAccount::describe`]) at its end;
/// `message` as it is for none.
#[must_use]
pub fn name_accounts(message: &str, accounts: &[&PlanAccount]) -> String {
    let names: Vec<String> = accounts.iter().map(|account| account.describe()).collect();
    match names.as_slice() {
        [] => message.to_string(),
        [one] => format!("{message}{ONE}{one})"),
        many => format!("{message}{MANY}{})", many.join(BETWEEN)),
    }
}

/// `text` without the accounts [`name_accounts`] named in it, and those
/// accounts; `text` as it is and none when it names none.
#[must_use]
pub fn accounts_named(text: &str) -> (String, Vec<String>) {
    let found = [ONE, MANY]
        .into_iter()
        .filter_map(|opener| Some((text.rfind(opener)?, opener)))
        .max_by_key(|(at, _)| *at);
    let Some((at, opener)) = found else {
        return (text.to_string(), Vec::new());
    };
    let inside = &text[at + opener.len()..];
    let Some(close) = inside.find(')') else {
        return (text.to_string(), Vec::new());
    };
    let names: Vec<String> = inside[..close]
        .split(BETWEEN)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect();
    let rest = format!("{}{}", &text[..at], &inside[close + 1..]);
    (rest, names)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(provider: ProviderKind, label: &str, plan: Option<&str>) -> PlanAccount {
        PlanAccount {
            id: format!("link-{label}"),
            provider,
            label: label.to_string(),
            plan: plan.map(str::to_string),
        }
    }

    #[test]
    fn an_account_is_described_by_provider_tier_and_email() {
        let cases = [
            (
                account(ProviderKind::Claude, "ann@example.com", Some("Max")),
                "Claude Max, ann@example.com",
            ),
            (
                account(ProviderKind::Claude, "ann@example.com", None),
                "Claude, ann@example.com",
            ),
            (
                account(ProviderKind::Chatgpt, "bob@example.com", Some("Plus")),
                "OpenAI ChatGPT Plus, bob@example.com",
            ),
            (account(ProviderKind::Claude, "", Some("Pro")), "Claude Pro"),
        ];
        for (account, expected) in cases {
            assert_eq!(account.describe(), expected);
        }
    }

    #[test]
    fn named_accounts_read_back() {
        let ann = account(ProviderKind::Claude, "ann@example.com", Some("Max"));
        let bob = account(ProviderKind::Claude, "bob@example.com", None);
        let why = "API error (status 401): OAuth access token has been revoked.";

        let one = name_accounts(why, &[&ann]);
        assert_eq!(
            one,
            "API error (status 401): OAuth access token has been revoked. \
             (account: Claude Max, ann@example.com)"
        );
        assert_eq!(
            accounts_named(&one),
            (
                why.to_string(),
                vec!["Claude Max, ann@example.com".to_string()]
            )
        );

        let two = name_accounts(why, &[&ann, &bob]);
        assert_eq!(
            accounts_named(&two),
            (
                why.to_string(),
                vec![
                    "Claude Max, ann@example.com".to_string(),
                    "Claude, bob@example.com".to_string()
                ]
            )
        );
    }

    #[test]
    fn text_naming_no_account_names_none() {
        let why = "API error (status 401): OAuth access token has been revoked.";
        assert_eq!(name_accounts(why, &[]), why);
        assert_eq!(accounts_named(why), (why.to_string(), Vec::new()));
    }

    #[test]
    fn a_marker_inside_wrapping_text_is_read_and_removed() {
        let ann = account(ProviderKind::Claude, "ann@example.com", Some("Max"));
        let inner = name_accounts("API error (status 401): revoked", &[&ann]);
        let wrapped = format!("node n1 turn failed: {inner}; giving up");
        assert_eq!(
            accounts_named(&wrapped),
            (
                "node n1 turn failed: API error (status 401): revoked; giving up".to_string(),
                vec!["Claude Max, ann@example.com".to_string()]
            )
        );
    }
}

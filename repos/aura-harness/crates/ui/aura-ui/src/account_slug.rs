//! The two-letter slug that stands for an account in the status line
//! under the chat input: `CM` for a Claude Max plan, `OR` for
//! OpenRouter. The one place that maps an account's label to its slug,
//! so the terminal and the desktop show the same letters.
//!
//! The UI knows an account by the label it is given: a plan's display
//! name (`Claude Max 20x`, `Claude ×2`, `ChatGPT Pro`, `OpenRouter`),
//! `zOS` for the zOS sign-in, or `local` when signed out.

/// The slug of a label with no letters or digits to make one from.
pub const UNKNOWN_SLUG: &str = "??";

/// Known accounts, most specific first: the first entry whose words
/// begin the label's words wins.
const SLUGS: [(&[&str], &str); 9] = [
    (&["claude", "max"], "CM"),
    (&["claude", "pro"], "CP"),
    (&["claude", "team"], "CT"),
    (&["claude", "enterprise"], "CE"),
    (&["claude"], "CL"),
    (&["chatgpt"], "CG"),
    (&["openrouter"], "OR"),
    (&["zos"], "ZO"),
    (&["local"], "LO"),
];

/// The two-letter slug for the account labelled `label`, in capitals.
///
/// Case is ignored, and so is a trailing account count (`×2`). A label
/// the table doesn't know takes the initials of its first two words
/// (`Gemini Advanced` gives `GA`), or the first two characters of its
/// only word (`Mistral` gives `MI`, `X` gives `X?`), counting ASCII
/// letters and digits only; with none of those it is [`UNKNOWN_SLUG`].
#[must_use]
pub fn account_slug(label: &str) -> String {
    let words: Vec<String> = label
        .split_whitespace()
        .filter(|word| !word.starts_with('×'))
        .map(str::to_lowercase)
        .collect();
    let known = SLUGS.iter().find(|(prefix, _)| {
        prefix.len() <= words.len() && prefix.iter().zip(&words).all(|(p, w)| p == w)
    });
    match known {
        Some((_, slug)) => (*slug).to_string(),
        None => fallback_slug(&words),
    }
}

/// The slug of a label the table doesn't know, from its `words`.
fn fallback_slug(words: &[String]) -> String {
    let cleaned: Vec<String> = words
        .iter()
        .map(|word| {
            word.chars()
                .filter(char::is_ascii_alphanumeric)
                .map(|c| c.to_ascii_uppercase())
                .collect::<String>()
        })
        .filter(|word| !word.is_empty())
        .collect();
    let mut slug: String = match cleaned.as_slice() {
        [] => return UNKNOWN_SLUG.to_string(),
        [only] => only.chars().take(2).collect(),
        [first, second, ..] => first
            .chars()
            .take(1)
            .chain(second.chars().take(1))
            .collect(),
    };
    while slug.len() < 2 {
        slug.push('?');
    }
    slug
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_accounts_have_their_slugs() {
        let cases = [
            ("Claude Max 20x", "CM"),
            ("Claude Max 5x", "CM"),
            ("Claude Max", "CM"),
            ("Claude Pro", "CP"),
            ("Claude Team", "CT"),
            ("Claude Enterprise", "CE"),
            ("Claude", "CL"),
            ("Claude ×2", "CL"),
            ("Claude Max 20x ×2", "CM"),
            ("ChatGPT Pro", "CG"),
            ("ChatGPT Plus", "CG"),
            ("ChatGPT ×3", "CG"),
            ("OpenRouter", "OR"),
            ("zOS", "ZO"),
            ("local", "LO"),
        ];
        for (label, slug) in cases {
            assert_eq!(account_slug(label), slug, "{label}");
        }
    }

    #[test]
    fn case_and_spacing_do_not_matter() {
        assert_eq!(account_slug("claude max 20X"), "CM");
        assert_eq!(account_slug("  OPENROUTER  "), "OR");
        assert_eq!(account_slug("Zos"), "ZO");
    }

    #[test]
    fn unknown_accounts_fall_back_to_initials_or_first_letters() {
        let cases = [
            ("Gemini Advanced", "GA"),
            ("Gemini Advanced Plus", "GA"),
            ("Mistral", "MI"),
            ("mistral", "MI"),
            ("X", "X?"),
            ("Grok ×2", "GR"),
            ("Claudette", "CL"),
            ("Open Router", "OR"),
            ("4o Mini", "4M"),
            ("Ünïcode Plan", "NP"),
            ("!!! ???", UNKNOWN_SLUG),
            ("", UNKNOWN_SLUG),
            ("×2", UNKNOWN_SLUG),
        ];
        for (label, slug) in cases {
            assert_eq!(account_slug(label), slug, "{label:?}");
        }
    }

    #[test]
    fn every_slug_is_two_characters() {
        for label in ["Claude Max 20x", "Mistral", "X", "", "a b c", "日本語"] {
            assert_eq!(account_slug(label).chars().count(), 2, "{label:?}");
        }
    }
}

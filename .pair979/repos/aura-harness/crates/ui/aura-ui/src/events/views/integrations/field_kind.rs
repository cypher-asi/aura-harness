//! What values an integration's setting takes, so a front end checks a
//! value before it sends it. [`IntegrationFieldKind::reject`] says what
//! the engine's check (`aura_engine_integrations::FieldKind::reject`)
//! says, word for word; the engine checks again and stays the judge.

use serde::{Deserialize, Serialize};

/// The values a setting takes.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum IntegrationFieldKind {
    /// Any text
    #[default]
    Text,
    /// An `http://` or `https://` URL
    Url,
    /// `true` or `false`
    Bool,
    /// One of `choices`
    Choice {
        /// What it may be, in order
        choices: Vec<String>,
    },
    /// A number within the bounds given; a whole one when `integer`
    Number {
        /// Lowest allowed
        min: Option<f64>,
        /// Highest allowed
        max: Option<f64>,
        /// Whether it must be a whole number
        integer: bool,
    },
}

// The bounds come from manifests, which never hold NaN, so equality is
// total for every kind that is ever built.
impl Eq for IntegrationFieldKind {}

impl IntegrationFieldKind {
    /// Why `value` doesn't fit, if it doesn't. An empty value clears the
    /// setting and always fits.
    #[must_use]
    pub fn reject(&self, value: &str) -> Option<String> {
        let value = value.trim();
        if value.is_empty() {
            return None;
        }
        match self {
            Self::Text => None,
            Self::Url => (!(value.starts_with("https://") || value.starts_with("http://")))
                .then(|| "must be an http:// or https:// URL".to_string()),
            Self::Bool => {
                (!matches!(value, "true" | "false")).then(|| "must be true or false".to_string())
            }
            Self::Choice { choices } => (!choices.iter().any(|choice| choice == value))
                .then(|| format!("must be one of {}", choices.join(", "))),
            Self::Number { min, max, integer } => reject_number(value, *min, *max, *integer),
        }
    }

    /// The values a choice steps through: `true` and `false` for a bool,
    /// its choices for a choice; none for the rest, which are typed.
    #[must_use]
    pub fn choices(&self) -> Vec<String> {
        match self {
            Self::Bool => vec!["true".to_string(), "false".to_string()],
            Self::Choice { choices } => choices.clone(),
            Self::Text | Self::Url | Self::Number { .. } => Vec::new(),
        }
    }
}

/// Why `value` isn't a number within `min` and `max` (whole when
/// `integer`), if it isn't.
fn reject_number(value: &str, min: Option<f64>, max: Option<f64>, integer: bool) -> Option<String> {
    let Ok(number) = value.parse::<f64>() else {
        return Some("must be a number".to_string());
    };
    if !number.is_finite() || (integer && number.fract() != 0.0) {
        return Some(if integer {
            "must be a whole number".to_string()
        } else {
            "must be a number".to_string()
        });
    }
    if let Some(min) = min.filter(|min| number < *min) {
        return Some(format!("must be at least {min}"));
    }
    max.filter(|max| number > *max)
        .map(|max| format!("must be at most {max}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(min: Option<f64>, max: Option<f64>, integer: bool) -> IntegrationFieldKind {
        IntegrationFieldKind::Number { min, max, integer }
    }

    #[test]
    fn each_kind_rejects_what_does_not_fit() {
        let choice = IntegrationFieldKind::Choice {
            choices: vec!["a".into(), "b".into()],
        };
        let cases: [(&IntegrationFieldKind, &str, Option<&str>); 12] = [
            (&IntegrationFieldKind::Text, "anything", None),
            (&IntegrationFieldKind::Url, "https://x", None),
            (
                &IntegrationFieldKind::Url,
                "x.com",
                Some("must be an http:// or https:// URL"),
            ),
            (&IntegrationFieldKind::Bool, "true", None),
            (
                &IntegrationFieldKind::Bool,
                "yes",
                Some("must be true or false"),
            ),
            (&choice, "b", None),
            (&choice, "c", Some("must be one of a, b")),
            (&number(None, None, false), "2.5", None),
            (&number(None, None, false), "x", Some("must be a number")),
            (
                &number(None, None, true),
                "2.5",
                Some("must be a whole number"),
            ),
            (
                &number(Some(1.0), None, true),
                "0",
                Some("must be at least 1"),
            ),
            (
                &number(None, Some(8.0), true),
                "9",
                Some("must be at most 8"),
            ),
        ];
        for (kind, value, said) in cases {
            assert_eq!(kind.reject(value).as_deref(), said, "{kind:?} {value}");
        }
    }

    #[test]
    fn an_empty_value_clears_and_always_fits() {
        assert_eq!(IntegrationFieldKind::Url.reject("  "), None);
        assert_eq!(number(Some(1.0), None, true).reject(""), None);
    }

    #[test]
    fn a_kind_round_trips_and_defaults_to_text() {
        let kind = number(Some(0.0), Some(4.0), true);
        let json = serde_json::to_string(&kind).unwrap();
        assert_eq!(
            serde_json::from_str::<IntegrationFieldKind>(&json).unwrap(),
            kind
        );
        assert_eq!(IntegrationFieldKind::default(), IntegrationFieldKind::Text);
    }
}

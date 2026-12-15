//! Where the gateway reads its settings: the process environment, or a
//! fixed set (tests). Every setting is optional, and an empty value
//! counts as unset, so a deployment with no variables at all still
//! starts.

use std::collections::HashMap;

/// The gateway's settings, by name.
#[derive(Debug, Clone, Default)]
pub struct Settings {
    values: HashMap<String, String>,
}

impl Settings {
    /// The process environment. A variable whose name or value isn't
    /// UTF-8 is skipped rather than stopping the gateway.
    pub fn from_process_env() -> Self {
        let values = std::env::vars_os()
            .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
            .collect();
        Self { values }
    }

    /// Exactly `pairs`, nothing from the environment.
    pub fn from_pairs<K, V>(pairs: impl IntoIterator<Item = (K, V)>) -> Self
    where
        K: Into<String>,
        V: Into<String>,
    {
        let values = pairs
            .into_iter()
            .map(|(name, value)| (name.into(), value.into()))
            .collect();
        Self { values }
    }

    /// The setting `name`, with an empty value counted as unset.
    pub fn get(&self, name: &str) -> Option<String> {
        self.values
            .get(name)
            .filter(|value| !value.is_empty())
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::Settings;

    #[test]
    fn an_empty_value_is_unset() {
        let settings = Settings::from_pairs([("A", ""), ("B", "b")]);
        assert_eq!(settings.get("A"), None);
        assert_eq!(settings.get("B").as_deref(), Some("b"));
        assert_eq!(settings.get("C"), None);
    }
}

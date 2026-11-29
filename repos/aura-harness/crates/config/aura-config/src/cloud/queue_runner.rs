//! The merge queue's cloud runner (`docs/merge-queue-runner.md`): off
//! unless the user turns it on, since an always-on machine costs money
//! with no one around.
//!
//! | Env var | Type | Default |
//! | --- | --- | --- |
//! | `AURA_QUEUE_RUNNER` | bool | `false`: the hub runs the queue |
//! | `AURA_QUEUE_RUNNER_SIZE` | machine size | the largest the org's boxd quota allows |
//! | `AURA_QUEUE_RUNNER_IDLE` | `hibernate`, `suspend` or `awake` | `hibernate` |
//! | `AURA_QUEUE_RUNNER_IDLE_SECS` | u64 | `7200` |

use crate::ConfigError;

use super::{parse_number, parse_switch, MachineSize, MachineSizeError};

/// `AURA_QUEUE_RUNNER`.
pub const AURA_QUEUE_RUNNER: &str = "AURA_QUEUE_RUNNER";
/// `AURA_QUEUE_RUNNER_SIZE`.
pub const AURA_QUEUE_RUNNER_SIZE: &str = "AURA_QUEUE_RUNNER_SIZE";
/// `AURA_QUEUE_RUNNER_IDLE`.
pub const AURA_QUEUE_RUNNER_IDLE: &str = "AURA_QUEUE_RUNNER_IDLE";
/// `AURA_QUEUE_RUNNER_IDLE_SECS`.
pub const AURA_QUEUE_RUNNER_IDLE_SECS: &str = "AURA_QUEUE_RUNNER_IDLE_SECS";

/// What a runner with nothing queued does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RunnerIdle {
    /// Hibernates after the idle time: disk-only billing; the hub wakes
    /// it on the next push
    #[default]
    Hibernate,
    /// Goes to standby after the idle time: memory kept, and billed
    Suspend,
    /// Stays awake
    Awake,
}

/// Settings of the merge queue's cloud runner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueueRunnerConfig {
    /// Whether the runner lands the queue; off, the hub does as always
    pub enabled: bool,
    /// Its machine's size; `None` takes the largest the org's quota
    /// allows, as boxd says at runtime
    pub size: Option<MachineSize>,
    /// What it does when idle
    pub idle: RunnerIdle,
    /// Idle seconds before it does it
    pub idle_secs: u64,
}

impl Default for QueueRunnerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            size: None,
            idle: RunnerIdle::Hibernate,
            idle_secs: 7200,
        }
    }
}

impl QueueRunnerConfig {
    /// Read the process environment.
    ///
    /// # Errors
    /// [`ConfigError::InvalidValue`] naming the variable that doesn't parse.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Read settings through `lookup`.
    ///
    /// # Errors
    /// As [`Self::from_env`].
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let get = |name: &str| {
            lookup(name)
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        };
        let defaults = Self::default();
        let idle = match get(AURA_QUEUE_RUNNER_IDLE).as_deref() {
            None | Some("hibernate") => RunnerIdle::Hibernate,
            Some("suspend") => RunnerIdle::Suspend,
            Some("awake") => RunnerIdle::Awake,
            Some(other) => {
                return Err(ConfigError::InvalidValue {
                    name: AURA_QUEUE_RUNNER_IDLE,
                    raw: other.to_string(),
                    message: "expected hibernate, suspend or awake".to_string(),
                })
            }
        };
        Ok(Self {
            enabled: parse_switch(&get, AURA_QUEUE_RUNNER, defaults.enabled)?,
            size: parse_size_named(&get)?,
            idle,
            idle_secs: parse_number(&get, AURA_QUEUE_RUNNER_IDLE_SECS)?
                .unwrap_or(defaults.idle_secs),
        })
    }
}

/// `AURA_QUEUE_RUNNER_SIZE`, read as `AURA_CLOUD_SIZE` is.
fn parse_size_named(
    get: &impl Fn(&str) -> Option<String>,
) -> Result<Option<MachineSize>, ConfigError> {
    get(AURA_QUEUE_RUNNER_SIZE)
        .map(|raw| {
            raw.parse()
                .map_err(|err: MachineSizeError| ConfigError::InvalidValue {
                    name: AURA_QUEUE_RUNNER_SIZE,
                    raw,
                    message: err.to_string(),
                })
        })
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(vars: &[(&str, &str)]) -> Result<QueueRunnerConfig, ConfigError> {
        QueueRunnerConfig::from_lookup(|name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_string())
        })
    }

    #[test]
    fn the_runner_is_off_unless_turned_on() {
        let config = read(&[]).unwrap();
        assert!(!config.enabled);
        assert_eq!(config.size, None, "the largest the quota allows");
        assert_eq!(config.idle, RunnerIdle::Hibernate);
        assert_eq!(config.idle_secs, 7200);
    }

    #[test]
    fn every_setting_is_read_and_a_bad_one_is_named() {
        let config = read(&[
            (AURA_QUEUE_RUNNER, "on"),
            (AURA_QUEUE_RUNNER_SIZE, "16x64"),
            (AURA_QUEUE_RUNNER_IDLE, "awake"),
            (AURA_QUEUE_RUNNER_IDLE_SECS, "60"),
        ])
        .unwrap();
        assert!(config.enabled);
        assert_eq!(config.size, Some(MachineSize::S16x64));
        assert_eq!(config.idle, RunnerIdle::Awake);
        assert_eq!(config.idle_secs, 60);
        let bad = read(&[(AURA_QUEUE_RUNNER_IDLE, "nap")]).unwrap_err();
        assert!(bad.to_string().contains(AURA_QUEUE_RUNNER_IDLE), "{bad}");
    }
}

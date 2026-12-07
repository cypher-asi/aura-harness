//! A project's checkpoint settings: the optional committed
//! `.aura/checkpoints.toml`, else the defaults the requirements name.

use aura_engine_cloud::fleet::MachineEnd;
use serde::Deserialize;
use std::path::Path;

/// Where a project keeps its checkpoint settings.
pub(crate) const CONFIG_FILE: &str = ".aura/checkpoints.toml";

/// How a project's members are checkpointed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct CheckpointConfig {
    /// Minutes between checkpoints while a member works (R1.3)
    pub(crate) interval_minutes: u64,
    /// Minutes unsaved before a member's work is at risk (R4.2)
    pub(crate) at_risk_minutes: u64,
    /// Size limit of a checkpoint's uncommitted files, MB (R7.2)
    pub(crate) max_checkpoint_mb: u64,
    /// Days archived members' worktrees and refs are kept (R5.1)
    pub(crate) keep_days: u64,
    /// Failed checkpoints in a row before a member's work is at risk (R1.5)
    pub(crate) failures_before_at_risk: u32,
    /// Which cloud machines destroyed without a copy are kept, hibernated,
    /// for `keep_days` (R5.1)
    pub(crate) keep_machines: KeepMachines,
}

/// Which machines a destroy without a copy keeps for recovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum KeepMachines {
    /// Those whose work no confirmed checkpoint covers
    #[default]
    Unsaved,
    /// Every one
    All,
    /// None: destroyed, as before
    None,
}

impl Default for CheckpointConfig {
    fn default() -> Self {
        Self {
            interval_minutes: 10,
            at_risk_minutes: 30,
            max_checkpoint_mb: 100,
            keep_days: 7,
            failures_before_at_risk: 3,
            keep_machines: KeepMachines::Unsaved,
        }
    }
}

impl CheckpointConfig {
    /// The settings of the project in `folder`: its file's, the defaults
    /// for what it doesn't say, or all the defaults without a file or with
    /// one that doesn't parse (logged).
    pub(crate) fn load(folder: &Path) -> Self {
        let path = folder.join(CONFIG_FILE);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        Self::parse(&text).unwrap_or_else(|error| {
            tracing::warn!(path = %path.display(), %error, "Bad checkpoint settings; using the defaults");
            Self::default()
        })
    }

    /// The settings `text` holds, at least a minute apart.
    pub(crate) fn parse(text: &str) -> Result<Self, toml::de::Error> {
        let mut config: Self = toml::from_str(text)?;
        config.interval_minutes = config.interval_minutes.max(1);
        config.at_risk_minutes = config.at_risk_minutes.max(1);
        config.failures_before_at_risk = config.failures_before_at_risk.max(1);
        Ok(config)
    }
}

/// Most days a recovery window lasts, whatever a project says: far past
/// any use, and safe to turn into a duration.
const MOST_KEEP_DAYS: u64 = 36_500;

/// Whether something archived at `archived_at` is past a recovery window
/// of `keep_days` at `now` (R5.1, R7.1). Without an archive time it is.
pub(crate) fn past_window(
    archived_at: Option<chrono::DateTime<chrono::Utc>>,
    keep_days: u64,
    now: chrono::DateTime<chrono::Utc>,
) -> bool {
    let days = i64::try_from(keep_days.min(MOST_KEEP_DAYS)).unwrap_or(0);
    let keep = chrono::Duration::days(days);
    archived_at.is_none_or(|at| now.signed_duration_since(at) >= keep)
}

/// What becomes of a member's machine destroyed without a copy, under
/// `config`, its work `covered` by a confirmed checkpoint or not: kept
/// for `keep_days` when `keep_machines` says so, else destroyed.
pub(crate) fn machine_end(config: &CheckpointConfig, covered: bool) -> MachineEnd {
    let keep = match config.keep_machines {
        KeepMachines::None => false,
        KeepMachines::All => true,
        KeepMachines::Unsaved => !covered,
    };
    let days = config.keep_days.min(MOST_KEEP_DAYS);
    if !keep || days == 0 {
        return MachineEnd::Destroy;
    }
    MachineEnd::Keep(std::time::Duration::from_secs(days * 24 * 3600))
}

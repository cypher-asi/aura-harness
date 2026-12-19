//! What the HOST tab and the footer's placement switch show: the host an
//! agent runs on, local or cloud, its resources, addresses, status and,
//! for cloud machines, its cost.
//!
//! Built by the app ([`UiCommand::SetHost`](crate::events::UiCommand))
//! and drawn by any front end; nothing here reads the system itself.

use crate::icon::Icon;
use serde::{Deserialize, Serialize};

/// Where an agent runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlacementView {
    /// On this machine.
    #[default]
    Local,
    /// On its own cloud machine.
    Cloud,
}

impl PlacementView {
    /// The footer label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Cloud => "cloud",
        }
    }

    /// The mark before the footer's label and after a cloud agent's name:
    /// [`Icon::Laptop`] for this machine (not [`Icon::Home`], the dock's
    /// Home app) or [`Icon::Cloud`], drawn by the front end when it draws
    /// icons itself (`hosted`). Both take two columns: the cloud's second
    /// is blank, since one column is too narrow to make a cloud out, so
    /// the desktop window draws it across both, and the laptop's glyph
    /// is wide.
    #[must_use]
    pub fn mark(self, hosted: bool) -> String {
        match self {
            Self::Local => Icon::Laptop.glyph(hosted).to_owned(),
            Self::Cloud => format!("{} ", Icon::Cloud.glyph(hosted)),
        }
    }

    /// The other placement.
    #[must_use]
    pub const fn flipped(self) -> Self {
        match self {
            Self::Local => Self::Cloud,
            Self::Cloud => Self::Local,
        }
    }

    /// What the footer switch says while an agent moves away from here.
    #[must_use]
    pub const fn moving_label(self) -> &'static str {
        match self {
            Self::Local => "moving to cloud",
            Self::Cloud => "bringing back",
        }
    }
}

/// The footer switch of one agent.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PlacementState {
    /// Where the agent runs.
    pub placement: PlacementView,
    /// A move under way (`moving to cloud`, `pulling changes`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moving: Option<String>,
    /// The machine's state when in the cloud (`ready`, `asleep`, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine_state: Option<String>,
    /// Whether the agent's cloud machine is asleep: nothing is read from
    /// it until it wakes.
    #[serde(default)]
    pub asleep: bool,
    /// Whether cloud mode is set up (a boxd key is loaded).
    pub cloud_ready: bool,
    /// The user who placed the agent, when it is not the one signed in
    /// here: only they can move or manage it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// The name of the cloud machine it runs on (`aura-rus3-1a2b`), when
    /// the fleet knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    /// The hex id of the placed agent whose machine it runs on, when that
    /// is another agent: it was spawned there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runs_on: Option<String>,
    /// What its cloud machine has cost so far and costs now, on the
    /// agent placed on that machine only, so it is counted once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine_cost: Option<MachineCostView>,
}

/// A cloud machine's cost as a member's card shows it, written out by
/// the app ([`format_money`]).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MachineCostView {
    /// What it has cost so far (`€0.4210`): boxd's meter plus the
    /// estimate since, recorded on the machine's ledger.
    pub total: String,
    /// What it costs now, per hour (`€0.0510/h`); `None` while asleep or
    /// before two samples.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per_hour: Option<String>,
}

/// One labelled fact in the HOST tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostFact {
    /// Label (`CPU`, `Memory`, `IP`).
    pub label: String,
    /// Value as shown.
    pub value: String,
    /// A share 0-100 to draw as a bar, when the fact is a use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<u8>,
    /// Near its limit: the value and its bar are shown in the accent.
    #[serde(default)]
    pub warn: bool,
}

impl HostFact {
    /// A plain fact.
    #[must_use]
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            percent: None,
            warn: false,
        }
    }

    /// A fact with a use bar.
    #[must_use]
    pub fn with_percent(mut self, percent: f64) -> Self {
        let clamped = percent.clamp(0.0, 100.0).round();
        // In 0..=100 after the clamp.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let value = clamped as u8;
        self.percent = Some(value);
        self.warn = value >= 90;
        self
    }
}

/// A titled group of facts.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HostSection {
    /// Title (`MACHINE`, `RESOURCES`, `NETWORK`, `COST`, `EVENTS`).
    pub title: String,
    /// Its facts.
    pub facts: Vec<HostFact>,
}

/// One host in the project view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostRow {
    /// Agent, hex.
    pub agent_id: String,
    /// Agent's display name.
    pub agent: String,
    /// Host name (`this machine`, `aura-re36-3f9c`).
    pub host: String,
    /// State label.
    pub state: String,
    /// Cost per hour as shown, or empty for local.
    pub per_hour: String,
    /// Cost so far as shown, or empty for local.
    pub total: String,
    /// The user whose plan and money the agent spends, when another
    /// user's agents share the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
}

/// The merge queue's cloud runner, as the HOST tab lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerRow {
    /// Its programmed agent instance's code (`MRU1`), which names it in
    /// AGENTS; empty before it has one.
    #[serde(default)]
    pub code: String,
    /// The repository it lands for (`owner/name`).
    pub repo: String,
    /// Its machine (`aura-queue-1a2b3c4d`), once there is one.
    pub machine: String,
    /// Its size (`16x64`).
    pub size: String,
    /// Where it is: `starting`, `landing`, `idle`, `hibernated`,
    /// `unreachable: merges wait`, `can't start: merges wait`,
    /// `fallback: the hub lands` or `stopped: the hub lands`.
    pub state: String,
    /// The build its node runs (`build 0cc721d3a1e4`, or `build
    /// 0cc721d3a1e4, not this app's 2e0123be9d98` while it is behind),
    /// or empty before it was linked.
    #[serde(default)]
    pub build: String,
    /// What an hour costs in that state (`€0.94/h`).
    pub per_hour: String,
    /// Spent today so far (`€2.10 today`).
    pub today: String,
}

/// Buttons the HOST tab offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostAction {
    /// Pull the cloud agent's changes into the project.
    Pull,
    /// Put the machine to sleep now.
    Sleep,
    /// Wake the machine.
    Wake,
    /// Move the agent to the other placement.
    Flip,
    /// Stop the merge queue's cloud runner: the hub takes the queue back
    /// and the machine hibernates.
    StopRunner,
    /// `/local force`: bring the agent back without copying from its
    /// machine, which no route reaches, once its loss was shown.
    MoveAnyway,
    /// `/local all`: use saved local copies and hand back every merge queue.
    LocalAll,
    /// `/cloud destroy`: destroy the agent's machine, keeping the agent
    /// (it runs here until `/cloud` places it again). Asked twice: the
    /// first shows what it loses.
    Destroy,
    /// Replace the agent's machine: destroy it and start the agent on a
    /// fresh one, as a coordinator's `cloud_replace` does. Asked twice,
    /// as [`Self::Destroy`]; refused while the machine holds uncommitted
    /// or unpushed work, or can't be read.
    Replace,
    /// `/cloud revoke-hub confirm`: revoke the user's cloud hub's access
    /// to aura-api and stop its machine (`docs/cloud-isolation.md` I9).
    /// Not about the agent on screen; the first `/cloud revoke-hub` only
    /// says what it does.
    RevokeHub,
    /// "Renew cloud hub access" (a channel coordinator's menu,
    /// `/cloud renew-hub`): renew the user's cloud hub's grant with their
    /// sign-in, adding the scopes it lacks (`hub:github`). Not about the
    /// agent on screen.
    RenewHubAccess,
}

/// What the first `/cloud revoke-hub` says before anything is done.
pub const REVOKE_HUB_WARNING: &str =
    "This revokes your cloud hub's access to aura-api and stops its machine; \
     agents on member machines keep their work, but the hub stops placing and copying. \
     Run `/cloud revoke-hub confirm` to do it.";

impl HostAction {
    /// Button label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pull => "pull changes",
            Self::Sleep => "sleep",
            Self::Wake => "wake",
            Self::Flip => "move",
            Self::StopRunner => "stop queue runner",
            Self::MoveAnyway => "run locally from saved copy",
            Self::LocalAll => "run all locally",
            Self::Destroy => "destroy machine",
            Self::Replace => "replace machine",
            Self::RevokeHub => "revoke cloud hub",
            Self::RenewHubAccess => "renew cloud hub access",
        }
    }
}

/// What `/cloud machines` and `/cloud destroy-machine` ask about the
/// signed-in account's cloud machines, which need no agent on screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloudMachinesRequest {
    /// List them, each with its state and the agent recorded on it.
    List,
    /// Destroy the one named, when no agent is recorded on it and this
    /// app doesn't use it, freeing its slot.
    Destroy {
        /// Its name (`aura-vm-…`)
        name: String,
    },
}

/// A live preview link: a port of the agent's host the user may open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostLink {
    /// Its label (`web`).
    pub label: String,
    /// Where it opens. A cloud link's URL carries the token that opens it,
    /// so it is never logged.
    pub url: String,
    /// The port it reaches on the host.
    pub port: u16,
    /// The agent that published it, when another than the one on screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

/// Everything the HOST tab shows for the agent on screen.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HostView {
    /// Agent, hex.
    pub agent_id: String,
    /// Where it runs.
    pub placement: PlacementView,
    /// Headline (`this machine · n3o-desk`, `boxd · aura-re36-3f9c`).
    pub title: String,
    /// Status line (`● ready · up 2h 14m · sleeps in 4m`).
    pub status: String,
    /// Groups of facts.
    pub sections: Vec<HostSection>,
    /// Buttons that apply now.
    pub actions: Vec<HostAction>,
    /// Every host of the project, for the project scope.
    pub project: Vec<HostRow>,
    /// The merge queue's cloud runners, when any runs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runners: Vec<RunnerRow>,
    /// Project totals (`3 cloud machines · €0.42/h est. · €1.80 today`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_total: Option<String>,
    /// When the facts were sampled, `HH:MM:SS`; shown for sleeping
    /// machines, whose facts are the last known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<String>,
    /// The live preview links on the host, under the title.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<HostLink>,
    /// What the LINKS section says instead of links, or under them
    /// (`links return when the machine wakes`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links_note: Option<String>,
}

/// Bytes as `12.3 GiB`.
#[must_use]
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    #[allow(clippy::cast_precision_loss)]
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// An amount with its currency: `€0.42`, `$1.20`, `0.42 GBP`.
#[must_use]
pub fn format_money(amount: f64, currency: &str) -> String {
    let digits = if amount.abs() < 0.1 { 4 } else { 2 };
    match currency.to_ascii_lowercase().as_str() {
        "eur" => format!("€{amount:.digits$}"),
        "usd" => format!("${amount:.digits$}"),
        other => format!("{amount:.digits$} {}", other.to_ascii_uppercase()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(16 * 1024 * 1024 * 1024), "16.0 GiB");
        assert_eq!(format_money(0.42, "eur"), "€0.42");
        assert_eq!(format_money(0.0016, "eur"), "€0.0016");
        assert_eq!(format_money(1.2, "usd"), "$1.20");
    }

    #[test]
    fn percent_facts_warn_when_nearly_full() {
        let fact = HostFact::new("Disk", "95 GiB").with_percent(95.4);
        assert_eq!(fact.percent, Some(95));
        assert!(fact.warn);
        assert!(!HostFact::new("CPU", "4").with_percent(20.0).warn);
    }

    #[test]
    fn placements_flip_and_label() {
        assert_eq!(PlacementView::Local.flipped(), PlacementView::Cloud);
        assert_eq!(PlacementView::Cloud.label(), "cloud");
        assert_eq!(PlacementView::default(), PlacementView::Local);
        assert_eq!(PlacementView::Local.moving_label(), "moving to cloud");
        assert_eq!(PlacementView::Cloud.moving_label(), "bringing back");
    }

    #[test]
    fn the_local_mark_is_the_laptop_not_homes_house() {
        assert_eq!(PlacementView::Local.mark(false), "💻");
        assert_eq!(PlacementView::Local.mark(true), Icon::Laptop.hosted());
        for hosted in [false, true] {
            let mark = PlacementView::Local.mark(hosted);
            assert!(!mark.contains(Icon::Home.codepoint()), "{mark:?}");
            assert!(!mark.contains(Icon::Home.fallback()), "{mark:?}");
        }
    }
}

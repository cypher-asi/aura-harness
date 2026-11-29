//! The agents panel's tabs: which app is in front, how its header bar
//! lays them out, and the order keys move through them.

use super::super::tab_bar::TabLayout;

/// Views of the agents panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AgentsTab {
    /// Channels: shared conversations with a coordinator and its agents.
    Channels,
    /// Live agents: the ones the user talks to and the instances they spawned.
    #[default]
    Projects,
    /// The roster of permanent agents that can be spawned by name.
    Roster,
    /// Benchmarks: the same work on two arms (Gate or a model), their
    /// cost and how well they did. Its tab is an icon at the bar's end.
    Bench,
    /// Agents moved out of the projects list, until restored. Its tab is
    /// an icon, the first of the bar's three.
    Archive,
    /// Every integration with an external service, and its status. Its
    /// tab is an icon just before BENCH's.
    Integrations,
    /// Workflows: steps that run on a schedule, a webhook or an event.
    Workflows,
}

impl AgentsTab {
    /// Every tab, in the order Alt+digit numbers them. A tab keeps its
    /// digit when its place on the bar changes (BENCH, ARCHIVE and
    /// INTEGRATIONS are icons now), and tabs added later come last.
    pub const ALL: [Self; 7] = [
        Self::Channels,
        Self::Projects,
        Self::Roster,
        Self::Bench,
        Self::Archive,
        Self::Integrations,
        Self::Workflows,
    ];

    /// The tabs the header bar labels; the icon tabs follow them.
    pub const LABELLED: [Self; 4] = [
        Self::Channels,
        Self::Projects,
        Self::Roster,
        Self::Workflows,
    ];

    /// The tabs the header bar draws as icons after its labels, from left
    /// to right: ARCHIVE's box, INTEGRATIONS' plug, BENCH's wrench.
    pub const ICON_TABS: [Self; 3] = [Self::Archive, Self::Integrations, Self::Bench];

    /// The tab drawn as an icon at the bar's end, after the others in
    /// [`Self::ICON_TABS`].
    pub const ICON_TAB: Self = Self::Bench;

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Channels => "CHANNELS",
            Self::Projects => "PROJECTS",
            Self::Roster => "AGENTS",
            Self::Bench => "BENCH",
            Self::Archive => "ARCHIVE",
            Self::Integrations => "INTEGRATIONS",
            Self::Workflows => "WORKFLOWS",
        }
    }

    /// Label for header bars too narrow for `label`.
    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Channels => "CHN",
            Self::Projects => "PRJ",
            Self::Roster => "AGT",
            Self::Bench => "BEN",
            Self::Archive => "ARC",
            Self::Integrations => "INT",
            Self::Workflows => "WFL",
        }
    }

    /// What a tab drawn as an icon shows instead of its label, two
    /// columns wide: ARCHIVE's box, INTEGRATIONS' plug or BENCH's
    /// wrench. The desktop window draws its own.
    #[must_use]
    pub const fn icon(self) -> Option<&'static str> {
        match self {
            Self::Archive => Some("📦"),
            Self::Bench => Some("🔧"),
            Self::Integrations => Some("🔌"),
            _ => None,
        }
    }

    /// The name shown beside a tab drawn as an icon while the pointer is
    /// over it, which its icon alone does not spell out.
    #[must_use]
    pub const fn tooltip(self) -> Option<&'static str> {
        match self {
            Self::Archive => Some("Archive"),
            Self::Bench => Some("Bench"),
            Self::Integrations => Some("Integrations"),
            _ => None,
        }
    }

    /// The next tab (`forward`) or the one before, wrapping, for Left /
    /// Right: in the order the bar draws them, the labels then the icons.
    pub(in crate::app) const fn shifted(self, forward: bool) -> Self {
        match (self, forward) {
            (Self::Channels, true) | (Self::Roster, false) => Self::Projects,
            (Self::Projects, true) | (Self::Workflows, false) => Self::Roster,
            (Self::Roster, true) | (Self::Archive, false) => Self::Workflows,
            (Self::Workflows, true) | (Self::Integrations, false) => Self::Archive,
            (Self::Archive, true) | (Self::Bench, false) => Self::Integrations,
            (Self::Integrations, true) | (Self::Channels, false) => Self::Bench,
            (Self::Bench, true) | (Self::Projects, false) => Self::Channels,
        }
    }

    /// The tab Alt+`digit` brings to the front: 1 to 7, in [`Self::ALL`]'s
    /// order.
    #[must_use]
    pub fn numbered(digit: char) -> Option<Self> {
        let index = digit.to_digit(10)?.checked_sub(1)?;
        Self::ALL.get(usize::try_from(index).ok()?).copied()
    }

    /// The labelled tabs' cells in a header bar `width` columns wide: the
    /// width the bar leaves them beside the icon tabs. The renderer draws
    /// the bar with this layout and clicks are mapped back through it.
    #[must_use]
    pub fn layout(width: u16) -> TabLayout<Self> {
        TabLayout::new(Self::LABELLED, Self::label, Self::short_label, width)
    }
}

//! The agents panel's lists: which app is in front, the order its
//! sections stack in, and the order keys move through them.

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
    /// digit when its place in the panel changes, and tabs added later
    /// come last.
    pub const ALL: [Self; 7] = [
        Self::Channels,
        Self::Projects,
        Self::Roster,
        Self::Bench,
        Self::Archive,
        Self::Integrations,
        Self::Workflows,
    ];

    /// The agents panel's sections, from top to bottom: the lists used
    /// most first, BENCH and ARCHIVE last.
    pub const SECTIONS: [Self; 7] = [
        Self::Channels,
        Self::Projects,
        Self::Roster,
        Self::Workflows,
        Self::Integrations,
        Self::Bench,
        Self::Archive,
    ];

    /// Its place in [`Self::SECTIONS`].
    #[must_use]
    pub fn section_index(self) -> usize {
        Self::SECTIONS
            .iter()
            .position(|&tab| tab == self)
            .unwrap_or(0)
    }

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

    /// The tab Alt+`digit` brings to the front: 1 to 7, in [`Self::ALL`]'s
    /// order.
    #[must_use]
    pub fn numbered(digit: char) -> Option<Self> {
        let index = digit.to_digit(10)?.checked_sub(1)?;
        Self::ALL.get(usize::try_from(index).ok()?).copied()
    }
}

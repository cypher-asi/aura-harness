//! The tabs of the right-hand panel below the Record panel.

use super::super::tab_bar::TabLayout;
use crate::icon::Icon;

/// Views of the right-hand panel below the Record panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidePanelTab {
    /// The open channel's members: its coordinator and the agents it
    /// spawned. Listed only while a channel is open, first.
    ChannelMembers,
    /// The open channel's description, coordinator, project and branch.
    /// Listed only while a channel is open, after TASKS.
    ChannelInfo,
    /// The merges of the open channel's merge queue, newest first.
    /// Listed only while a channel is open, right after MEMBERS.
    ChannelQueue,
    /// What happened in the open channel, newest first: every message
    /// the user posted, each one a jump back to it in the chat, and the
    /// merges that landed. Listed only while a channel is open, last,
    /// after INFO.
    ChannelHistory,
    /// File tree of the active agent's workspace: the FILES tab.
    #[default]
    Files,
    /// The git repo the active agent works in: its uncommitted changes, a
    /// timeline of its commits, pushes, pulls and PRs, and its branches,
    /// tags and worktrees.
    Repo,
    /// Live agent turns, spawned agents and background commands. Its tab
    /// is an icon, [`Icon::Activity`], just before HOST's, so the
    /// labelled tabs fit in full.
    Processes,
    /// The host the agent on screen runs on, this machine or its cloud
    /// machine: resources, addresses, status and cost. Its tab is an
    /// icon at the bar's end.
    Host,
    /// Live feed of recorded steps and harness decisions.
    Trace,
    /// Work agents did or are doing, grouped under the plans they work
    /// on, each plan with its todos and each task with what is done and
    /// left. Listed in a channel too, after QUEUE, where it lists the
    /// whole project's work.
    Tasks,
}

impl SidePanelTab {
    /// The tabs listed while no channel is open: the agent app's, in the
    /// order the bar draws them, PROCESSES' and HOST's icons last.
    const OUTSIDE_CHANNEL: [Self; 6] = [
        Self::Files,
        Self::Repo,
        Self::Trace,
        Self::Tasks,
        Self::Processes,
        Self::Host,
    ];

    /// The tabs of [`Self::OUTSIDE_CHANNEL`] the bar labels; PROCESSES and
    /// HOST are icons after them. PROCESSES, the longest label, is an
    /// icon so that the others fit in full: every labelled cell is as
    /// wide as the widest label.
    const LABELLED: [Self; 4] = [Self::Files, Self::Repo, Self::Trace, Self::Tasks];

    /// The tabs drawn as icons left of [`Self::icon_tab`]'s while no
    /// channel is open, from left to right.
    pub const LEAD_ICONS: [Self; 1] = [Self::Processes];

    /// The tabs listed while a channel is open, in the order the bar
    /// draws them: who is in it, what lands, what is being done, what it
    /// is, then what happened. TASKS is the agent app's tab too; none of
    /// its others is listed.
    const IN_CHANNEL: [Self; 5] = [
        Self::ChannelMembers,
        Self::ChannelQueue,
        Self::Tasks,
        Self::ChannelInfo,
        Self::ChannelHistory,
    ];

    /// The tabs the header bar lists, in order, with a channel open or
    /// not.
    #[must_use]
    pub const fn tabs(channel_open: bool) -> &'static [Self] {
        if channel_open {
            &Self::IN_CHANNEL
        } else {
            &Self::OUTSIDE_CHANNEL
        }
    }

    /// Whether this is one of a channel's own tabs, listed only while a
    /// channel is open.
    #[must_use]
    pub const fn is_channel_tab(self) -> bool {
        matches!(
            self,
            Self::ChannelMembers | Self::ChannelInfo | Self::ChannelQueue | Self::ChannelHistory
        )
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ChannelMembers => "MEMBERS",
            Self::ChannelInfo => "INFO",
            Self::ChannelQueue => "QUEUE",
            Self::ChannelHistory => "HISTORY",
            Self::Files => "FILES",
            Self::Repo => "REPO",
            Self::Processes => "PROCESSES",
            Self::Host => "HOST",
            Self::Trace => "TRACE",
            Self::Tasks => "TASKS",
        }
    }

    /// The icon a tab drawn as an icon shows instead of its label:
    /// PROCESSES' activity pulse or HOST's computer.
    #[must_use]
    pub const fn icon(self) -> Option<Icon> {
        match self {
            Self::Processes => Some(Icon::Activity),
            Self::Host => Some(Icon::Computer),
            _ => None,
        }
    }

    /// What the terminal draws for HOST's icon: [`Icon::Computer`]'s
    /// glyph, then a blank, since one column is too narrow to make a
    /// computer out. The desktop window draws its own title bars, so
    /// this is always the plain glyph. Other icon tabs are written
    /// through [`crate::App::icon`].
    #[must_use]
    pub const fn icon_glyph(self) -> Option<&'static str> {
        match self {
            Self::Host => Some(COMPUTER_GLYPH),
            _ => None,
        }
    }

    /// The tab the bar draws as an icon at its end, with a channel open
    /// or not.
    #[must_use]
    pub const fn icon_tab(channel_open: bool) -> Option<Self> {
        if channel_open {
            None
        } else {
            Some(Self::Host)
        }
    }

    /// The tabs the bar draws as icons left of [`Self::icon_tab`]'s, from
    /// left to right, with a channel open or not: PROCESSES' pulse
    /// outside a channel, none in one.
    #[must_use]
    pub const fn lead_icon_tabs(channel_open: bool) -> &'static [Self] {
        if channel_open {
            &[]
        } else {
            &Self::LEAD_ICONS
        }
    }

    /// Label for header bars too narrow for `label`.
    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::ChannelMembers => "MBR",
            Self::ChannelInfo => "INF",
            Self::ChannelQueue => "QUE",
            // HOST is HST.
            Self::ChannelHistory => "HIS",
            Self::Files => "FLS",
            Self::Repo => "RPO",
            Self::Processes => "PRC",
            Self::Host => "HST",
            Self::Trace => "TRC",
            Self::Tasks => "TSK",
        }
    }

    /// The labelled tabs' cells in a header bar `width` columns wide, as
    /// drawn and as clicks are mapped back, with a channel open or not.
    #[must_use]
    pub fn layout(width: u16, channel_open: bool) -> TabLayout<Self> {
        if channel_open {
            TabLayout::new(Self::IN_CHANNEL, Self::label, Self::short_label, width)
        } else {
            TabLayout::new(Self::LABELLED, Self::label, Self::short_label, width)
        }
    }
}

/// [`Icon::Computer`]'s plain glyph and the blank after it.
const COMPUTER_GLYPH: &str = "🖥 ";

#[cfg(test)]
mod icon_tests {
    use super::super::super::tab_bar::TabFit;
    use super::*;

    #[test]
    fn hosts_tab_draws_the_computers_glyph_and_a_blank() {
        let glyph = SidePanelTab::Host.icon_glyph().unwrap_or_default();
        assert_eq!(glyph, format!("{} ", Icon::Computer.fallback()));
    }

    #[test]
    fn the_bar_labels_files_repo_trace_and_tasks_then_processes_pulse() {
        let labels: Vec<&str> = SidePanelTab::LABELLED
            .iter()
            .map(|tab| tab.label())
            .collect();
        assert_eq!(labels, ["FILES", "REPO", "TRACE", "TASKS"]);
        assert_eq!(SidePanelTab::default(), SidePanelTab::Files);
        assert_eq!(SidePanelTab::Files.short_label(), "FLS");
        assert_eq!(
            SidePanelTab::lead_icon_tabs(false),
            [SidePanelTab::Processes]
        );
        assert_eq!(SidePanelTab::Processes.icon(), Some(Icon::Activity));
        assert_eq!(SidePanelTab::icon_tab(false), Some(SidePanelTab::Host));
        assert!(SidePanelTab::lead_icon_tabs(true).is_empty());
        assert_eq!(SidePanelTab::icon_tab(true), None);
    }

    #[test]
    fn every_tab_is_listed_once_in_the_order_drawn() {
        let drawn: Vec<SidePanelTab> = SidePanelTab::LABELLED
            .iter()
            .chain(SidePanelTab::lead_icon_tabs(false))
            .copied()
            .chain(SidePanelTab::icon_tab(false))
            .collect();
        assert_eq!(drawn, SidePanelTab::tabs(false));
    }

    #[test]
    fn labels_are_whole_in_the_room_a_channel_bar_gets() {
        // A channel's bar has no buttons: five labels, up to seven wide,
        // and their dividers need 41 columns.
        let bar = SidePanelTab::layout(41, true);
        assert_ne!(bar.fit, TabFit::Short);
        for cell in &bar.cells {
            assert_eq!(cell.label, cell.tab.label());
        }
        // Outside a channel the four labels need 25 columns.
        let bar = SidePanelTab::layout(25, false);
        assert_eq!(bar.fit, TabFit::Tight);
        for cell in &bar.cells {
            assert_eq!(cell.label, cell.tab.label());
        }
    }
}

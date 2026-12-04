//! The merge runner's panel: the MERGE RUNNER member's row opens it over
//! the chat, as another member's row opens that member's chat. It shows
//! what the runner did lately, each run it shows with its steps, and the
//! run's whole output as it comes (`renderer::merge_runner`).
//!
//! ## Invariants
//!
//! - While the panel is open the session sends each shown run's output
//!   (`WatchMergeRunner` on); any change of the view over the chat that
//!   closes it, or opens another channel's, tells the session so.
//! - The panel follows the newest output while it is scrolled to its
//!   bottom; scrolling up stops that, and scrolling back down to the
//!   bottom starts it again. Opened at a run (a merge's row in the to-do
//!   drawer), it keeps that run's heading on top as output comes, until
//!   scrolled.

use crate::app::{App, DetailView};
use crate::events::{MergeRunnerLogs, RunOutput, UiEvent};

/// The merge runner's panel over the chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunnerPanel {
    /// The channel whose repo's runner it shows
    pub channel_id: String,
    /// Whether it keeps its bottom on screen as output comes
    pub follow: bool,
    /// Its largest scroll in the last frame
    pub max_scroll: usize,
    /// The entry whose run it keeps on top, as a click on its merge in the
    /// to-do drawer asked, until scrolled
    pub focus: Option<String>,
}

impl App {
    /// Open the open channel's merge runner panel over the chat.
    pub(crate) fn open_merge_runner(&mut self) {
        self.open_runner_panel(None);
    }

    /// Open the open channel's merge runner panel at entry `entry_id`'s
    /// run, its heading on top; at its bottom when the panel doesn't show
    /// that run.
    pub(crate) fn open_merge_runner_at(&mut self, entry_id: &str) {
        self.open_runner_panel(Some(entry_id.to_string()));
    }

    fn open_runner_panel(&mut self, focus: Option<String>) {
        let Some(channel_id) = self.channels.open.clone() else {
            return;
        };
        self.open_detail(DetailView::MergeRunner(Box::new(RunnerPanel {
            channel_id,
            follow: focus.is_none(),
            max_scroll: 0,
            focus,
        })));
    }

    /// The merge runner panel over the chat, if it is open.
    #[must_use]
    pub(crate) fn runner_panel(&self) -> Option<&RunnerPanel> {
        match self.detail.view.as_ref() {
            Some(DetailView::MergeRunner(panel)) => Some(panel),
            _ => None,
        }
    }

    /// The channel whose merge runner panel is open.
    pub(in crate::app) fn runner_panel_channel(&self) -> Option<String> {
        self.runner_panel().map(|panel| panel.channel_id.clone())
    }

    /// The view over the chat changed from one showing `was`'s runner
    /// panel (or none): tell the session which panel to send output to.
    pub(in crate::app) fn runner_panel_changed(&mut self, was: Option<String>) {
        let now = self.runner_panel_channel();
        if was == now {
            return;
        }
        if let Some(channel_id) = was {
            self.try_send_event(UiEvent::WatchMergeRunner {
                channel_id,
                on: false,
            });
        }
        if let Some(channel_id) = now {
            self.try_send_event(UiEvent::WatchMergeRunner {
                channel_id,
                on: true,
            });
        }
    }

    /// Close the runner panel unless it is `channel`'s: the channel it
    /// shows closed, or another opened.
    pub(in crate::app) fn close_runner_panel_unless(&mut self, channel: Option<&str>) {
        if self
            .runner_panel_channel()
            .is_some_and(|open| Some(open.as_str()) != channel)
        {
            self.close_detail();
        }
    }

    /// The output of each run channel `channel_id`'s panel was sent.
    #[must_use]
    pub(crate) fn runner_logs(&self, channel_id: &str) -> Option<&MergeRunnerLogs> {
        self.channels.runner_logs.get(channel_id)
    }

    /// Take in more of a run's output for channel `channel_id`'s panel.
    pub(in crate::app) fn merge_runner_output(
        &mut self,
        channel_id: String,
        entry_id: &str,
        output: RunOutput,
    ) {
        let logs = self.channels.runner_logs.entry(channel_id).or_default();
        logs.apply(entry_id, output);
    }

    /// Whether the panel shows its bottom, following new output.
    #[must_use]
    pub(crate) fn detail_follows(&self) -> bool {
        self.runner_panel().is_some_and(|panel| panel.follow)
    }

    /// The panel was drawn with `max_scroll` its largest scroll and, when
    /// it keeps a run on top, that run's heading on line `focus` (`None`
    /// when it doesn't show the run: it follows its bottom then). A
    /// following panel stays at its bottom.
    pub(crate) fn runner_panel_drawn(&mut self, max_scroll: usize, focus: Option<usize>) {
        let Some(DetailView::MergeRunner(panel)) = self.detail.view.as_mut() else {
            return;
        };
        panel.max_scroll = max_scroll;
        if panel.focus.is_some() {
            match focus {
                Some(line) => self.detail.scroll = line.min(max_scroll),
                None => {
                    panel.focus = None;
                    panel.follow = true;
                }
            }
        }
        if panel.follow {
            self.detail.scroll = max_scroll;
        }
    }

    /// The panel was scrolled: it keeps no run on top any more, and
    /// follows again once at its bottom.
    pub(in crate::app) fn runner_panel_scrolled(&mut self) {
        let scroll = self.detail.scroll;
        if let Some(DetailView::MergeRunner(panel)) = self.detail.view.as_mut() {
            panel.focus = None;
            panel.follow = scroll >= panel.max_scroll;
        }
    }
}

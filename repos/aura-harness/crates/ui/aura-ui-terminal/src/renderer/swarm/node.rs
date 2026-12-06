//! One row of the SWARM tab: an agent's two rows, the channel's, or a
//! `N finished` fold row.

use super::super::agents::projects::{status_guides, tree_guides};
use super::super::agents::{agent_cloud, cloud_mark, working_icon};
use super::super::channel_archive::code_width;
use super::super::channel_side::{member_code, member_status};
use crate::app::swarm::tree::{NodeState, SwarmNode, SwarmTree};
use crate::components::{fold_chevron, CellState, StatusDot, StatusIcon};
use crate::events::{AgentSummary, MergeStateView};
use crate::member_card::DONE_MARK;
use crate::view::{ListItem, RowEnd, SecondRow};
use crate::{App, Theme};
use ratatui::style::Color;

/// What every row of one frame shares: how deep each row is drawn, for
/// the guides, and the code column's width.
pub(super) struct Look<'a> {
    depths: &'a [usize],
    code_width: usize,
}

impl<'a> Look<'a> {
    pub(super) fn new(app: &App, depths: &'a [usize]) -> Self {
        let code_width = app.open_channel().map_or(0, |c| code_width(app, c));
        Self { depths, code_width }
    }

    /// The guides to row `at`.
    fn guides(&self, at: usize) -> String {
        let depth_of = |row: usize| self.depths.get(row).copied().unwrap_or(0);
        tree_guides(&depth_of, (self.depths.len(), at), 0)
    }

    /// The two rows of `node`, drawn as the tab's row `at`.
    pub(super) fn node_item(
        &self,
        app: &App,
        (node, at): (&SwarmNode, usize),
        state: CellState,
        theme: &Theme,
    ) -> Option<ListItem> {
        let member = member_of(app, node)?;
        let guides = self.guides(at);
        let mark = cloud_mark(app, member);
        let cloud = agent_cloud(theme, app.cloud_agent_active(member), mark.as_ref());
        let (text, color) = second_row(app, (node, member), theme);
        Some(ListItem {
            second: Some(SecondRow {
                guides: status_guides(&guides),
                text,
                color,
            }),
            guides: Some(guides),
            end: Some(RowEnd::Code {
                code: member_code(app, member).map(str::to_owned),
                column: self.code_width,
            }),
            cloud: cloud.map(|cloud| crate::view::ItemCloud {
                text: cloud.text.to_owned(),
                color: cloud.color,
            }),
            ..ListItem::new(state, node_icon(app, node, theme), node.who.clone())
        })
    }

    /// The row folding `count` finished agents, drawn as the tab's row
    /// `at`: `open` while they show under it.
    pub(super) fn finished_item(
        &self,
        app: &App,
        (count, at, open): (usize, usize, bool),
        state: CellState,
        theme: &Theme,
    ) -> ListItem {
        ListItem {
            guides: Some(self.guides(at)),
            heading: true,
            ..ListItem::new(
                state,
                fold_chevron(open, app.host_icons(), theme),
                format!("{count} finished"),
            )
        }
    }
}

/// The row `node` stands for: a member of the channel, or an archived one.
fn member_of<'a>(app: &'a App, node: &SwarmNode) -> Option<&'a AgentSummary> {
    let channel = app.open_channel()?;
    let list = if node.state == NodeState::Archived {
        &channel.archived_members
    } else {
        &channel.members
    };
    list.get(node.member).filter(|member| member.id == node.id)
}

/// What `node`'s second row says, and in which color ([`second_row`]),
/// for the graph's slot of it.
pub(super) fn node_line(app: &App, node: &SwarmNode, theme: &Theme) -> Option<(String, Color)> {
    let member = member_of(app, node)?;
    Some(second_row(app, (node, member), theme))
}

/// A node's icon: the spinner while it works or starts, a red dot once
/// it failed, the fold chevron over its children, else its dot.
fn node_icon(app: &App, node: &SwarmNode, theme: &Theme) -> StatusIcon {
    let dot = |dot: StatusDot| StatusIcon::new(dot.glyph(), dot.color(theme));
    match node.state {
        NodeState::Working | NodeState::Starting => working_icon(app, &node.id, theme),
        NodeState::Failed => dot(StatusDot::Failed),
        _ if !node.children.is_empty() => {
            let open = !app.swarm().is_folded(&node.id);
            fold_chevron(open, app.host_icons(), theme)
        }
        NodeState::Held => StatusIcon::new(StatusDot::Waiting.glyph(), theme.colors.warning),
        NodeState::Done => dot(StatusDot::Ok),
        NodeState::Archived => dot(StatusDot::Off),
        NodeState::Waiting | NodeState::Idle => dot(StatusDot::Waiting),
    }
}

/// What a node's second row says, and in which color: for a failed,
/// held, starting or waiting agent the line MEMBERS shows for it; else
/// its task, its stage and progress, its merge and its queue, joined by
/// ` · ` (`Fix the parser · building 3/5 · testing build 42% · 2 queued`).
pub(super) fn second_row(
    app: &App,
    (node, member): (&SwarmNode, &AgentSummary),
    theme: &Theme,
) -> (String, Color) {
    if matches!(
        node.state,
        NodeState::Failed | NodeState::Held | NodeState::Starting | NodeState::Waiting
    ) {
        let (line, color) = member_status(app, member, theme);
        return (line.text, color);
    }
    (doing(node), theme.colors.muted)
}

/// [`second_row`]'s parts for an agent at work, at rest or archived.
pub(super) fn doing(node: &SwarmNode) -> String {
    let task = node.task.as_ref().map(|task| match node.state {
        NodeState::Done | NodeState::Archived => format!("{DONE_MARK} {task}"),
        _ => task.clone(),
    });
    let progress = node
        .progress
        .map(|(done, total)| crate::events::progress_label(done, total, node.step));
    let stage = match (node.stage, progress) {
        (Some(stage), Some(progress)) => Some(format!("{} {progress}", stage.label())),
        (Some(stage), None) => Some(stage.label().to_owned()),
        (None, progress) => progress,
    };
    let merge = node
        .merge
        .as_ref()
        .map(crate::app::swarm::merge::MergeBadge::label);
    let queued = (node.queued > 0).then(|| format!("{} queued", node.queued));
    let parts: Vec<String> = [task, stage, merge, queued].into_iter().flatten().collect();
    if !parts.is_empty() {
        return parts.join(" · ");
    }
    match node.state {
        NodeState::Working => "Working…",
        NodeState::Archived => "Archived",
        _ => "Idle",
    }
    .to_owned()
}

/// The channel's row: `#slug` and its title, then how its agents stand
/// and what its merge queue holds.
pub(super) fn channel_item(app: &App, state: CellState, theme: &Theme) -> Option<ListItem> {
    let channel = app.open_channel()?;
    let tree = app.swarm().tree();
    let queue = app.open_channel_queue();
    let broken = queue.is_some_and(|queue| queue.broken.is_some());
    let working = tree
        .nodes
        .iter()
        .any(|node| matches!(node.state, NodeState::Working | NodeState::Starting));
    let icon = if working {
        working_icon(app, &channel.id, theme)
    } else if broken {
        StatusIcon::new(StatusDot::Failed.glyph(), StatusDot::Failed.color(theme))
    } else {
        StatusIcon::new(StatusDot::Waiting.glyph(), StatusDot::Waiting.color(theme))
    };
    let color = if broken {
        crate::renderer::failure_color(theme)
    } else {
        theme.colors.muted
    };
    let title = channel.title.trim();
    Some(ListItem {
        detail: (!title.is_empty()).then(|| title.to_owned()),
        second: Some(SecondRow {
            guides: String::new(),
            text: channel_summary(tree, queue),
            color,
        }),
        ..ListItem::new(state, icon, format!("#{}", channel.slug))
    })
}

/// `2 working · 1 idle · 1 held · 1 testing · 2 queued · main broken`:
/// how many agents stand each way, and the merge queue, leaving out
/// what is none.
pub(super) fn channel_summary(
    tree: &SwarmTree,
    queue: Option<&crate::events::MergeQueueView>,
) -> String {
    let count = |states: &[NodeState]| {
        tree.nodes
            .iter()
            .filter(|node| states.contains(&node.state))
            .count()
    };
    let entries = |state: MergeStateView| {
        queue.map_or(0, |queue| {
            queue.entries.iter().filter(|e| e.state == state).count()
        })
    };
    let counts = [
        (
            count(&[NodeState::Working, NodeState::Starting, NodeState::Waiting]),
            "working",
        ),
        (count(&[NodeState::Idle, NodeState::Done]), "idle"),
        (count(&[NodeState::Held]), "held"),
        (count(&[NodeState::Failed]), "failed"),
        (entries(MergeStateView::Running), "testing"),
        (entries(MergeStateView::Queued), "queued"),
    ];
    let mut parts: Vec<String> = counts
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, said)| format!("{n} {said}"))
        .collect();
    if let Some(queue) = queue {
        if queue.broken.is_some() {
            parts.push(format!("{} broken", queue.target));
        }
        if queue.paused.is_some() {
            parts.push("queue held".to_owned());
        }
    }
    if parts.is_empty() {
        return "No members yet".to_owned();
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::swarm::tree::Role;
    use crate::events::{FactoryStage, StepShare};

    fn building(step: Option<StepShare>) -> SwarmNode {
        SwarmNode {
            id: "r1".into(),
            member: 0,
            role: Role::Member,
            level: 0,
            parent: None,
            children: Vec::new(),
            code: None,
            who: "rust-engineer".into(),
            task: Some("Phase 3".into()),
            stage: Some(FactoryStage::Building),
            progress: Some((8, 12)),
            step,
            cloud: true,
            state: NodeState::Working,
            queued: 0,
            merge: None,
            finished: false,
        }
    }

    #[test]
    fn the_row_draws_the_share_of_the_step_under_way_after_the_count() {
        let half = StepShare {
            step: 9,
            percent: 50,
        };
        assert_eq!(
            doing(&building(Some(half))),
            "Phase 3 · building 8/12 · 50%"
        );
        assert_eq!(doing(&building(None)), "Phase 3 · building 8/12");
    }
}

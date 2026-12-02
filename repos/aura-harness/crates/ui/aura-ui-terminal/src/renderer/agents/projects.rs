//! The agents panel's PROJECTS tab: projects, each over its agents and
//! the agents they spawned, with "+ New project" pinned to the bottom.

use super::drop_marks::drop_line_at;
use super::{agent_badge, agent_cloud, split_pinned, working_icon};
pub(in crate::renderer) use crate::components::DROP_RAIL;
use crate::components::{cell_style, format_ago, CellState, RowBadge, StatusDot, StatusIcon};
use crate::renderer::chrome::Body;
use crate::view::{ItemBadge, ItemButton, ItemCloud, ListItem, ListRow, ListView, RowEnd};
use crate::{
    animation::AURA_WIDTH,
    app::{AgentButton, AgentsTab, HoverTarget, MenuTarget, ProjectListRow},
    App, Icon, PaneTab, Theme,
};
use aura_core_types::time::now_ms;
use ratatui::{layout::Rect, style::Style, Frame};
use std::ops::Range;

/// Draw the PROJECTS tab into `body`, the inside of the panel bordered
/// by `area`, with "+ New project" pinned to its bottom row.
pub(super) fn render_projects(
    frame: &mut Frame,
    area: Rect,
    body: Rect,
    app: &mut App,
    theme: &Theme,
) {
    let (rows, pinned) = split_pinned(app, area, body);
    let visible = usize::from(rows.height);
    app.set_agent_rows_area(rows);
    app.set_new_project_area(pinned);
    app.sync_agents_scroll(visible);
    let first = app.agents_scroll();
    let (shown, new_project, total, drop) = build_swarm_rows(app, first..first + visible, theme);
    let list = ListView {
        rows: shown,
        first,
        total,
        pinned: Some(new_project),
        drop,
        ..ListView::default()
    };
    let body = Body::new(area, rows).with_pinned(pinned);
    let tab = PaneTab::Agents(AgentsTab::Projects);
    body.draw_list(frame, app, (tab, list), theme);
}

/// A project is its own row under a folder icon, with a "+" on the right
/// that adds an agent to it, and its agents below it, each followed by
/// the agents it spawned indented further. Each agent shows how long ago
/// it was last active on the right, then its code, padded so the codes
/// line up; a row too narrow to leave its name four columns beside the
/// code drops it. A ring spins in the
/// folder's column beside agents that are thinking; idle agents leave it
/// blank. An agent with spawns shows ▾ there, ▸ when folded over them;
/// a busy one shows the ring alone, which still folds it.
/// Every row is one line, and only the highlighted one has a background:
/// the agent shown in the chat, or the folded agent it is hidden under.
/// Projects are never highlighted. The
/// last line is "+ New project", which the panel pins to its bottom row:
///
/// ```text
///  🗁  WEBSITE                 +
///  ⢎⡱ Agent            1m AGE1
///      reviewer #1     2d REV1
///     Agent 2          5m AGE2
///  🗀  RESEARCH                +
///  …
///  +  New project
/// ```
///
/// Returns the rows in `window` of the ones that scroll, the pinned last
/// row, how many rows scroll, and where a dragged row would land. Only
/// those rows are built, so a long list costs what fits on screen.
fn build_swarm_rows(
    app: &App,
    window: Range<usize>,
    theme: &Theme,
) -> (
    Vec<ListRow>,
    ListItem,
    usize,
    Option<crate::components::DropLine>,
) {
    // While a project or agent is dragged its rows stay lit, and a line
    // in the accent color between rows marks where they go.
    let drag = app.project_drag_hit();
    let rows = app.project_rows();
    let drop_line = drag
        .as_ref()
        .and_then(|drag| drag.edge)
        .and_then(drop_line_at);
    let listed = rows.len().saturating_sub(1);
    let roots = project_roots(&rows);
    let swarm = Swarm::new(app, theme, &roots, drag.map(|drag| drag.dragged));
    let mut projects_seen = 0;
    let mut shown = Vec::with_capacity(window.len());
    let mut new_project = swarm.new_project_line(RowState {
        is_selected: false,
        is_hovered: false,
        add_hovered: false,
        pointer_on_row: false,
    });

    for (row_index, row) in rows.into_iter().enumerate() {
        if matches!(row, ProjectListRow::Project { .. }) {
            projects_seen += 1;
        }
        let pinned = matches!(row, ProjectListRow::NewProject);
        if !pinned && (row_index >= listed || !window.contains(&row_index)) {
            continue;
        }
        let state = swarm.row_state(row, row_index);
        match row {
            ProjectListRow::Project { root, expanded } => {
                shown.push(ListRow::Item(swarm.project_line(
                    root,
                    expanded,
                    projects_seen,
                    state,
                )));
            }
            ProjectListRow::EmptyProject { project } => {
                shown.push(ListRow::Item(swarm.empty_project_line(project, state)));
            }
            ProjectListRow::Agent { index } => {
                shown.push(ListRow::Item(swarm.agent_line(index, row_index, state)));
            }
            ProjectListRow::NewProject => new_project = swarm.new_project_line(state),
        }
    }
    (shown, new_project, listed, drop_line)
}

/// The root agent of every project row; a project's agents run up to the
/// next project's root.
fn project_roots(rows: &[ProjectListRow]) -> Vec<usize> {
    rows.iter()
        .filter_map(|row| match row {
            ProjectListRow::Project { root, .. } => Some(*root),
            _ => None,
        })
        .collect()
}

/// What every row of the PROJECTS tab is drawn with, worked out once a
/// frame.
struct Swarm<'s> {
    app: &'s App,
    theme: &'s Theme,
    now_ms: u64,
    /// The agent in the chat is lit, or the folded agent over it.
    shown_active: Option<usize>,
    menu_target: Option<&'s MenuTarget>,
    /// Rows of the project or agent being dragged, while one is
    dragged: Option<Range<usize>>,
    /// The root agent of each project, in order
    roots: &'s [usize],
}

/// How one row stands to the cursor and the pointer.
#[derive(Clone, Copy)]
struct RowState {
    is_selected: bool,
    is_hovered: bool,
    /// The pointer is on the row's "+"
    add_hovered: bool,
    /// The pointer is on the row or one of its buttons
    pointer_on_row: bool,
}

impl<'s> Swarm<'s> {
    fn new(
        app: &'s App,
        theme: &'s Theme,
        roots: &'s [usize],
        dragged: Option<Range<usize>>,
    ) -> Self {
        Self {
            app,
            theme,
            now_ms: now_ms(),
            shown_active: app.shown_active_agent(),
            menu_target: app.context_menu().map(|menu| &menu.target),
            dragged,
            roots,
        }
    }

    fn button_hovered(&self, button: AgentButton, row_index: usize) -> bool {
        self.app.hover() == Some(HoverTarget::agent_button(button, row_index))
    }

    fn row_state(&self, row: ProjectListRow, row_index: usize) -> RowState {
        let hover = self.app.hover();
        let is_selected = match row {
            ProjectListRow::Agent { index } => self.shown_active == Some(index),
            _ => false,
        };
        let add_hovered =
            matches!(hover, Some(HoverTarget::AddToProject(index)) if index == row_index);
        let pointer_on_row = AgentButton::ALL
            .into_iter()
            .any(|button| self.button_hovered(button, row_index))
            || matches!(hover, Some(HoverTarget::ProjectRow(index)) if index == row_index);
        let is_hovered = add_hovered
            || pointer_on_row
            || self.menu_on(row)
            || self
                .dragged
                .as_ref()
                .is_some_and(|dragged| dragged.contains(&row_index));
        RowState {
            is_selected,
            is_hovered,
            add_hovered,
            pointer_on_row,
        }
    }

    /// Whether the open context menu is for `row`.
    fn menu_on(&self, row: ProjectListRow) -> bool {
        let app = self.app;
        match (row, self.menu_target) {
            (ProjectListRow::Project { root, .. }, Some(MenuTarget::Project(key))) => {
                app.agents()[root].project_key() == key
            }
            (ProjectListRow::EmptyProject { project }, Some(MenuTarget::Project(key))) => {
                app.projects().get(project).is_some_and(|p| p.id == *key)
            }
            (ProjectListRow::Agent { index }, Some(MenuTarget::Agent(id))) => {
                app.agents()[index].id == *id
            }
            _ => false,
        }
    }

    fn project_line(
        &self,
        root: usize,
        expanded: bool,
        projects_seen: usize,
        state: RowState,
    ) -> ListItem {
        let (app, theme) = (self.app, self.theme);
        let end = self
            .roots
            .get(projects_seen)
            .copied()
            .unwrap_or(app.agents().len());
        let agents = &app.agents()[root..end];
        let icon = if !expanded && agents.iter().any(|agent| app.agent_thinking(agent)) {
            working_icon(app, theme)
        } else {
            let folder = if expanded {
                Icon::FolderOpen
            } else {
                Icon::Folder
            };
            StatusIcon::new(app.icon(folder), theme.colors.muted)
        };
        self.project_item(&project_label(&app.agents()[root]), icon, state)
    }

    fn empty_project_line(&self, project: usize, state: RowState) -> ListItem {
        let name = self
            .app
            .projects()
            .get(project)
            .map(|p| p.name.to_uppercase())
            .unwrap_or_default();
        let icon = StatusIcon::new(self.app.icon(Icon::Folder), self.theme.colors.muted);
        self.project_item(&name, icon, state)
    }

    /// A project row: its folder, its name, and "+" at the right, lit
    /// while the pointer is on it.
    fn project_item(&self, name: &str, icon: StatusIcon, state: RowState) -> ListItem {
        let cell = CellState::of(state.is_selected, state.is_hovered);
        let mut item = ListItem::new(cell, icon, name);
        item.end = Some(RowEnd::Text(self.app.icon(Icon::Add).into()));
        if state.add_hovered {
            item.end_color = Some(self.theme.colors.foreground);
        }
        item
    }

    fn agent_line(&self, index: usize, row_index: usize, state: RowState) -> ListItem {
        let (app, theme) = (self.app, self.theme);
        let agent = &app.agents()[index];
        let icon = self.agent_icon(index);
        let ago = agent.last_active_ms.map(|ms| format_ago(ms, self.now_ms));
        let cell = CellState::of(state.is_selected, state.is_hovered);
        let mut item = ListItem::new(cell, icon, agent.name.clone());
        if agent.error.is_some() {
            item.name_color = Some(crate::renderer::failure_color(theme));
        }
        item.guides = Some(spawn_guides(app.agents(), index));
        let mark = super::cloud_mark(app, agent);
        let badge = agent_badge(theme, agent.plan_mode, mark.as_ref());
        let badge = with_zos_badge(badge, agent.plan_fallback.is_some(), theme);
        item.badge = badge.map(ItemBadge::from_row);
        let cloud = agent_cloud(theme, app.cloud_agent_active(agent), mark.as_ref());
        item.cloud = cloud.map(|cloud| ItemCloud {
            text: cloud.text.to_owned(),
            color: cloud.color,
        });
        item.end = ago.map(RowEnd::Text);
        // The buttons show only under the pointer, muted like the time,
        // and the one that is hovered lights up. A selected row's time
        // is the selection color, which the button takes too.
        if state.pointer_on_row {
            let time = if state.is_selected {
                theme.colors.on_selection
            } else {
                theme.colors.muted
            };
            item.buttons = AgentButton::ALL
                .into_iter()
                .map(|button| ItemButton {
                    kind: button,
                    color: if self.button_hovered(button, row_index) && !state.is_selected {
                        theme.colors.foreground
                    } else {
                        time
                    },
                })
                .collect();
        }
        item
    }

    /// The icon column of the agent at `index`: the spinner while it
    /// works, the red failed dot once its work failed, else its fold
    /// marker, ▾ over its spawns or ▸ folded over them, blank without any.
    fn agent_icon(&self, index: usize) -> StatusIcon {
        let app = self.app;
        let marker = app.agent_has_spawns(index).then(|| {
            if app.agent_folded(index) {
                "▸"
            } else {
                "▾"
            }
        });
        // A busy agent's spinner sits in the icon column and stands in
        // for its fold marker, open or folded; clicking it still
        // folds, as `fold_marker_at` says.
        let failed = app.agents().get(index).is_some_and(|a| a.error.is_some());
        if app.agent_row_busy(index) {
            working_icon(app, self.theme)
        } else if failed {
            // The agent dot the channel panel's rows have, in its red.
            let dot = StatusDot::Failed;
            StatusIcon::new(dot.glyph(), dot.color(self.theme))
        } else {
            StatusIcon::new(marker.unwrap_or(""), self.theme.colors.muted)
        }
    }

    fn new_project_line(&self, state: RowState) -> ListItem {
        let theme = self.theme;
        let cell = cell_style(
            theme,
            CellState::of(state.is_selected, state.is_hovered),
            Style::default().fg(theme.colors.muted),
        );
        let icon = StatusIcon::new(
            self.app.icon(Icon::Add),
            cell.text.fg.unwrap_or(theme.colors.muted),
        );
        ListItem::new(
            CellState::of(state.is_selected, state.is_hovered),
            icon,
            "New project",
        )
    }
}

/// The guides of a tree row's second row, from `guides`, its first
/// row's: each level's line runs on down while more rows follow at it,
/// so an elbow onto the row runs on as a line, or ends. A channel's
/// MEMBERS and BENCH draw their detail rows under them.
pub(in crate::renderer) fn status_guides(guides: &str) -> String {
    guides.replace('├', "│").replace('└', " ")
}

/// `   │   ├`: the tree lines before the agent at `index` in `agents`.
/// Each level's line drops from the first column of its parent's name.
/// Each level the agent is under has a line down while the agent at that
/// level has more spawns below; the agent's own level ends in an elbow
/// onto it, `└` for the last of its parent's spawns. Agents at the top of
/// the tree have none.
pub(in crate::renderer) fn spawn_guides(
    agents: &[crate::events::AgentSummary],
    index: usize,
) -> String {
    spawn_guides_below(agents, index, 0)
}

/// [`spawn_guides`] for a tree drawn from an agent at depth `top`, which
/// has none: the agents under it get the first level's.
pub(in crate::renderer) fn spawn_guides_below(
    agents: &[crate::events::AgentSummary],
    index: usize,
    top: usize,
) -> String {
    let depth = agents[index].depth;
    let continues = |level: usize| {
        agents[index + 1..]
            .iter()
            .map(|agent| agent.depth)
            .take_while(|&depth| depth >= level)
            .any(|depth| depth == level)
    };
    let lead = " ".repeat(AURA_WIDTH + 1);
    let mut guides = String::with_capacity(depth.saturating_sub(top) * (lead.len() + 3));
    for level in top + 1..=depth {
        let more = continues(level);
        guides.push_str(&lead);
        guides.push_str(match (level == depth, more) {
            (false, true) => "│",
            (false, false) => " ",
            (true, true) => "├",
            (true, false) => "└",
        });
    }
    guides
}

fn project_label(agent: &crate::events::AgentSummary) -> String {
    agent
        .project
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map_or_else(|| agent.name.clone(), ToString::to_string)
        .to_uppercase()
}

/// What an agent's row says after its name while its Claude plan's
/// limit is reached and its calls run on zOS credits: `badge`, with
/// [`ZOS_BADGE`] in the warning color in its free slot, if it has one.
fn with_zos_badge<'b>(
    badge: Option<RowBadge<'b>>,
    on_zos: bool,
    theme: &Theme,
) -> Option<RowBadge<'b>> {
    if !on_zos {
        return badge;
    }
    let zos = (ZOS_BADGE, theme.colors.warning);
    match badge {
        None => Some(RowBadge::new(zos.0, zos.1)),
        Some(badge) if badge.then.is_none() => Some(RowBadge {
            then: Some(zos),
            ..badge
        }),
        full => full,
    }
}

/// The mark of an agent on zOS credits after its plan's limit.
pub(in crate::renderer) const ZOS_BADGE: &str = " zOS";

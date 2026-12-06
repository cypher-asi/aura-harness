---
name: Active agent count and hover card on channel rows
overview: Each CHANNELS row shows how many of its agents are working right now, only when that is above 0. Hovering the count opens a card listing each active agent with its task, repo and branch, folder, and whether it runs Local or Cloud. It works in the terminal and the desktop, and the repo/branch and folder block is a reusable component in the shared UI crates.
created_at: 2026-12-05T01:39:26Z
author: 6eb66c4f0929c65a2e7c9cce865c15e53cbd2f164ca7ce20fe5159a238839cc4
model: claude/claude-opus-5-5
machine: aura-rus431-6eb6
todos:
- id: shared-model
  content: 'aura-ui: workspace module (WorkspaceView/Block/Row, tilde), AgentSummary.workspace, Icon::Branch via Carbon generator'
  status: pending
- id: widget
  content: 'aura-ui-widgets: workspace_block_lines component with unit tests'
  status: pending
- id: hub-fill
  content: 'aura-app: channels/workspaces.rs git file readers + fill() in send_channels_with, with tests'
  status: pending
- id: terminal
  content: 'aura-ui-terminal: count on channel rows, HoverTarget::ChannelActive, hover card renderer, renderer tests'
  status: pending
- id: desktop
  content: 'aura-desktop: snapshot tests for count, hover card, hosted glyphs and close'
  status: pending
- id: docs
  content: design-system.md, STYLEGUIDE.md and changelog.d fragment
  status: pending
- id: checks-ship
  content: fmt, clippy -D warnings, file-size and invariants checks, crate tests, then git_ship
  status: pending
---

# Active agent count and hover card on channel rows

Each CHANNELS row shows how many of its agents are working right now, only when that is above 0. Hovering the count opens a card listing each active agent with its task, repo and branch, folder, and whether it runs Local or Cloud. It works in the terminal and the desktop, and the repo/branch and folder block is a reusable component in the shared UI crates.

## Todos

- [ ] aura-ui: workspace module (WorkspaceView/Block/Row, tilde), AgentSummary.workspace, Icon::Branch via Carbon generator
- [ ] aura-ui-widgets: workspace_block_lines component with unit tests
- [ ] aura-app: channels/workspaces.rs git file readers + fill() in send_channels_with, with tests
- [ ] aura-ui-terminal: count on channel rows, HoverTarget::ChannelActive, hover card renderer, renderer tests
- [ ] aura-desktop: snapshot tests for count, hover card, hosted glyphs and close
- [ ] design-system.md, STYLEGUIDE.md and changelog.d fragment
- [ ] fmt, clippy -D warnings, file-size and invariants checks, crate tests, then git_ship

<!-- end of generated header: edit below -->

## How it works today

The CHANNELS tab (`crates/ui/aura-ui-terminal/src/renderer/agents/channels.rs`) draws one `ListItem` per channel: its `#` (a spinner while any member works, via `App::agent_thinking`) and its slug. The row has no end yet. `ListItem::end` already supports `RowEnd::Text`, drawn right-aligned with `ROW_INSET`. Hover goes through `HoverTarget::ChannelRow(index)`, which `hovered_agents_row` in `app/apps/mod.rs` finds with `channel_row_at`. The context card (`renderer/context_popup.rs`, drawn in `render_popups`) is the existing pattern for a card that opens on hover and closes when the hover ends.

The desktop (`crates/surface/aura-desktop`) draws the terminal `App` itself. Lists paint from their `ListView`. Anything drawn over a list band or the native chat afterwards is found by `cover_list_bands` and `take_chat_marks`, and the window paints those cells from the grid. So a card the terminal draws in `render_popups` shows on the desktop too. With `host_icons` on, icons are written as private-use codepoints and drawn as Carbon outlines. The desktop needs no new paint code, only tests that prove this.

`AgentSummary` (`crates/ui/aura-ui/src/events/views/agents.rs`) has `running`, `code`, `title`, `subtitle` and `name`, but no repo, branch or folder. The UI already knows where an agent runs through `App::placement_of`. Every channel member except the coordinator has its own folder in the registry: a member worktree on its own branch when it runs here. A cloud agent's branch and GitHub repo are in `PlacedAgent` (`aura-engine-cloud`).

## Decisions

These follow the coordinator's instructions and are recorded in `docs/design-system.md` and the changelog.

- **Reusable component.** The repo/branch and folder block is a reusable component, in two parts. The renderer-agnostic model is `aura_ui::workspace` (`WorkspaceView`, `WorkspaceBlock`, `WorkspaceRow`, `tilde`). The terminal drawing is `aura_ui_widgets::components::workspace_block_lines`. The desktop shows it through the terminal grid, drawing the glyphs as Carbon icons.
- **Who counts.** The count covers members with `App::agent_thinking(member)` (the same rule as the channel's spinner), excluding programmed rows (`system` is set). Subagents count. Archived members are not in `members`, so they never count.
- **Layout of the block.** The first row is a branch glyph and the repo (`cypher-asi/aura-harness`), with the branch muted on the row under it. The second row is a folder glyph and the folder, with home shortened to `~`, and `Local` or `Cloud` muted under it. With no repo, the branch takes the repo row's place. With no folder, the row reads a muted `No folder`.
- **New icon.** Add a new `Icon::Branch` (Carbon `branch`, fallback `⎇`, hosted `U+10F026`), appended to `Icon::ALL` so no codepoint moves. The folder uses the existing `Icon::Folder`.
- **Card heading.** Each entry is headed by the agent's code (or its name when it has none) in `muted`, then its task title in `text`. The title is `title`, else `subtitle`. With neither, only the code or name shows, in `text`.
- **Card position and style.** The card has a rounded border in `card_border` over `card_fill`. It opens to the right of the count, its top on the hovered row, and is shifted left or up to stay on screen. It is drawn in `render_popups` before the menus and modals, which cover it.
- **When the card shows.** It is open only while the pointer is on the count (`HoverTarget::ChannelActive(row)`). It closes when the pointer leaves the count or the window, the count drops to 0, or a modal opens. Hovering the count still lights the row, and a click still opens the channel.
- **Folder and branch source.** For a local agent, the hub reads the agent's registry folder (`AgentRegistry::project_folder`) and the branch from the `HEAD` of that folder's git dir. For a cloud agent it uses `PlacedAgent.branch` and `PlacedAgent.repo`, and shows the project folder here. The repo label is the `origin` GitHub slug (`RepoSlug::from_remote_url`), else the repo's top folder name. Git's files are read directly, as `aura-store-shadow`'s `repos.rs` does, so no git process runs and invariant §1 is not touched.
- **Branch.** Work stays on the current branch `aura/active-agent-count-hover-card-on-channel-rus431`, which is already fresh off main. No other task's branch is reused.

## Phase 1: Shared model in aura-ui

These changes set the shared types, so they are done first.

- Add `src/workspace.rs` and `pub mod workspace;` in `lib.rs`. It holds:
  - `WorkspaceView { repo, branch, folder }`, all `Option<String>` and serde-defaulted.
  - `WorkspaceRow { icon: Icon, text: String, note: Option<String> }`.
  - `WorkspaceBlock { rows }`, built by `WorkspaceBlock::new(&WorkspaceView, PlacementView, home: Option<&Path>)`.
  - `pub fn tilde(folder: &str, home: Option<&Path>) -> String`.
  - A `placement_title(PlacementView)` that gives `Local` or `Cloud`.
  - Unit tests in `workspace/tests.rs`, or inline if the file stays small.
- Add `pub workspace: Option<WorkspaceView>` to `AgentSummary`, with `#[serde(default, skip_serializing_if = "Option::is_none")]`. Fix any exhaustive `AgentSummary { .. }` literal the compiler flags.
- Add `Icon::Branch`:
  - Add `["BRANCH", "branch"]` to `ICONS` in `scripts/gen_carbon_icons.mjs`. Regenerate `src/icon/carbon.rs` with `node scripts/gen_carbon_icons.mjs` (jsDelivr is reachable). If the generator rejects the SVG's `stroke-width="0"` attribute, make it ignore that attribute.
  - Extend `fallback`, `hosted`, `carbon_name`, `data` and `ALL` (to 39) in `src/icon/mod.rs`, and the icon tests.

## Phase 2: The block's drawing in aura-ui-widgets

Add `src/components/workspace_block.rs`, exported from `components/mod.rs`:

```rust
pub fn workspace_block_lines(block: &WorkspaceBlock, width: usize, hosted: bool, theme: &Theme) -> Vec<Line<'static>>
```

- Each row has the icon's `glyph(hosted)` padded to `ICON_COLUMNS` in `icon_color`, then `ICON_GAP`, then the text in `item_text`. The note goes on the next line, indented to the text's column, in `muted`.
- Anything too wide for `width` is cut with `…`.
- Unit tests cover the texts, columns, colours, truncation, and that hosted output uses the codepoints.

## Phase 3: The hub fills `workspace`

Add `crates/surface/aura-app/src/event_loop/channels/workspaces.rs`, with a `workspaces/git_files.rs` holding the pure file readers and their tempfile tests:

- `git_dir_of(folder)`: walk up to `.git`, then follow `gitdir:`.
- `head_branch(git_dir)`.
- `common_dir(git_dir)`, which follows `commondir`.
- `origin_url(common_dir)`, which reads the `[remote "origin"]` `url` line of the config.

`pub(super) async fn fill(hub: &AgentHub, summaries: &mut [ChannelSummary])` works in three steps:

- Under the registry lock, it collects each listed non-system member's id and folder.
- It takes cloud facts from the cloud hub. Make `factory::runner::cloud()` reachable as `pub(in crate::event_loop)`.
- It does all the local file reads in one `tokio::task::spawn_blocking`, so the async loop never blocks, then writes `member.workspace`.

Call it in `send_channels_with` (`channels/list.rs`) before `SetChannels` is sent. Do not call it in `channel_summaries`, which the merge queue's folder scan uses. Tests cover the file readers: a main checkout, a linked worktree with a relative `gitdir` and `commondir`, a detached `HEAD`, a non-GitHub origin and no repo.

## Phase 4: Terminal count, hover and card

- In `app/hit_targets.rs`, add `HoverTarget::ChannelActive(usize)`, carrying the row index. Map it to `Pane::Agents` and to the row kind in `hover_pane` and `kind_of` (`app/panel_input.rs`).
- Add `app/apps/channels/active.rs` with:
  - `App::channel_active_members(&ChannelSummary) -> Vec<&AgentSummary>`.
  - `App::channel_active_at(column, row) -> Option<usize>`: true when the cell is on a channel row whose count is above 0 and within the row end's cells (` N ` before the right inset of `rows_area`).
  - `App::hovered_channel_active() -> Option<&ChannelSummary>`.
- In `hovered_agents_row` (`app/apps/mod.rs`), the Channels arm tries `channel_active_at` first and falls back to `channel_row_at`.
- In `renderer/agents/channels.rs`:
  - `channel_item` sets `end = RowEnd::Text(count)` when the count is above 0.
  - `row_state` lights the row for `ChannelActive(index)` too.
  - Update the module doc, which now says the row is the slug "and nothing else".
- Add `renderer/channel_active_card.rs`, drawn from `render_popups` before `context_menu`:
  - Entries come from `channel_active_members`.
  - Each entry is its heading line, then `workspace_block_lines` with `app.placement_of(id)`, `dirs::home_dir()` and `app.host_icons()`, with a blank line between entries.
  - The card is 28 to 48 columns wide and uses a rounded `Block`.
  - Entries that do not fit the height give way to a muted `+N more` line.
- Add `renderer/tests/channel_active.rs`. It covers:
  - The count shows at 2 and is hidden at 0.
  - The count updates when `SetChannels` flips `running` and when an agent becomes the processing active agent.
  - Hovering the count's drawn cells opens the card with the title, code, repo, branch, `~/…` folder, and `Local` or `Cloud` (via `SetPlacement`).
  - The card closes when the pointer moves to the slug or `clear_hover` runs.
  - Hovering the count still lights the row.
  - The card closes when the count drops to 0.
- Keep every file under 500 lines and every function under 50.

## Phase 5: Desktop tests

Add `crates/surface/aura-desktop/src/shell/snapshot/channel_active.rs`, registered in `snapshot/mod.rs`. It drives `SetChannels` with active members that carry `workspace`, opens CHANNELS and checks:

- The list item's `end` is `RowEnd::Text("2")`, and `same_both_ways` holds.
- `pointer_moved` onto the count's cell opens the card. Compute the x from `view.rows` the same way `on_row` does.
- The grid holds `Icon::Branch.codepoint()` and `Icon::Folder.codepoint()` and the card's texts, and `same_both_ways` holds with the card over the band.
- Moving off the count, or the pointer leaving the window, closes the card.
- A channel whose members stop shows no count.

## Phase 6: Docs and changelog

- `docs/design-system.md`: add the `WorkspaceBlock` component under Components, and the decisions above under Decisions.
- `crates/ui/aura-ui-terminal/STYLEGUIDE.md`: describe the CHANNELS count and the card, with a text sketch.
- Write `repos/aura-harness/changelog.d/active-agent-count-hover-card-on-channel-rus431.md`, a fragment with an Added section that records the reusable-component decision.

## Checks and shipping

All checks run from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop -p aura-app --all-targets -- -D warnings`
- `bash scripts/check_file_size.sh`
- `bash scripts/check_invariants.sh`
- `cargo test -p aura-ui -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop`
- `cargo test -p aura-app channels::`

Then ship with `git_ship`. If the queue reports a conflict, pull main and resolve. Stay out of RUS429's member-name click code and RUS422's HISTORY flash code.

## What could go wrong

- An exhaustive `AgentSummary` literal somewhere in tests or fixtures stops compiling. Add `workspace: None` there.
- The count's hit cells could be off by the scrollbar column. The tests find the count in the drawn buffer rather than assuming its column.
- The generator may need a small tweak for Carbon's `branch` SVG. If it can't be fixed, hand-add the path the CDN serves, which is already fetched and valid.

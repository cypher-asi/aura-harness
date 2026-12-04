---
name: PLAN button and centred agent header
overview: Give the desktop's chat bar a PLAN text button whenever the agent on screen has a plan, drop the channel name from the right end of that bar, and draw a channel member's name centred in the bar on an accent fill with dark text instead of a boxed title before the tabs.
created_at: 2026-12-04T06:37:48Z
author: a4de139dc372d81753f27cf99db349864a5d6b315e5f416318bc1413ca518003
model: claude/claude-opus-5-5
machine: aura-rus332-a4de
todos:
- id: branch
  content: Start the task branch with git_start_task
  status: pending
- id: pane-chrome
  content: Add TitleStyle and plan to PaneChrome, open_pane_plan, header_plan/open_agent_plan, exports
  status: pending
- id: header-show
  content: Add AgentBar and show_agent in renderer/header/mod.rs
  status: pending
- id: chat-bars
  content: Wire plan flag, AgentHeader style and channel-name removal in chat_panel; member_chat_heading
  status: pending
- id: desktop-layout
  content: 'Desktop chrome: Hit::Plan, PLAN box and centred header in layout.rs'
  status: pending
- id: desktop-draw
  content: 'Desktop quads: accent-filled header, PLAN box; press and cursor handling'
  status: pending
- id: tests
  content: Tests in plan_bar, channel_member_chat, chrome/tests/chat_header.rs, pointer chat tests; fix PaneChrome literals
  status: pending
- id: verify
  content: Changelog entry, fmt, clippy, tests, file-size check
  status: pending
- id: ship
  content: Ship with git_ship and report to COO2
  status: pending
---

# PLAN button and centred agent header

Give the desktop's chat bar a PLAN text button whenever the agent on screen has a plan, drop the channel name from the right end of that bar, and draw a channel member's name centred in the bar on an accent fill with dark text instead of a boxed title before the tabs.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Add TitleStyle and plan to PaneChrome, open_pane_plan, header_plan/open_agent_plan, exports
- [ ] Add AgentBar and show_agent in renderer/header/mod.rs
- [ ] Wire plan flag, AgentHeader style and channel-name removal in chat_panel; member_chat_heading
- [ ] Desktop chrome: Hit::Plan, PLAN box and centred header in layout.rs
- [ ] Desktop quads: accent-filled header, PLAN box; press and cursor handling
- [ ] Tests in plan_bar, channel_member_chat, chrome/tests/chat_header.rs, pointer chat tests; fix PaneChrome literals
- [ ] Changelog entry, fmt, clippy, tests, file-size check
- [ ] Ship with git_ship and report to COO2

<!-- end of generated header: edit below -->

## How the bar works today

The desktop does not draw the chat bar from the grid. The terminal UI (`aura-ui-terminal`) builds a `PaneChrome` per panel in `renderer/header/mod.rs` (`PanelHeader::chrome`, pushed by `header::show`). The desktop turns it into boxes in `aura-desktop/src/chrome/layout.rs` (`bar_layout`), draws them in `chrome/quads.rs`, and routes clicks in `shell/pointer/press.rs` (`chrome_press`) and the pointer cursor in `shell/pointer/cursor.rs`.

The chat panel picks one of three bars in `renderer/chat_panel/mod.rs`:

- `render_tab_bar` is for any agent's own chat, opened from projects, roster or a channel's coordinator. In CHANNELS its info is the channel's title (`channel_chat_info`), drawn just left of the expand box. That is the channel name to remove.
- `render_member_bar` is for a channel member's chat. Its title is the member's name, which the desktop boxes at the far left before CHAT and TERMINAL, so the tabs move whenever the name changes. Its info is `WK7 · subagent · #zode`, whose `#zode` is the channel name again.
- `render_detail_bar` is for a record, file or plan shown over the chat.

The app already knows the plan of the agent on screen: `App::active_plan()` (fed by `UiCommand::SetPlan`, which the event loop sends when an agent comes on screen and when its plan is written or its todos change). The plan bar under the chat uses it through `plan_bar_plan()` and opens it with `open_plan_at(path, None)`. The PLAN button reuses this, so it works however the agent was opened and appears as soon as a plan is created.

## Terminal UI side: what the bar hands over

In `app/panes.rs`, `PaneChrome` gets two fields, and a public method for the click:

- `title_style: TitleStyle`. This is a new public enum with `Boxed` (the default, today's look) and `AgentHeader` (centred, accent fill, dark text, no border). Export it from `app/mod.rs` and `lib.rs`.
- `plan: bool` means the bar has a PLAN button.
- `App::open_pane_plan(pane)` opens the agent's plan over the chat when `pane` is `Pane::Chat`, as `expand_pane` and `close_pane_view` do for their boxes.

In `app/plan_bar.rs`, add `header_plan()`, which returns the active plan's path when an agent is on screen and the path is not empty. Unlike the plan bar it does not need a name. Also add `open_agent_plan()`, which clears the selection and calls `open_plan_at`.

In `renderer/header/mod.rs`, add a small `AgentBar { plan, title }` value and `show_agent(...)`. It does what `show` does, then sets the two new fields on the pushed chrome. `show` calls it with the defaults, so the other panels and the many `PanelHeader` literals stay untouched.

In `renderer/chat_panel/mod.rs`:

- `render_tab_bar` passes `plan: app.header_plan().is_some()`. When the front end draws the bar and the channel app is open, it leaves out the channel title info.
- `render_member_bar` passes the plan flag and `TitleStyle::AgentHeader`. Its info drops the `#slug` when hosted. This uses a new `member_chat_heading(with_channel)` in `app/apps/channel_member_chat.rs`; `member_chat_title` becomes `member_chat_heading(true)`, so its tests keep passing.
- `render_detail_bar` gets no PLAN button. That bar is about the document shown, and once the plan is open it is the plan's own bar.

The terminal's own drawing of these bars does not change. It keeps its title box and the channel name, since it has no PLAN button and nothing else names the channel there.

## Desktop side: layout, drawing and clicks

In `chrome/mod.rs`:

- Add `Hit::Plan(Pane)`.
- Add a `plan: Option<Rectangle>` field to `BarLayout`.
- Add a `style: TitleStyle` field to `Boxed`.
- Add a `PLAN` label constant.
- Add a test helper `plan_box(pane)` next to `expand_box`.
- Update the module doc to describe both changes.

In `chrome/layout.rs`:

- `Row::text_box(wanted, text)` places a box as wide as its label at the right end when there is room, like `scope`. `bar_layout` places PLAN after close, expand and scope, so it sits just left of the maximize box at the top right.
- For `AgentHeader`, the tabs are packed from `row.start` with no title before them, so they never move. `header_box` then centres the name on the bar's middle, clamped between the end of the tabs and the boxes at the right end. If there is no room, it is left out, as a too-wide title is today. The info starts after whichever ends later, the tabs or the header.
- `Layout::hit` returns `Hit::Plan` over the PLAN box.

In `chrome/quads.rs`:

- `title_quads` splits out `title_box_quads(out, rect, style, palette, line) -> Color`. `Boxed` keeps the faint outline and content-gray ink. `AgentHeader` fills the rect with `palette.accent`, has no outline, and returns a fixed near-black ink (`#1a1a1a`).
- `plan_quads` draws PLAN with the existing `tab_box` helper: a faint outline, a muted label, and shading under the pointer, like the `*` box. It is a new function plus one line in the loop.
- `close_quads` and `expand_quads` stay untouched, because another member is removing icon-button borders there.

In `shell/pointer/press.rs`, `Hit::Plan(pane)` calls `tui.open_pane_plan(pane)`. In `shell/pointer/cursor.rs`, `Hit::Plan(_)` shows the pointer cursor.

The `PaneChrome` literals in `chrome/tests/mod.rs` and `chrome/tabs/tests.rs` get the two new fields.

## Tests

- `app/plan_bar.rs`: `header_plan` is set only with an agent on screen and a non-empty path, even without a name. `open_pane_plan(Pane::Chat)` opens the plan as `DetailView::Plan`, using a tempfile sandbox like `plans.rs`. It does nothing with no plan or for another pane.
- `renderer/tests/channel_member_chat.rs`: the hosted member bar has `title_style == AgentHeader`, info `WK7 · subagent` with no `#zode`, and `plan` true once a `SetPlan` arrives (false before). The hosted channel chat bar has no channel title info and keeps `Boxed`. The existing non-hosted tests keep `#zode` and `Zode release`.
- A new `chrome/tests/chat_header.rs`, registered in `chrome/tests/mod.rs`, covers four things. The PLAN box sits left of the expand box at the right end and hits `Hit::Plan`. The centred header's middle is on the bar's middle. The tab boxes are identical for a short and a long name. A header that cannot fit is dropped, while the tabs stay. A quads test checks that `AgentHeader` draws one accent fill, no faint outline, and dark ink.
- `shell/pointer/tests/chat.rs`: after seeding, with the sandbox root at `CARGO_MANIFEST_DIR` and `SetPlan` naming `Cargo.toml`, the chat bar has `plan`. A click on the plan box shows the pointer cursor and opens a view over the chat (`detail_view().is_some()`, and the bar becomes closable). Without a plan there is no plan box.

## Decisions

- PLAN appears on the agent's own bars (tab bar and member bar), not on a detail bar.
- PLAN is shown for any plan with a path, named or not. This is broader than the plan bar, which needs a name.
- The channel name is removed only from the desktop-drawn bar. The terminal UI keeps it.
- The member info keeps the code and role and only loses `#slug`.
- A running agent opened mid-turn still gets its plan only when the plan next changes. The event loop sends `SetPlan(None)` for it in `agents/activate.rs`. This is today's behaviour of the plan bar too, it is left alone here, and it will be reported as a follow-up.

## Finishing

Start the branch with `git_start_task`. Add `repos/aura-harness/changelog.d/<branch>.md`. Then run the following from `repos/aura-harness`, and ship with `git_ship`:

- `cargo fmt`
- `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop`
- `bash scripts/check_file_size.sh`

---
name: 'Channel agents card: group by workspace, popup frame'
overview: The card of a channel's agents at work will show each shared repo, folder and placement once, then a member count, then each member with its task and its own branch, with one group per distinct place. It will also move onto a shared popup frame that the desktop draws as a single 3px outer border with no inner line.
created_at: 2026-12-05T04:04:23Z
author: aed873b7ceef9bac946ae05f933b025415198fca8cd58b32c7ba84d9dcc55e1a
model: claude/claude-opus-5-5
machine: aura-rus445-aed8
todos:
- id: notify
  content: Tell RUS444 which files this touches (hover card frame, desktop shapes), not the menu
  status: pending
- id: model
  content: Add aura_ui::workspace_group (WorkspacePlace, group_by_place, branch_of, agents_label) with tests
  status: pending
- id: popup-edge
  content: Add aura_ui::popup (PopupEdge chars, BORDER_WIDTH) with tests
  status: pending
- id: popup-widget
  content: Add components::popup render_popup in aura-ui-widgets with tests
  status: pending
- id: hover-card
  content: Route hover_card::draw through render_popup with the hosted flag; update member_card caller
  status: pending
- id: card-groups
  content: Rewrite channel_active_card into grouped heads + members with new fit and unit tests
  status: pending
- id: renderer-tests
  content: Update renderer/tests/channel_active.rs for one place drawn once and two places
  status: pending
- id: desktop-edges
  content: Draw PopupEdge chars as 3px outer bars in aura-desktop shapes, with shape and snapshot tests
  status: pending
- id: docs
  content: Update doc comments, STYLEGUIDE.md and add changelog fragment
  status: pending
- id: checks-ship
  content: Run fmt, clippy -D warnings, crate tests, file-size check; git_ship
  status: pending
---

# Channel agents card: group by workspace, popup frame

The card of a channel's agents at work will show each shared repo, folder and placement once, then a member count, then each member with its task and its own branch, with one group per distinct place. It will also move onto a shared popup frame that the desktop draws as a single 3px outer border with no inner line.

## Todos

- [ ] Tell RUS444 which files this touches (hover card frame, desktop shapes), not the menu
- [ ] Add aura_ui::workspace_group (WorkspacePlace, group_by_place, branch_of, agents_label) with tests
- [ ] Add aura_ui::popup (PopupEdge chars, BORDER_WIDTH) with tests
- [ ] Add components::popup render_popup in aura-ui-widgets with tests
- [ ] Route hover_card::draw through render_popup with the hosted flag; update member_card caller
- [ ] Rewrite channel_active_card into grouped heads + members with new fit and unit tests
- [ ] Update renderer/tests/channel_active.rs for one place drawn once and two places
- [ ] Draw PopupEdge chars as 3px outer bars in aura-desktop shapes, with shape and snapshot tests
- [ ] Update doc comments, STYLEGUIDE.md and add changelog fragment
- [ ] Run fmt, clippy -D warnings, crate tests, file-size check; git_ship

<!-- end of generated header: edit below -->

## Which overlay this is

The user's screenshot shows the card that opens over the chat, next to COO2's avatar. That is `renderer/channel_active_card.rs` in `aura-ui-terminal`. It is the card for the agents-at-work count at the right end of a CHANNELS row. It is anchored one column right of the CHANNELS list, so it lands over the chat's avatar gutter. No other overlay lists members with repo, branch and folder. `workspace_block_lines` has only this one caller. The desktop has no card of its own: it paints the terminal's grid (`aura-desktop/src/shell/snapshot/channel_active.rs`). So changing the terminal renderer changes both front ends.

Today each entry is the member's heading followed by a full `WorkspaceBlock`, which is the repo with the branch under it, then the folder with Local or Cloud under it. The repo, the folder and Cloud therefore repeat for every member.

## Grouping (decision)

COO2's follow-up replaces the first brief. Members are grouped by **where they work, branch aside**: the repo, the folder and the placement. Each member keeps its own branch. One group is the usual case:

```text
╭──────────────────────────────────────╮
│ ⎇  cypher-asi/aura-harness           │
│ 🗀  ~/code/aura-harness               │
│    Cloud                             │
│ 3 agents                             │
│                                      │
│ RUS441 Channel overlay grouping      │
│ ⎇  aura/channel-overlay-rus441       │
│ RUS442 Fix menu shift                │
│ ⎇  aura/menu-shift-rus442            │
│ RUS443 …                             │
╰──────────────────────────────────────╯
```

- A group's head has the repo row with no branch note, then the folder row with its placement note. This is `WorkspaceBlock::new` with the branch left out. After that comes a muted count, `1 agent` or `N agents`.
- A blank line follows the count. Members are then stacked with no gap between them. Each member is its heading (code in `muted` plus task title, unchanged) and then a branch line: the branch icon in the icon column and the branch in `muted`.
- A member with no branch (detached or unknown) shows its heading alone. A member with no workspace falls into a group whose head shows `No folder` and its placement.
- When repo, folder or placement really differ, there is one group per distinct place. Groups are separated by a blank line and follow the order in which their first member appears in the list. Members keep list order within a group.
- If the screen is too short, whole members give way to a muted `+N more`. A group's head is only drawn when its first member fits under it.

## Shared model in aura-ui

A new module `aura_ui/src/workspace_group.rs` is declared in `lib.rs` next to `workspace`. It holds the pure logic and its unit tests:

- `WorkspacePlace { repo: Option<String>, folder: Option<String>, placement: PlacementView }` with `WorkspacePlace::of(&WorkspaceView, PlacementView)`. It trims values, and blank becomes `None`, so `" "` and a missing repo group together.
- `WorkspacePlace::block(&self, home) -> WorkspaceBlock`: the head rows, built through `WorkspaceBlock::new` with the branch set to `None`.
- `branch_of(&WorkspaceView) -> Option<&str>`: the trimmed, non-empty branch.
- `group_by_place<T>(items: impl IntoIterator<Item = (WorkspacePlace, T)>) -> Vec<(WorkspacePlace, Vec<T>)>`: stable, in first-seen order.
- `agents_label(n) -> String`: `1 agent` or `N agents`.

## Drawing the grouped card

`channel_active_card.rs` will:

- Build `(WorkspacePlace::of(view, app.placement_of(id)), member)` pairs, group them, and turn each group into pieces: a head piece (`workspace_block_lines` of `place.block(..)` plus the count line) and one piece per member (the heading plus an optional branch line).
- Replace `fit` with a version that knows the two kinds of piece: a gap before every head except the first, a gap between a head and its first member, and no gap between members. `+N more` counts the members left out.
- Add unit tests on the card's lines through a small `card_lines(groups, width, hosted, theme)` helper:
  - One place: the repo and folder appear once, then `3 agents`, then every member with its own branch.
  - Two places (one Local, one Cloud, or two folders): two heads, each with its own count and members.
  - A member with no branch: its heading appears with no branch line under it.
  - The existing `+N more` test, adapted.
  - If the file gets close to 500 lines, the tests move to `channel_active_card/tests.rs`.

`renderer/tests/channel_active.rs` keeps its open/close tests. The open-card test gains assertions that the place is drawn once: `cypher-asi/aura-harness` and `~/code/aura-harness` each appear exactly once while a1 and a3 share a placement. A second case sets a3 to Cloud and expects two heads.

## Popup frame component

The user says the frame is "a dark outer frame with a thin inner border". That is how the desktop paints today's frame. `hover_card::draw` writes rounded box-drawing characters (`╭─╮│`), and `aura-desktop/src/shapes/sketch.rs` strokes them one light line through the middle of each border cell. The half-cell of `card_fill` outside that line reads as a dark band. Menus already share `popup_block`, but that is the right-click menu frame, which RUS444 is working on, so this work does not touch it.

The new shared component draws every popup card:

- `aura_ui/src/popup.rs` (in `lib.rs`) defines `PopupEdge`: TopLeft, Top, TopRight, Right, BottomRight, Bottom, BottomLeft and Left.
  - `fallback()` gives the terminal glyph: `╭ ─ ╮ │ ╯ ─ ╰ │`.
  - `hosted()` gives a private-use character from `U+10FC00`, clear of the icons (from `U+10F000`) and the chevrons and ring (`U+10FD00` and up).
  - The enum also has `glyph(hosted)`, `from_char` and `sides()`, which says which outer sides of its cell the border runs along.
  - `BORDER_WIDTH: f32 = 3.0` is the border width in pixels on a plain display at the default size.
- `aura-ui-widgets/src/components/popup.rs`, exported from `components/mod.rs`, provides `render_popup(frame, area, lines, hosted, theme)`. It clears the area, fills it with `card_fill`, draws a `Block` whose `border_set` is the `PopupEdge` glyphs in `card_border`, and adds one column of padding on each side. `POPUP_FRAME_COLUMNS` and `POPUP_FRAME_ROWS` move here.
- `renderer/hover_card.rs` keeps the placement and size helpers. Its `draw` takes a `hosted` flag and calls `render_popup`. Both `channel_active_card` and `member_card` pass `app.front_end_draws_icons()`. That flag is only true when the desktop draws, not for a terminal with the icon font, which has no glyphs for these characters.
- On the desktop, `shapes::draw` checks `PopupEdge::from_char` before the box-drawing case. A new `popup_edge` in `shapes/cells.rs` draws solid quads `BORDER_WIDTH × light_stroke(cell.width)` thick (3px at the default size, scaled like the panel lines) flush against the cell's outer sides. Corners are square, the same as the desktop's context card. The fill runs right to the edge, so the result is a single 3px border on the outside with no inner line.

Tests:
- In `popup.rs` (widgets): the terminal frame is the rounded border with the lines inside, the hosted frame has the private-use characters in the same cells, and the fill is `card_fill`.
- In `aura_ui/src/popup.rs`: the codepoints round-trip through `from_char`, stay clear of the icon range, and fallbacks are one column wide like the hosted characters.
- In `aura-desktop/src/shapes/tests.rs`: a top edge cell is a bar exactly `3 × light` tall at the cell's top, a left edge is a bar at its left, and a corner is both.
- The desktop snapshot tests (`shell/snapshot/channel_active.rs`, `member_card.rs`) gain a check that the grid holds the hosted top-left edge character and no `╭`.

## Docs and changelog

- Update the doc comments and ASCII diagrams in `channel_active_card.rs`, `hover_card.rs` and `aura_ui::workspace`.
- Update `STYLEGUIDE.md` in `aura-ui-terminal`: the CHANNELS card paragraph (around line 706) and a sentence on the popup frame.
- Add `repos/aura-harness/changelog.d/channel-overlay-group-agents-by-branch-rus445.md`, a `### ...` heading with `##### Changed`.

## Coordination and checks

Before touching code, send RUS444 a one-line note. This work changes the hover card frame (`hover_card.rs`, a new `components/popup.rs`) and the desktop's `shapes/mod.rs` and `shapes/cells.rs`, but not `components/menu` or `popup_block`.

Run from `repos/aura-harness`:
- `cargo fmt --all`
- `cargo clippy -p aura-ui -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop`
- `bash scripts/check_file_size.sh`

No dependencies are added, so `cargo hakari` is not needed. Ship with `git_ship`.

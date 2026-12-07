---
name: Header right-side counts in secondary terminal text
overview: Give every header's far-right count or fact one design role, secondary terminal text (`design::terminal_text`), applied in the shared `ListHeading`, in the panel header bars' info cell (terminal and desktop), and in zui-kit's list heading, with tests, docs and changelog entries.
created_at: 2026-12-06T03:58:28Z
author: d425761f960cd0c6bd00f6fe094a4cdec2bf04764425b9229e66485ce99f7df6
model: claude/claude-opus-5-5
machine: aura-rus573-d425
todos:
- id: start
  content: Start the task branch with git_start_task
  status: pending
- id: design-role
  content: Add design::header_fact and header_fact_color with a unit test
  status: pending
- id: list-heading
  content: Style ListHeading's count with header_fact; update its doc and tests
  status: pending
- id: header-info
  content: Add HeaderInfo::count/fact on theme and move the muted bar-info callers onto them; update header tests
  status: pending
- id: desktop
  content: Desktop panel-info rule to TYPE_CODE, TYPE_CODE explicitly Mono
  status: pending
- id: zui-kit
  content: zui-kit list-heading-count to TYPE_CODE in muted
  status: pending
- id: docs
  content: Update design-system.md, STYLEGUIDE.md and add changelog.d entries in aura-harness and zui
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, file-size check and the affected crates' tests
  status: pending
- id: ship
  content: Ship through the merge queue with git_ship
  status: pending
---

# Header right-side counts in secondary terminal text

Give every header's far-right count or fact one design role, secondary terminal text (`design::terminal_text`), applied in the shared `ListHeading`, in the panel header bars' info cell (terminal and desktop), and in zui-kit's list heading, with tests, docs and changelog entries.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Add design::header_fact and header_fact_color with a unit test
- [ ] Style ListHeading's count with header_fact; update its doc and tests
- [ ] Add HeaderInfo::count/fact on theme and move the muted bar-info callers onto them; update header tests
- [ ] Desktop panel-info rule to TYPE_CODE, TYPE_CODE explicitly Mono
- [ ] zui-kit list-heading-count to TYPE_CODE in muted
- [ ] Update design-system.md, STYLEGUIDE.md and add changelog.d entries in aura-harness and zui
- [ ] Run fmt, clippy -D warnings, file-size check and the affected crates' tests
- [ ] Ship through the merge queue with git_ship

<!-- end of generated header: edit below -->

## How headers draw their right side today

The desktop paints the terminal UI's cells, so the headers are the same components in both front ends. Two places draw a count or fact at a header's far right:

- The shared list heading, `ListHeading` in `crates/ui/aura-ui-widgets/src/components/list_heading.rs`, draws its count as `fill.fg(cell.time)`, which is plain `muted`. It is used by CHANNELS' groups (`renderer/agents/channels.rs`), MEMBERS' ACTIVE and ARCHIVED (`renderer/channel_archive.rs`), SWARM's ARCHIVED (`renderer/swarm/mod.rs`) and every list drawer, day heading, INFO section and vault section.
- The panel header bars' info cell, `HeaderInfo` in `crates/ui/aura-ui-terminal/src/renderer/header/mod.rs`. Each caller builds it with its own color, mostly `theme.colors.muted`: file `128 LINES`, thread `N MESSAGES`, plan `3/5 TODOS` (`renderer/detail/mod.rs`), a member chat's `RE36 · agent · #zode` and the app chat's about text (`renderer/chat_panel/mod.rs`), POLICIES' `AGENT/ASK` (`renderer/policies.rs`), a programmed instance (`renderer/programmed.rs`) and the merge runner (`renderer/merge_runner/mod.rs`). The terminal draws it in `header/view.rs`; the desktop draws the hosted bar's info itself (`aura-desktop/src/chrome/view.rs`, class `panel-info`, `TYPE_LABEL`), tinted with the `info_color` the terminal hands over.

The secondary terminal style already exists: `design::terminal_text(theme, rest)` in `crates/ui/aura-ui-widgets/src/design.rs` (the `secondary` gray plus `TERMINAL_MARK`, which marks the terminal face). That is the token the member card's facts use, so it is reused rather than inventing a new one. `PaneView::draw` and the app both clear `TERMINAL_MARK` before a frame is shown, so a terminal is unchanged and the desktop keeps the cells monospace.

Other headers checked and left alone, since their extra words sit after the title on the left rather than at the far right: list drawers' `3 active · 2 done` (`with_detail`), INFO and `Info::section` notes, the CONTEXT popup's meta, the chat message header's time. The plan bar's `3/5` is a list row's time slot, not a header. Header infos that are a status (record, process, merge entry, `ISSUES ONLY`) keep their status color, since the color is the meaning; they are already in the terminal face. The agent header bar's info stays in the `on_accent` ink, since gray would not read on the accent fill.

## The change

- Add a named role in `design.rs`: `header_fact(theme, rest) -> Style`, documented as a header's far-right count or fact, returning `terminal_text(theme, rest)`, and `header_fact_color(theme) -> Color` returning `theme.colors.secondary` for places that take only a color. A unit test holds `header_fact` to `is_terminal_text` and the `secondary` gray with the rest's background kept.
- In `ListHeading::title`, style the count with `design::header_fact(theme, fill)`, so the hover fill stays under it. Update the module doc (the count is secondary terminal text, not `muted`). Actions and the copy button are buttons and keep the button look.
- Give `HeaderInfo` theme-based constructors: `count(count, unit, theme)` and a new `fact(text, short, theme)`, both colored with `design::header_fact_color`. Move the muted callers listed above onto them. Status infos keep building the struct with their status color. Update the five `HeaderInfo::count(.., Color::Gray)` calls in `renderer/header/tests/mod.rs` to pass `&Theme::cyber()`, and add an assertion that an info count is drawn in `secondary`.
- On the desktop, set the `panel-info` rule in `aura-desktop/src/chrome/style.rs` to `TYPE_CODE`, and make `TYPE_CODE` in `zui_paint/mod.rs` the label style with `family: Family::Mono` stated explicitly, so the bar's info is set in the terminal face by role rather than by default. The `header` variant keeps `COLOR_ON_ACCENT`.
- In zui-kit (`repos/zui/crates/zui-kit/src/components/list_heading/style.rs`), make `list-heading-count` `TYPE_CODE` in `COLOR_TEXT_MUTED` (zui's secondary gray) instead of `TYPE_LABEL` in faint, so a heading built on zui gets the same look.

## Tests

The required test is in `list_heading/tests.rs`: `a_heading_with_a_count_ends_in_it_one_column_in_from_the_border` now asserts the count span is `is_terminal_text` in `theme.colors.secondary`, and the hovered-count test asserts the count keeps the hover background and the terminal mark. Any other test that asserts the count's `muted` color or compares a whole heading line is updated to the new style.

## Docs and changelog

- `docs/design-system.md`: the `terminal_text` token row also names a header's far-right count or fact, and "A heading's count stays `muted`" becomes secondary terminal text.
- `crates/ui/aura-ui-terminal/STYLEGUIDE.md`: the List headings paragraph and the panel bar's Info cell line say the count or fact is secondary terminal text (`design::header_fact`).
- A new entry in `repos/aura-harness/changelog.d/<branch>.md` and one in `repos/zui/changelog.d/<branch>.md`, named after the branch `git_start_task` makes.

## Checks

From `repos/aura-harness`: `cargo fmt --all -- --check`, `cargo clippy -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui-widgets`, `cargo test -p aura-ui-terminal`, `cargo test -p aura-desktop`, and `bash scripts/check_file_size.sh`. From `repos/zui`: fmt, clippy and `cargo test -p zui-kit`. Desktop goldens should not move: in the themes they use `muted` and `secondary` are the same gray, and the bar info was already monospace. If a golden does move, re-record it and say so. Then ship through the merge queue with `git_ship`.

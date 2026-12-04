---
name: 'DS rollout: chat column and chrome'
overview: Move the chat column and the header/chrome of the terminal UI and the desktop native chat onto RUS277's shared tokens and components (IconView, Button, CopyButton, ListHeading), following the "Chat column" and "Header and chrome" sections of docs/design-system.md.
created_at: 2026-12-03T08:07:08Z
author: 78af4fd7ffc4b05de86c1f12167dfc38a03d0b30b43415b91440f2afc5af9224
model: claude/claude-opus-5-5
machine: aura-rus288-78af
todos:
- id: shared
  content: 'Additive component changes: IconView::chevron, ListHeading detail/actions/action_columns, with tests'
  status: pending
- id: copy
  content: Code-block and boot-log copy buttons on CopyButton with hover/copied state via the copy registry; desktop native code copy check
  status: pending
- id: chevrons
  content: 'Chat column chevrons and capital headers: activity, chat_lines/group, boot, run_log rows, flow, flow_timeline, graph, detail, plan_doc, live_tail'
  status: pending
- id: drawers
  content: 'Drawers: queue_panel, todo_drawer, list_drawer headers on ListHeading, buttons on Button; bench_panel toggle; plan_bar check'
  status: pending
- id: chrome
  content: 'Header and chrome: header/, app_header, chrome, widgets header.rs, todo maximize, chat_panel expand, input attach/stop buttons'
  status: pending
- id: docs
  content: design-system.md decisions + changelog entry
  status: pending
- id: verify
  content: fmt, clippy -D warnings, file-size check, crate tests; merge main; git_ship
  status: pending
---

# DS rollout: chat column and chrome

Move the chat column and the header/chrome of the terminal UI and the desktop native chat onto RUS277's shared tokens and components (IconView, Button, CopyButton, ListHeading), following the "Chat column" and "Header and chrome" sections of docs/design-system.md.

## Todos

- [ ] Additive component changes: IconView::chevron, ListHeading detail/actions/action_columns, with tests
- [ ] Code-block and boot-log copy buttons on CopyButton with hover/copied state via the copy registry; desktop native code copy check
- [ ] Chat column chevrons and capital headers: activity, chat_lines/group, boot, run_log rows, flow, flow_timeline, graph, detail, plan_doc, live_tail
- [ ] Drawers: queue_panel, todo_drawer, list_drawer headers on ListHeading, buttons on Button; bench_panel toggle; plan_bar check
- [ ] Header and chrome: header/, app_header, chrome, widgets header.rs, todo maximize, chat_panel expand, input attach/stop buttons
- [ ] design-system.md decisions + changelog entry
- [ ] fmt, clippy -D warnings, file-size check, crate tests; merge main; git_ship

<!-- end of generated header: edit below -->

## Starting point

RUS277's `aura/consistent-ui-components-rus277` has not landed yet. This branch starts from main with that branch merged in (it fast-forwards), and main gets merged in again before shipping. The dock (`renderer/shell/dock.rs`) is RUS287's and stays out of this work. Grid-chat-only code that RUS283 is removing gets no effort.

## Shared components: additions only

- `IconView::chevron(open, color)`: the fold chevron (`Icon::FoldOpen` or `FoldClosed`) at `IconSize::Small`. Every hand-drawn `▾ ` and `▸ ` in the chat column goes through it, so the desktop draws Carbon's chevron in the same two columns.
- `ListHeading` gets `detail` (spans after the label, such as a drawer's counts, cut before the label is) and `actions` (`Button`s at the right end after the count), plus `action_columns(width)` so the drawers can place their clicks. Existing headings draw exactly as before.

## Chat column

- Code-block and boot-log copy buttons become `CopyButton` Labeled Small. The cached chat lines draw the button at rest. At draw time the chat paints hover (`button_hover`) and the copied state (`✓ Copied` in `button_done` for `COPIED_FLASH`) over those cells, keyed in the copy-button registry (`CopyKey::ChatCode(line)`). `drop_covered_code_copies` compares against the state it painted.
- The desktop native chat's code copy button turns into a check for `COPIED_FLASH` on a click (`CopyKey::NativeCode(block, element)`).
- Step groups (`activity/`, `chat_lines/group.rs`), boot consoles, `run_log/rows.rs`, `flow/`, `flow_timeline.rs`, `graph.rs`: their chevrons become `IconView::chevron`, hosted where the front end draws icons.
- `detail/` and `plan_doc/`: headers drawn with `to_uppercase` take `design::heading_text`.
- The step-group summary and live-tail lines keep sentence case. They are items, not headings, so they are recorded as a decision rather than set in capitals.
- Drawers (`queue_panel`, `todo_drawer`, `list_drawer`) draw their header as a foldable `ListHeading`: the chevron in the icon column, the drawer's name in capitals at `NAME_COLUMN` (TO-DO, QUEUE), its counts as `detail`, and `+N more`, maximize and the fold toggle as `Button` Small actions. The queue rows' edit and close become `Button` Small.
- `plan_bar` is already an item row with no header, so it gets checked but not changed. `bench_panel` keeps its tab strip, which belongs to the tabs component. Its fold toggle becomes a `Button`.
- `input/draw.rs`: the attach `+` and the Stop button become `Button`, with the same hit areas.

## Header and chrome

- `renderer/header/` (expand, restore, close and scope), `app_header.rs` (the side toggle), `chrome.rs` and aura-ui-widgets' `header.rs`: icon buttons become `Button` with `ButtonContent::Icon`, their glyphs from `IconView`. `todo_drawer`'s `maximize_button` and `chat_panel`'s `expand_button` go through the same code.
- Where a bar's fixed cell geometry can't take a Large button's columns without moving the tabs, the button stays Small and the exception goes in `docs/design-system.md`.

## Tests, docs, ship

- Tests cover heading alignment (labels at `NAME_COLUMN`, chevrons in the icon column), button and icon widths in both sizes, hosted and drawn, and copy behaviour (the click shows the check at once, the label reverts after `COPIED_FLASH`, a covered button doesn't copy).
- `docs/design-system.md` marks both sections done and records every choice that differs from the inventory. The changelog entry goes in `repos/aura-harness/changelog.d/`.
- Run fmt, clippy with `-D warnings`, `scripts/check_file_size.sh`, and the tests of aura-ui, aura-ui-widgets, aura-ui-terminal and aura-desktop. Then merge main and run `git_ship`.

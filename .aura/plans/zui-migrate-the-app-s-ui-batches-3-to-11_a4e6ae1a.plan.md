---
name: 'zui: migrate the app''s UI, batches 3 to 11'
overview: Move the desktop and terminal UI onto zui one area at a time, in the design doc's order, each batch landing through the merge queue before the next starts. A guard test, added in the first batch with a full allowlist that shrinks every batch and is empty at the end, proves that nothing in the UI draws outside zui.
created_at: 2026-12-05T21:34:53Z
author: 4ba26ef31d58de58a255c1f1c747b14a29467cc9bddb49ef6501be61828f2508
model: claude/claude-opus-5-5
machine: aura-rus484-4ba2
todos:
- id: bridge-landed
  content: Confirm the zui-bridge batch landed; if the queue failed it, fix it and ship again
  status: pending
- id: b3-window
  content: 'Batch 3: title bar, lightbox and overview as zui components, plus the zui-only guard test with its allowlist; ship'
  status: pending
- id: b4-chrome
  content: 'Batch 4: panel bars, tab strip swipe, icon boxes and dividers on Panel/Tabs/IconButton/Divider; ship'
  status: pending
- id: b5-primitives
  content: 'Batch 5: aura-ui-widgets primitives on zui, button cell marks removed; ship'
  status: pending
- id: b6-side-views
  content: 'Batch 6: canvas, graph, workflow editor and side panel renderers on zui; ship'
  status: pending
- id: b7-lists
  content: 'Batch 7: headings, rows, list drawer, bands, scrollbar, todo drawer and queue panel on zui; ship'
  status: pending
- id: b8-menus
  content: 'Batch 8: menus, dropdown, context menu, modals and pickers on zui; ship'
  status: pending
- id: b9-popups
  content: 'Batch 9: rebase, then popups, cards, tooltips, channel info, swarm view and gallery on zui; ship'
  status: pending
- id: b10-chat
  content: 'Batch 10: rebase, then chat pieces, folds, selection, input, IME and slides on zui; ship'
  status: pending
- id: b11-closeout
  content: 'Batch 11: delete superseded code, rewrite design-system.md, empty the guard allowlist; ship'
  status: pending
- id: report-final
  content: Post a channel note per landed batch and report to COO2 when batch 11 is in
  status: pending
---

# zui: migrate the app's UI, batches 3 to 11

Move the desktop and terminal UI onto zui one area at a time, in the design doc's order, each batch landing through the merge queue before the next starts. A guard test, added in the first batch with a full allowlist that shrinks every batch and is empty at the end, proves that nothing in the UI draws outside zui.

## Todos

- [ ] Confirm the zui-bridge batch landed; if the queue failed it, fix it and ship again
- [ ] Batch 3: title bar, lightbox and overview as zui components, plus the zui-only guard test with its allowlist; ship
- [ ] Batch 4: panel bars, tab strip swipe, icon boxes and dividers on Panel/Tabs/IconButton/Divider; ship
- [ ] Batch 5: aura-ui-widgets primitives on zui, button cell marks removed; ship
- [ ] Batch 6: canvas, graph, workflow editor and side panel renderers on zui; ship
- [ ] Batch 7: headings, rows, list drawer, bands, scrollbar, todo drawer and queue panel on zui; ship
- [ ] Batch 8: menus, dropdown, context menu, modals and pickers on zui; ship
- [ ] Batch 9: rebase, then popups, cards, tooltips, channel info, swarm view and gallery on zui; ship
- [ ] Batch 10: rebase, then chat pieces, folds, selection, input, IME and slides on zui; ship
- [ ] Batch 11: delete superseded code, rewrite design-system.md, empty the guard allowlist; ship
- [ ] Post a channel note per landed batch and report to COO2 when batch 11 is in

<!-- end of generated header: edit below -->

## Where things stand

zui is on main: the design doc (q1166), and the core and kit (q1177). The bridge batch (`aura/zui-bridge-rus484`) is shipped but not on main yet. It lets the app draw zui components: `aura_ui::zui_look` holds the tokens and icon names, `aura_ui_widgets::zui_look` the theme and the cell painter, and `aura_desktop::zui_paint` the pixel theme, text measurement and the quad painter. Nothing in the app is drawn through zui yet.

Today about 31 desktop files paint quads directly with `Quad::solid`, `fill_round`, `text.write`, `shapes::draw` and `icon_in`. About 70 widget and terminal renderer files write ratatui buffers directly. Those are what the migration replaces.

The first step is to confirm the bridge landed. If the queue failed it, I fix it on the same branch and ship it again before anything else.

## How every batch is done

Each batch has the same shape, and each one is its own branch from the latest main (`git_start_task`), shipped with `git_ship`.

- **Lock the look first.** Before changing an area, I add a parity test that records what the old code paints: the desktop's quads, or the terminal's buffer cells, for fixed inputs and a fixed clock. The replacement must reproduce it exactly. The existing snapshot, fold, slide and zoom tests must also pass unchanged.
- **Logic and view become a component.** Each area becomes a zui component: a kit one when it is generic, or an app one in its own `components/<name>/` folder with `mod.rs`, `view.rs`, `style.rs` and `tests.rs`. Desktop pieces go under `aura-desktop/src/components/`, terminal and shared widgets under `aura-ui-widgets/src/components/zui/`.
- **Look and motion move to zui.** The area's look becomes rules in the aura theme sheet. Its motion moves onto zui's `Transition`, `Presence` and `Expand`.
- **Painting goes through the bridge.** Only `zui_paint` and `cells::paint` draw.
- **The old drawing code is deleted in the same batch.**
- **The guard's allowlist shrinks.**

When an area needs something zui cannot express yet, I add it to the zui core in the same batch, with its own tests and a zui changelog fragment. These are the additions I expect:
- a per-side border (the tab bar's accent underline);
- stroked paths (canvas wires, chevrons drawn as shapes);
- a rounded card edge (the popup's corners, stamped from the atlas by the desktop painter);
- an animated glyph content (spinners and the aura ring, so the existing `Motion::Glyph` quad rewriting stays);
- scale layers that map to the scene's `Zoom` (the overview).

Where a batch has independent areas, I first set the shared core and painter changes myself. Then I hand each area to a subagent (`task`) with its own `paths` and a narrow check, such as `cargo test -p aura-desktop --lib tab_bar`, so they run side by side. The full gates and shipping stay mine.

The gates for every batch, in each project touched:
- `cargo fmt --all -- --check`;
- `cargo clippy` with `-D warnings` on the crates touched;
- `cargo test` for those crates, and `cargo test --workspace` in `repos/zui` when zui changes;
- `bash repos/aura-harness/scripts/check_file_size.sh`;
- `cargo hakari generate --diff` when dependencies change.

Each batch adds changelog fragments in `repos/aura-harness/changelog.d/` and, when zui changes, in `repos/zui/changelog.d/`. Each one also updates the Status section of `repos/zui/docs/design.md`.

## The guard test

The guard lands in batch 3 as `tests/it/zui_only.rs` in aura-desktop, plus a unit test in aura-ui-widgets. It scans the UI crates' sources for the drawing primitives:
- desktop: `Quad::solid`, `fill`, `fill_round`, `TextSystem::write`/`write_each`, `shapes::draw`, `icon_in`;
- terminal: `Buffer::set_*`, `Widget::render`, `Frame::render_widget`.

It fails on any file that uses one and is neither a backend nor on an allowlist. The backends are `zui_paint`, `zui_look::cells`, `scene`, `raster`, `gpu`, `text` and `shapes`. The allowlist starts with today's files. Each batch removes the files it migrates, and removing a file is required, not optional: the test also fails when an allowlisted file no longer draws. Batch 11 empties the allowlist.

## The batches, in order

- **Batch 3, window chrome.**
  - The title bar (`tab_bar.rs`, `tab_bar/quads.rs`) becomes a `TitleBar` component: numbered `Tabs`, `IconButton` boxes, the overview box, `+` and the power box. Its hits come from the frame's hit regions instead of its own `Layout`.
  - The lightbox (`viewer/lightbox.rs`) becomes a `Presence`-driven overlay.
  - The overview's row, outlines and labels (`shell/overview/compose.rs`, `layout.rs`, `input.rs`) become an `Overview` component, with zoom layers for the GPU zoom and `Drag` and `Scroll` for the row.
  - The guard test lands here.
- **Batch 4, panel bars and tabs.** `chrome/` (title box, info, PLAN, icon boxes, dividers) moves onto `Panel`, `IconButton`, `Divider` and `Tabs`. The tab strip's stroke swipe (`chrome/tabs`) becomes the indicator `Transition<Rect>`, and `shell/strip_slide.rs` runs on it.
- **Batch 5, small widgets.** In `aura-ui-widgets/src/components`: Button, IconView, CopyButton, StatusDot, RowBadge, Progress, RelativeTime, DropMark, SearchField and Status. They draw through `cells::paint` in the terminal and `zui_paint` on the desktop. The button cell marks (`Button::mark`, `text_button_mark`) and the desktop's `paint/brush/buttons.rs` that read them are removed.
- **Batch 6, side views.**
  - Canvas and graph, the flow minimap and the workflow editor.
  - The BENCH, HOST, PROCESSES, settings, account, profile, FILES, REPO and TRACE renderers in `aura-ui-terminal/src/renderer`.
- **Batch 7, lists.** ListHeading, list_row, agent_row, detail_row, the list drawer, list bands, the scrollbar, the todo drawer and the queue panel, onto `List`, `ListRow`, `ListHeading`, `Collapsible` and `Scroll`. `shell/pointer/turn.rs` and `paint/fold` run on `Expand`. RUS475 and RUS478 work here, so I rebase first.
- **Batch 8, menus and dialogs.** Menu, Dropdown, the context menu, Modal, the slash menu, the model picker, the folder picker, the channel form and the power menu, onto `Menu`, `Popup` and `TextInput`.
- **Batch 9, popups and cards.** I rebase onto main first. Then `shapes/popup`, the hover card, member card, context popup, channel active card, tooltips, channel info, swarm view and gallery move onto `Popup` and `Tooltip`, with the card edge painted by `zui_paint`.
- **Batch 10, chat.** I rebase onto main first. Then the header and avatar, notice, inbox, plan card, attachments, code blocks, tool rows, thinking, folds, scroll, hover and selection, the input with IME, and the input and text slides (`chat/`, `paint/input_slide.rs`, `paint/text_slide.rs`, `shell/input_slide.rs`). Prose runs and selection become zui text nodes with spans, a small core addition.
- **Batch 11, close-out.**
  - Delete what is left of the superseded design and motion code: `FoldMotion` becomes a thin alias over `Expand` or goes, and the cell marks go.
  - Rewrite `docs/design-system.md` around zui.
  - Empty the guard's allowlist.
  - Mark the design doc's migration done.

## Conflicts and coordination

Each batch merges `origin/main` into its branch before shipping, and resolves conflicts keeping both sides. If a member's change lands in an area mid-batch, its behavior is carried into the component, and that member's tests stay green. For popups and chat (batches 9 and 10) I rebase at the start of the batch and again just before shipping.

After each batch lands I post one line in the channel with `post_to_channel`, as a finding. When batch 11 lands I report to COO2.

## Decisions

- **Parity tests guard the look.** "Looks and behaves as before" is enforced by quad- and cell-level parity tests recorded from the old code before each change, plus the existing snapshot tests. I don't rely on manual review.
- **One painter per backend.** The pixel-only drawing primitives (atlas corners, glyph shaping, icon stamping) stay as the backends behind `zui_paint` and are not counted as drawing outside zui.
- **The terminal's widget-level primitives** (ratatui `Paragraph`, `Block`) are replaced by zui nodes painted with `cells::paint`, so the guard holds the terminal to the same rule.

## What could go wrong

- **Batches are large.** If one area cannot reach exact parity without a large core change, I split the batch into a and b parts, each landing separately, rather than ship a visual change. A deliberate visual change is noted in the batch's changelog fragment.
- **Batches 9 and 10 overlap work in flight** by RUS471, RUS472, RUS474, RUS476, RUS477, RUS479, RUS480, RUS482 and RUS483. Rebasing late and keeping their tests green is the mitigation.

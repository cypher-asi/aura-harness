---
name: zui migration, batches 3 to 11
overview: Move every UI piece of the desktop app and the terminal UI onto zui, batch by batch from window chrome (3) to close-out (11), each batch on a fresh branch from main and landed through the merge queue before the next starts. Pixel goldens recorded before each batch prove the app looks the same; a source scan with a shrinking allowlist proves nothing new draws outside zui.
created_at: 2026-12-05T21:47:10Z
author: 2dbf3bbc2d0c1391e6b484f4fa71c8734c1dae8cc95090dc4c5b52431b180d5e
model: claude/claude-opus-5-5
machine: aura-rus494-2dbf
todos:
- id: b3-goldens
  content: 'Batch 3: start branch, add pixel-golden helper, record bar/lightbox/overview goldens on unchanged code'
  status: pending
- id: b3-zui
  content: 'Batch 3: zui Node::place with layout tests; zui_paint into Layers, Images resolver, window glyphs'
  status: pending
- id: b3-titlebar
  content: 'Batch 3: title_bar component; Bar over it; delete tab_bar/quads.rs'
  status: pending
- id: b3-lightbox
  content: 'Batch 3: lightbox component on Presence; paint_lightbox via zui'
  status: pending
- id: b3-overview
  content: 'Batch 3: overview row component on Presence/Transition; compose keeps only zooms; input hits via frame'
  status: pending
- id: b3-zui-only
  content: 'Batch 3: zui_only scan test with backend list and shrinking allowlist'
  status: pending
- id: b3-ship
  content: 'Batch 3: design.md, changelogs, fmt/clippy/tests/file-size, git_ship and wait for merge'
  status: pending
- id: b4
  content: 'Batch 4 panel chrome: goldens, PanelBar, Tabs swipe, IconButton, Drag dividers, ship'
  status: pending
- id: b5
  content: 'Batch 5 primitives: zui cells path, marks go, line_view into zui-kit TextInput, ship'
  status: pending
- id: b6
  content: Batch 6 side views (split into parts if large), ship each
  status: pending
- id: b7
  content: Batch 7 lists onto List/ListRow/ListHeading and Scroll, ship
  status: pending
- id: b8
  content: Batch 8 menus and modals, channel form on TextInput, ship
  status: pending
- id: b9
  content: Batch 9 popups and cards onto Popup/Tooltip, ship
  status: pending
- id: b10
  content: Batch 10 chat incl. input with IME and slides, ship
  status: pending
- id: b11
  content: 'Batch 11 close-out: remove old design/motion code and marks, rewrite design-system.md, empty allowlist, ship and report'
  status: pending
---

# zui migration, batches 3 to 11

Move every UI piece of the desktop app and the terminal UI onto zui, batch by batch from window chrome (3) to close-out (11), each batch on a fresh branch from main and landed through the merge queue before the next starts. Pixel goldens recorded before each batch prove the app looks the same; a source scan with a shrinking allowlist proves nothing new draws outside zui.

## Todos

- [ ] Batch 3: start branch, add pixel-golden helper, record bar/lightbox/overview goldens on unchanged code
- [ ] Batch 3: zui Node::place with layout tests; zui_paint into Layers, Images resolver, window glyphs
- [ ] Batch 3: title_bar component; Bar over it; delete tab_bar/quads.rs
- [ ] Batch 3: lightbox component on Presence; paint_lightbox via zui
- [ ] Batch 3: overview row component on Presence/Transition; compose keeps only zooms; input hits via frame
- [ ] Batch 3: zui_only scan test with backend list and shrinking allowlist
- [ ] Batch 3: design.md, changelogs, fmt/clippy/tests/file-size, git_ship and wait for merge
- [ ] Batch 4 panel chrome: goldens, PanelBar, Tabs swipe, IconButton, Drag dividers, ship
- [ ] Batch 5 primitives: zui cells path, marks go, line_view into zui-kit TextInput, ship
- [ ] Batch 6 side views (split into parts if large), ship each
- [ ] Batch 7 lists onto List/ListRow/ListHeading and Scroll, ship
- [ ] Batch 8 menus and modals, channel form on TextInput, ship
- [ ] Batch 9 popups and cards onto Popup/Tooltip, ship
- [ ] Batch 10 chat incl. input with IME and slides, ship
- [ ] Batch 11 close-out: remove old design/motion code and marks, rewrite design-system.md, empty allowlist, ship and report

<!-- end of generated header: edit below -->

## Where things stand

Main has zui's core and 14 kit components (`repos/zui/crates/{zui,zui-kit}`) and the batch 2 bridge. The bridge adds `aura_ui::zui_look`, which holds the tokens, motion and icon names. It adds `aura_ui_widgets::zui_look`, which holds the theme and the cell painter. It also adds `aura-desktop/src/zui_paint`, which turns a display list into the window's quads. No app UI draws through zui yet; only tests use it. The plan for the batches is in `repos/zui/docs/design.md` §7.

The size of the job matters. Batch 3 covers about 2,500 lines of desktop code. Batches 4 to 10 cover the rest of `aura-desktop` (about 67k lines) and most of `aura-ui-terminal` and `aura-ui-widgets` (about 214k lines). Today about 40 desktop files and 82 terminal and widget files paint directly.

## How every batch is done

Every batch follows the same steps:

- **Branch.** Call `git_start_task` with the batch's name, for example `zui batch 3 window chrome`. This gives a fresh branch from the latest main, so the other members' work (RUS492's docked panels, RUS493's chat file links) is already in.
- **Record the look first.** On the branch's unchanged code, add pixel goldens for the batch's area and commit them before touching anything. Each golden renders the area from fixed models, palettes, metrics and clocks (no live Stage, no wall clock). It goes through the CPU rasterizer (`raster::paint`) and is saved as a compressed PNG under `aura-desktop/src/golden/`. Terminal areas get cell-buffer goldens as text. The check allows 2 levels per channel for blend rounding and nothing more. `AURA_DESKTOP_BLESS=1` rewrites goldens. A failure writes the new image and a diff image under `target/golden-diff/`.
- **Migrate.** Each area becomes a zui component: a kit one, or an app one in `components/<name>/` of the crate that owns it, with `mod.rs` (logic), `view.rs`, `style.rs` and `tests.rs`. Its look becomes rules and tokens of the aura theme (the desktop's `zui_paint::theme`, the terminal's `zui_look`). Its motion becomes zui's `Presence`, `Transition`, `Expand` or `Flash` in place of `FoldMotion` and its own phase types. The old drawing code is deleted. The public API callers use stays where possible, so the shell, router and pointer code change little.
- **Keep behaviour tests.** Existing behaviour tests stay unchanged. A test that reads private state the batch removes, such as `overview.phase` or `glide.to`, is rewritten to assert the same thing through the new state, and nothing else.
- **Shrink the allowlist.** Remove the migrated files from the zui-only allowlist (below).
- **Write it down.** Update the status in `design.md` §7, add any decision to §8, and write changelog fragments: `repos/aura-harness/changelog.d/<branch-tail>.md`, plus `repos/zui/changelog.d/<branch-tail>.md` when zui changed.
- **Check.**
  - In `repos/aura-harness`: `cargo fmt --all -- --check`, then `cargo clippy -p <touched crates> --all-targets -- -D warnings`, then `cargo test -p <touched crates>`.
  - In `repos/zui`, when touched: the same three commands.
  - `bash repos/aura-harness/scripts/check_file_size.sh`.
  - Run `cargo hakari generate && cargo hakari manage-deps` only if a dependency changed.
- **Ship.** Call `git_ship`, wait for the merge-queue outcome, fix any failure on the same branch, and start the next batch only after this one has merged.

A large batch (6, 7, 9 or 10) may be split into numbered parts (6a, 6b and so on). Each part lands on its own, in order, and the split is noted in `design.md`.

## Changes to zui and the painter (batch 3, recorded in design.md)

The window's hand layouts compute whole-pixel rectangles that flex cannot reproduce: rounded box edges, a title centred on the bar but kept inside its room, an image fitted and centred, and a scrolled row of slots. Batch 3 makes these changes:

- **`Node::place(Rect)`.** A node can be placed at a rectangle its logic computed, inside its parent, outside the flow. This is a dynamic value, like `offset`, so it fits the rule that nodes carry no design sizes. It means adding a `placed: Option<Rect>` field, handling it in `layout/arrange.rs` and in measure (placed children don't hug), and adding tests in `crates/zui/tests/it/layout.rs`. Flex is still used wherever it gives the same pixels.
- **`zui_paint::paint` writes into `scene::Layers`.** Text goes to `over` and everything else to `under`, which matches how the bar, overview and lightbox split their quads today. Clip and layer bookkeeping keeps a start index for each list.
- **`Item::Image` is resolved by an `Images` trait** that the caller passes, `fn quad(&mut self, id: u64, rect: Rect) -> Option<Quad>`. The lightbox's picture and the overview's thumbnails come from the viewer and the thumbnail cache through it.
- **Window glyphs are named icons drawn by the painter**, in `zui_paint/glyphs.rs`: `aura.window.minimize`, `aura.window.maximize`, `aura.overview` (the 2×2 grid). The `outline` and `cross` helpers move there from `tab_bar/quads.rs`; `chrome` uses `cross` until batch 4.

## Batch 3: window chrome

**Goldens, recorded first:**

- Title bar: idle; the pointer over each box; tab 2 in front with tabs 1 and 2 busy; the overview open; 20 tabs crowded into 300 px; the title cut at 480 px. Each is checked at 14 px and 21 px.
- Lightbox: half open at a fixed clock; open with a picture; loading; failed; holding the previous picture.
- Overview row: at rest with three desktops, a placeholder, and the pointer on `+`; mid-glide.

**Title bar.** `aura-desktop/src/components/title_bar/`:

- The props are today's `tab_bar::Model`.
- The logic is `Layout::of`, `title`, `fit` and `slot`, moved unchanged.
- The view places nodes keyed `bar/tab/<i>`, `bar/overview`, `bar/new`, `bar/side-toggle`, `bar/minimize`, `bar/maximize` and `bar/power`. The front tab is the `front` variant and gets the accent border through a style rule. The busy dot is a placed box.
- Hover and hits come from the frame's hit regions, so the window boxes still win over tabs because they paint later.
- `tab_bar::Bar` keeps its API (`update`, `point`, `hover`, `slot`, `spot`, `title`, `labels`, `quads`). It caches the zui frame and re-renders it only when the model or hover changes.
- `tab_bar/quads.rs` is deleted.

**Lightbox.** `components/lightbox/`:

- `Phase` over `FoldMotion` becomes a zui `Presence`.
- `stand_in`, `room` and `fit` move unchanged.
- The view is a backdrop node (an `aura.color.scrim` token, black at 0.72), the picture as `Node::image(id).place(fit)`, or the image icon in the `failed` variant, and a caption text node. All of it sits in a layer whose opacity is the presence's visibility.
- `ImageViewer::paint_lightbox` keeps its signature.
- One visible change: closing mid-opening now turns round smoothly, as zui's `Presence` does, instead of jumping back to fully open. This is noted in the changelog. Lightbox tests that pin it are left as they are.

**Overview.** `components/overview/`:

- `Phase` becomes `Presence` and `Glide` becomes `Transition<f32>`.
- `layout::Row` stays as the logic. The view places a thumbnail image (or a placeholder with its number), the number under each slot, the `+` card, the hover and front outlines, and the bar backdrop.
- `compose.rs` keeps only putting the scene together: the live zoom and the `Zoom` ranges over the painted row's quads.
- `input.rs` hit-tests through the frame's keys `overview/desktop/<i>` and `overview/new`.

**The zui-only test.** `aura-desktop/tests/it/main.rs` and `zui_only.rs`:

- The test scans `crates/surface/aura-desktop/src` and `crates/ui/*/src` (and `aura-cli` if it paints), skipping test files.
- It looks for direct painting calls:
  - Quads: `fill(`, `fill_round(`, `Quad::solid(`, `Quad {`, `icon_in(`, `stamp(`, `.write(&mut`.
  - Cells: `render_widget`, `render_stateful_widget`, `set_string`, `set_line`, `set_span`, `cell_mut`, `set_symbol`.
- A fixed list exempts the backend, each entry with a reason: `zui_paint/`, `aura_ui_widgets::zui_look`, `scene`, `raster/`, `gpu/`, `text/`, and the primitive definitions in `shapes/`.
- Everything else that paints must be on the allowlist in `tests/it/zui_only/allowlist.rs`, each entry tagged with the batch that removes it.
- The test fails when a file paints and isn't listed. It also fails when a listed file no longer paints, so the list can only shrink.

## Batches 4 to 10

- **4, panel chrome.** Panel bars (`chrome/`) use a `PanelBar` app component. The tab strip's swipe and slide (`strip_slide.rs`) become kit `Tabs` with zui motion. Icon boxes become `IconButton`, and dividers use `Drag`. Pull main first, because RUS492 is working in the docked panels.
- **5, primitives.** Button, IconView, CopyButton, StatusDot, RowBadge, Progress, RelativeTime, DropMark, SearchField and Status in `aura-ui-widgets/src/components/` render through zui into cells (`zui_look::cells::paint`). The button marks (`Button::mark`, `text_button_mark`) are replaced by the zui frame's hit regions.
  - This is the first text-input work. RUS472's `line_view` (`aura-ui-widgets/src/components/line_view.rs`) moves into `zui-kit/src/components/text_input/line.rs` without being rewritten: `floor_boundary`, `window` and `point_at` keep their bodies and tests.
  - The one change: a character's column width comes from a `fn(char) -> usize` the backend passes, because zui uses only the standard library and can't take `unicode-width`. The app passes unicode-width's.
  - `shown_spans` and `caret_spans` stay in the widgets crate as a thin cell adapter over the moved logic.
  - The test that a click lands on the right character (`columns_map_to_bytes_with_wide_characters`) and the `line_field/pointer.rs` tests must pass.
- **6, side views.** Canvas and graph, flow minimap, workflow editor, BENCH, HOST, PROCESSES, settings, account, profile, FILES, REPO and TRACE. This batch is likely split into parts.
- **7, lists.** ListHeading, list_row, agent_row, detail_row, the list drawer and bands, the scrollbar (`Scroll`), the todo drawer and the queue panel, onto kit `List`, `ListRow` and `ListHeading`.
- **8, menus and modals.** Menu, Dropdown, the context menu, Modal, slash menu, model picker, folder picker, channel form (its fields on `TextInput`) and power menu.
- **9, popups and cards.** `shapes/popup`, the hover card, member card, context popup, channel active card, tooltips, channel info, swarm view and gallery, onto kit `Popup` and `Tooltip` with `anchor::place`.
- **10, chat.** The native chat (`chat/`): header and avatar, notice, inbox, plan card, attachments, code blocks, tool rows, thinking, folds (`Expand`), scroll, hover and selection, the input with IME on `TextInput`, and the slides (`input_slide.rs`). The chat-link work and the folds' turn-round (RUS481) must keep passing. Pull main first, because RUS493 is working here.

## Batch 11: close-out

- Remove `FoldMotion`, `fold_progress`, the colour roles superseded in `aura_ui::design` and `aura_ui_widgets::design`, and any remaining cell marks.
- Rewrite `docs/design-system.md` around zui.
- Empty the allowlist, so the zui-only test runs with no exceptions.
- Mark every batch landed in `design.md`.
- Report to COO2.

## Where this could stop

- If a golden can't be met without changing zui's layout or painter model beyond what is listed above, record the choice in `design.md` and continue. Stop and report only if the app would have to look different.
- If the merge queue rejects a batch for conflicts with members' work, pull main, resolve keeping their changes, and ship again.
- Batches 6 to 10 are very large. If a session runs out partway, the last landed batch and the allowlist show exactly what is left, and that is what goes in the report to COO2.

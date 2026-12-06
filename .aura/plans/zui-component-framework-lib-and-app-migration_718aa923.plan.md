---
name: 'zui: component framework lib and app migration'
overview: Build zui, a renderer-agnostic component framework with its own styling system and one behavior/animation model, as a standalone project in `repos/zui/` with no aura dependency. Then move the desktop app's UI onto it in batches through the merge queue, least-contended areas first.
created_at: 2026-12-05T20:29:34Z
author: 4ba26ef31d58de58a255c1f1c747b14a29467cc9bddb49ef6501be61828f2508
model: claude/claude-opus-5-5
machine: aura-rus484-4ba2
todos:
- id: b0-doc-plumbing
  content: 'Batch 0: write repos/zui/docs/design.md, scaffold repos/zui, add zui to queue-check.sh, changelog Project::ZUI, queue tests and monorepo docs; ship'
  status: pending
- id: b1-core
  content: 'Batch 1: build zui core (geom, style, motion, behavior, component, layout, paint, event) with tests/it'
  status: pending
- id: b1-kit
  content: 'Batch 1: build zui-kit components in per-component folders with logic tests; run zui gates and ship'
  status: pending
- id: report-core
  content: Report to COO2 once the doc and core have landed
  status: pending
- id: b2-bridge
  content: 'Batch 2: aura-ui tokens and FoldMotion on zui, aura theme mapping, desktop quad painter and cell painter adapters; ship'
  status: pending
- id: b3-window
  content: 'Batch 3: title bar, desktop overview and lightbox as zui components; ship'
  status: pending
- id: b4-chrome
  content: 'Batch 4: panel bars, tab strip, icon boxes and dividers as zui components; ship'
  status: pending
- id: b5-primitives
  content: 'Batch 5: aura-ui-widgets primitives (Button, CopyButton, IconView, badges, progress, search field) on zui; ship'
  status: pending
- id: b6-side-views
  content: 'Batch 6: canvas, graph, workflow editor and uncontended side panel views on zui; ship'
  status: pending
- id: b7-lists
  content: 'Batch 7: headings, rows, list drawer, bands, scrollbar, todo drawer and queue panel on zui; ship'
  status: pending
- id: b8-menus
  content: 'Batch 8: menus, dropdown, context menu, modals and pickers on zui; ship'
  status: pending
- id: b9-popups
  content: 'Batch 9: popups, hover and member cards, context popup, swarm view, gallery, channel info on zui; ship'
  status: pending
- id: b10-chat
  content: 'Batch 10: chat pieces, folds, selection, input, IME and slides on zui; ship'
  status: pending
- id: b11-closeout
  content: 'Batch 11: delete superseded code, rewrite design-system.md, add the no-paint-outside-zui test; ship and report to COO2'
  status: pending
---

# zui: component framework lib and app migration

Build zui, a renderer-agnostic component framework with its own styling system and one behavior/animation model, as a standalone project in `repos/zui/` with no aura dependency. Then move the desktop app's UI onto it in batches through the merge queue, least-contended areas first.

## Todos

- [ ] Batch 0: write repos/zui/docs/design.md, scaffold repos/zui, add zui to queue-check.sh, changelog Project::ZUI, queue tests and monorepo docs; ship
- [ ] Batch 1: build zui core (geom, style, motion, behavior, component, layout, paint, event) with tests/it
- [ ] Batch 1: build zui-kit components in per-component folders with logic tests; run zui gates and ship
- [ ] Report to COO2 once the doc and core have landed
- [ ] Batch 2: aura-ui tokens and FoldMotion on zui, aura theme mapping, desktop quad painter and cell painter adapters; ship
- [ ] Batch 3: title bar, desktop overview and lightbox as zui components; ship
- [ ] Batch 4: panel bars, tab strip, icon boxes and dividers as zui components; ship
- [ ] Batch 5: aura-ui-widgets primitives (Button, CopyButton, IconView, badges, progress, search field) on zui; ship
- [ ] Batch 6: canvas, graph, workflow editor and uncontended side panel views on zui; ship
- [ ] Batch 7: headings, rows, list drawer, bands, scrollbar, todo drawer and queue panel on zui; ship
- [ ] Batch 8: menus, dropdown, context menu, modals and pickers on zui; ship
- [ ] Batch 9: popups, hover and member cards, context popup, swarm view, gallery, channel info on zui; ship
- [ ] Batch 10: chat pieces, folds, selection, input, IME and slides on zui; ship
- [ ] Batch 11: delete superseded code, rewrite design-system.md, add the no-paint-outside-zui test; ship and report to COO2

<!-- end of generated header: edit below -->

## How the UI is built today

The desktop app (`repos/aura-harness/crates/surface/aura-desktop`, about 65k lines) draws the terminal UI on a GPU window. `aura_ui_terminal::App` (about 186k lines) holds the state and draws every panel into a ratatui cell grid using the widgets in `aura-ui-widgets` (Button, ListHeading, list_row, CopyButton, Dropdown, Modal, PlanCard, menus and so on). The desktop turns those cells into quads (`paint/`, `scene.rs`) and draws some pieces itself in pixels: the title bar (`tab_bar/`), panel bars and tabs (`chrome/`), the native chat (`chat/`), popups (`shapes/popup`), the overview (`shell/overview/`), the lightbox (`viewer/`) and the canvas (`canvas/`).

Design tokens are spread across three places. Sizes and motion are in `aura_ui::design`: `FOLD`, `fold_progress`, `FoldMotion` with its mid-flight `reversed`, `ICON_BUTTON_RADIUS` and `icon_button_side`. Colour roles are in `aura_ui_widgets::design`, and palettes in `aura_ui_widgets::themes`. Each animation (fold, input slide, strip slide, overview zoom, lightbox fade, tab swipe) has its own small state type on top of `FoldMotion`. Components reach the desktop through cell "marks", for example `Button::mark` and `text_button_mark`. Nothing separates a component's logic from how it looks.

## Where zui lives

zui will be **a project of its own at `repos/zui/`**, with its own Cargo workspace, `Cargo.lock`, `clippy.toml`, `CHANGELOG.md` and `changelog.d/`. This follows the `repos/aura-db` precedent. Harness crates depend on it by path (`../../../../zui/crates/zui`), and zui never depends on them.

A crate inside the harness workspace would inherit `workspace-hack` and the harness's workspace fields, so another project could not use it on its own. zui uses only the standard library. A test in zui checks that its manifests name no `aura*` crate.

The project has two crates:

- **`zui`** is the core: geometry, the style system, behaviors and motion, the component model, layout, events and the display list.
- **`zui-kit`** holds the standard components, each in its own folder `components/<name>/` with `mod.rs` (props, state, messages, update), `view.rs` (node tree), `style.rs` (default rules) and `tests.rs`.

The merge queue has to learn about the new project. Today `.aura/queue-check.sh` checks nothing for a change under `repos/zui/`, and `changelog::Project` would file its fragments under the harness. Batch 0 fixes both.

## The component model

Each component is a type that implements `zui::Component`. Its parts are kept apart:

- **Logic.** `Props`, `State: Default`, `Message`, and `update(props, &mut state, &Event, &Cx) -> Option<Message>`. It is pure and gets `now: Instant` passed in, so it can be tested with no renderer and no clock.
- **Presentation.** `view(props, state, &ViewCx) -> Node` returns a tree of nodes: box, text, icon and image. Each node has a key, style classes and variants, and its interaction states. It has no colours, sizes or durations. The only numbers it may hold are dynamic values such as a progress fraction, and animated values the behaviors produce (offset, height, opacity).
- **Look.** A `StyleSheet` of rules. Each component's default rules live in its `style.rs`, and a theme can override any of them.

Components combine in two ways:

- **Composition.** A parent's view embeds its children's views, and its update forwards events to them by key.
- **Extension.** A `Specialize` trait lets a component reuse a base component's logic and view. It maps its own props to the base's, adds classes or variants, and can wrap the base's node. For example, `IconButton` is `Button` plus the `icon` variant, `CopyButton` is `Button` plus a `Flash` behavior, and `Tooltip` is `Popup` plus the `tooltip` class. Nothing is copied.

Rendering takes three steps: resolve styles for the node tree against the theme, lay it out (`zui::layout`), and paint it into a `DisplayList`. The display list holds rects with fill, border, radius and shadow, text runs with a type role and colour, icons by id, images, clip and layer (opacity, translate, scale) pushes, and hit regions with a key and cursor.

Layout works in abstract units, so one engine serves both pixels (desktop) and cells (terminal). It is a small flex model: row, column and stack; fixed, fill and hug sizes; padding, gap and alignment. Text is measured through a `TextMeasure` trait that the backend provides. The tests use a monospace measurer.

## The style language

The style system works like CSS, written as typed Rust with no parser.

- **Tokens** are named values, much like CSS custom properties. They cover colours, spacing, radii, the type scale, shadows, durations and easings. Well-known names are constants (`color.accent`, `radius.button`, `duration.fold`). Apps can add their own.
- **Values.** A style value is either `Value::Token(name)` or a literal. A missing token resolves to a fallback, and `Theme::check` reports it, so a test can require that every referenced token exists.
- **Selectors** are built as `Selector::class("button").variant("large").on(State::Hover)`. The states are hover, pressed, focused, disabled, selected, open and done.
- **Cascade.** Specificity runs class < class+variant < class+state < all three, and a later rule wins a tie. A rule sets any subset of the properties: fill, text colour, border, radius, padding, gap, type role, opacity, shadow and transition.
- **Themes.** A `Theme` is a token map plus a sheet. `Theme::extend` overrides tokens or rules, so day, night and the palettes are token swaps.
- The kit's default sheet is the union of each component's `style.rs`.

## Behaviors and the one way to animate

Components attach behaviors as fields in their state. They never reimplement them.

- **`motion`** contains:
  - `Easing` (linear, cubic out, cubic in-out).
  - `Transition<T: Lerp>`, which has a start, an end, a start time, a duration token and an easing. It provides `value(now)`, `running(now)`, and `retarget(to, now)`. `retarget` turns round mid-flight from where the value has got to, through the inverse easing, as `FoldMotion::reversed` does today.
  - `Presence` for enter and exit (hidden, entering, shown, exiting).
  - `Expand` for collapse and expand of a measured extent.
  - `Flash` for the copy check and the jump flash.

  Everything moves on these, with durations and easings from tokens. `duration.fold` is 150 ms with cubic ease-out, the current `FOLD` curve.
- **`interaction`** is a hover, press, focus, disabled and selected state machine fed pointer and key events. It produces the style `State`s and an `Activated` on a release inside.
- **`drag`** handles a threshold, deltas and axis lock, for dividers, canvas panning and overview dragging.
- **`scroll`** handles viewport and content, wheel and swipe steps, clamping, scroll-into-view and scrollbar thumb geometry, with optional smooth motion through `Transition`.
- **`anchor`** places a popup: anchor rect, preferred side and alignment, and the viewport, with flip and shift to stay on screen. It replaces the `hover_card::place` and `Dropdown::anchor` rules.
- **`focus`** handles focus order and the focus ring state.

The inputs to the animation model are RUS481's collapsible fix and RUS469's overview zoom: one curve both ways, and turning round from where it got to. Both are already captured in `FoldMotion`, and `Transition` generalises it.

## Phase 1: design doc, project and core

**Batch 0** is the doc and the project plumbing, in one PR:

- `repos/zui/docs/design.md` records the architecture, component model, style language, behavior and animation model, crate placement and the batch plan, with a Decisions section.
- The `repos/zui/` skeleton: workspace `Cargo.toml` with the harness's lint set and `rust-version = "1.88.0"`, `clippy.toml`, `README.md`, `CHANGELOG.md`, `changelog.d/README.md`, and both crates with a minimal `lib.rs` and the independence test in `tests/it/`.
- `.aura/queue-check.sh`:
  - A `ZUI_DIR` block. A zui code change runs `cargo fmt --check` and zui's build or test (`--manifest-path repos/zui/Cargo.toml --workspace`).
  - Once the harness's `Cargo.lock` lists `zui`, the harness crates that depend on it run too. This uses the aura-db pattern, generalised from `db_dependents` and `harness_uses_db` into functions that take the crate name.
  - zui's changelog files run the fragment check, and `TOP_EVERY` or a change with no base turns zui on.
- `aura-exec-merge-queue` `changelog/project.rs` gets `Project::ZUI` (`name = "zui"`, root `repos/zui`), added to `PROJECTS`, with its tests. The `aura changelog --project` doc in `aura-cli` and `changelog.rs`'s module doc mention it.
- New harness tests in `tests/it/queue_check/projects.rs` and `fragments.rs` cover a zui change, plus a `zui/` prefix in `mod.rs`'s path helper.
- `docs/monorepo.md` and `docs/README.md` list the project.

**Batch 1** is the zui core and kit, in one PR. `crates/zui/src/` has `geom.rs`, `style/` (tokens, value, selector, sheet, computed, theme), `motion/` (easing, lerp, transition, presence, expand, flash), `behavior/` (interaction, drag, scroll, anchor, focus), `component/` (trait, node, specialize), `layout/`, `paint/` (display list, render) and `event.rs`. `zui-kit` adds button, icon_button, copy_button, collapsible, list_heading, list_row, list, tabs (strip with a sliding indicator), popup, tooltip, menu, panel, divider and text_input, each in its own folder. The tests in `tests/it/` cover:

- the cascade and specificity;
- a theme swap that changes the look and leaves the logic alone;
- that `retarget` is continuous mid-flight and both ways;
- enter and exit reversal;
- anchor flipping;
- scroll clamping;
- the drag threshold;
- the layout cases;
- the display list and hit regions;
- that every component's view uses classes only and every token it references exists;
- each component's logic with no renderer.

After batch 1 lands, I report to COO2.

## Phase 2: migrate the app in batches

Each batch is its own branch from the latest main, shipped and merged before the next one starts. Unless a batch says otherwise, the app must look and behave the same. The desktop's pixel and quad tests (`shell/snapshot/*`, `graph_pinned.rs`, `fold_motion.rs`, `fold_samples.rs`, `input_slide.rs`, `strip_slide.rs`) are the guard: they must pass unchanged.

| Batch | What moves onto zui | Contended by |
|---|---|---|
| 2 Bridge | `aura-ui` depends on zui. `aura_ui::design`'s `FOLD`, `fold_progress`, `FoldMotion` and button sizes become zui tokens and `Transition`. An aura token set and a theme mapping from `ThemeColors` (`aura-ui-widgets/src/zui_theme.rs`). The desktop painter turns a `DisplayList` into `Quad`s (`aura-desktop/src/zui_paint/`). A cell painter turns a `DisplayList` into a ratatui `Buffer` (`aura-ui-widgets/src/zui_cells/`). | none |
| 3 Window chrome | Title bar tabs and boxes (`tab_bar/`), the desktop overview (Presence and Transition, drag, scroll), the lightbox (Presence) | none |
| 4 Panel chrome | `chrome/`: panel bars, `TabStrip` swipe as zui `Tabs`, icon boxes as `IconButton`, dividers as `Divider` on `drag` | none |
| 5 Primitives | `aura-ui-widgets`: Button, IconView, CopyButton, StatusDot, RowBadge, Progress, RelativeTime, DropMark, SearchField and Status as zui components with cell and pixel presentations, replacing the button marks | low |
| 6 Side views | Canvas and graph, flow minimap, the workflow editor, BENCH, HOST, PROCESSES, settings, account and profile, FILES, REPO, TRACE | low |
| 7 Lists | ListHeading, list_row, agent_row, detail_row, list_drawer, list bands, scrollbar, todo drawer, queue panel | RUS475, RUS478 |
| 8 Menus and modals | Menu, Dropdown, context menu, Modal, slash menu, model picker, folder picker, channel form, power menu | low |
| 9 Popups and cards | `shapes/popup`, hover card, member card, context popup, channel active card, tooltips, channel info, swarm view, gallery | RUS471, RUS474, RUS480, RUS482, RUS483 |
| 10 Chat | Message header and avatar, notice, inbox, plan card, attachments and thumbnails, code blocks, tool rows, thinking, folds, scroll, hover and selection, input with IME, input slide, strip slide | RUS472, RUS476, RUS477, RUS479, RUS481 |
| 11 Close-out | Remove the superseded design and motion code and the cell marks. Rewrite `docs/design-system.md` around zui. Add a test listing UI modules that paint without zui, with an empty allowlist. | none |

Each batch keeps the same shape. The area's logic and state go into a zui component, either a kit component or an app component in a `components/<name>/` folder inside the aura crate that owns it. Its look goes into style rules on the aura theme, its motion onto zui behaviors, and the old drawing code is deleted. Before each batch I rebase onto main and keep the other members' changes. Batches 9 and 10 go last because the most members are working there.

## Gates and shipping

Every batch runs the gates in each project it touches:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test` for the touched crates (`-p aura-desktop`, `-p aura-ui-widgets`, `-p aura-ui-terminal` and so on, plus `--manifest-path repos/zui/Cargo.toml --workspace`)
- `bash repos/aura-harness/scripts/check_file_size.sh`

After a dependency change in the harness, I run `cargo hakari generate && cargo hakari manage-deps`.

Changelog fragments go in `repos/zui/changelog.d/<branch>.md` for zui changes and in `repos/aura-harness/changelog.d/<branch>.md` for harness changes. Each batch uses `git_start_task` and then `git_ship`.

## Decisions

These are taken as the conventional defaults and recorded in `design.md`:

- zui is a standalone project under `repos/` and uses only the standard library.
- The style language is typed Rust. There is no CSS text parser for now.
- One display list serves every backend, and layout uses abstract units. There is no wgpu dependency in zui. The desktop keeps its own quad renderer through a painter adapter, and a reference renderer for other projects is a later, optional crate.
- Time is always passed in. zui never reads a clock.
- The terminal (CLI) keeps working throughout. Components get a cell presentation through the same display list, so the CLI and the desktop share each component's logic and look.

## What could go wrong

- **Conflicts with the twelve members changing the UI.** The contended areas go last, every batch is rebased first, and each batch is small enough to redo.
- **Pixel drift.** The snapshot and quad tests must pass unchanged. A batch that has to change the look says so in its changelog.
- **Queue blind spots.** Until batch 0 lands, a zui-only change would check nothing, so batch 0 lands before any zui code.
- **Scale.** The terminal UI is large. If one batch grows too big, it is split by panel rather than left half-migrated.

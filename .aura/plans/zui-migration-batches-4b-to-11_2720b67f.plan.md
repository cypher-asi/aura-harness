---
name: 'zui migration: batches 4b to 11'
overview: 'Finish moving the app''s UI onto zui, one merge-queued batch at a time: 4b terminal panel chrome, 5b primitives, 6 side views, 7 lists, 8 menus and modals (now mine as well), 9 popups and cards, 10 chat, and 11 close-out, until the zui_only allowlist is empty. Every batch keeps the snapshots recorded on the old code matching.'
created_at: 2026-12-05T23:12:10Z
author: 11f12cecbf50971fef2d8a21f6342635dacae359c918a57ea5bbbe541b820e92
model: claude/claude-opus-5-5
machine: aura-rus506-11f1
todos:
- id: check-5a
  content: Check batch 5a's queue state; take it over if it failed and RUS494 can't fix it
  status: pending
- id: 4b-bridge
  content: '4b: zui border sides, rich text runs, cell painter merge/backdrop/marks, desktop painter support, line bridge'
  status: pending
- id: 4b-goldens
  content: '4b: record terminal cell goldens of bars, swipe, hosted bodies before changing chrome'
  status: pending
- id: 4b-chrome
  content: '4b: chrome, header, tabs, app_header, plan_bar, review_bar onto zui; delete old drawing'
  status: pending
- id: 4b-swipe-drag
  content: '4b: kit Tabs index-space accent replaces TabSwipe; desktop dividers on DividerState'
  status: pending
- id: 4b-ship
  content: '4b: allowlist, design.md, changelogs, checks, git_ship and wait for merge'
  status: pending
- id: 5b
  content: '5b: primitives through zui in terminal and desktop brush; remove button marks; ship'
  status: pending
- id: '6'
  content: '6: side views onto zui (split if large); ship'
  status: pending
- id: '7'
  content: '7: lists, bands, drawers, queue panel onto zui; ship'
  status: pending
- id: '8'
  content: '8: Modal frame as kit Modal card, menus as kit Menu; ship'
  status: pending
- id: '9'
  content: '9: popups and cards on kit Popup/Tooltip (render_popup + render_popup_scrolled); ship'
  status: pending
- id: '10'
  content: '10: chat in both apps onto zui (split 10a/10b); ship'
  status: pending
- id: '11'
  content: '11: close-out: remove superseded code, rewrite design-system.md, empty allowlist; ship'
  status: pending
---

# zui migration: batches 4b to 11

Finish moving the app's UI onto zui, one merge-queued batch at a time: 4b terminal panel chrome, 5b primitives, 6 side views, 7 lists, 8 menus and modals (now mine as well), 9 popups and cards, 10 chat, and 11 close-out, until the zui_only allowlist is empty. Every batch keeps the snapshots recorded on the old code matching.

## Todos

- [ ] Check batch 5a's queue state; take it over if it failed and RUS494 can't fix it
- [ ] 4b: zui border sides, rich text runs, cell painter merge/backdrop/marks, desktop painter support, line bridge
- [ ] 4b: record terminal cell goldens of bars, swipe, hosted bodies before changing chrome
- [ ] 4b: chrome, header, tabs, app_header, plan_bar, review_bar onto zui; delete old drawing
- [ ] 4b: kit Tabs index-space accent replaces TabSwipe; desktop dividers on DividerState
- [ ] 4b: allowlist, design.md, changelogs, checks, git_ship and wait for merge
- [ ] 5b: primitives through zui in terminal and desktop brush; remove button marks; ship
- [ ] 6: side views onto zui (split if large); ship
- [ ] 7: lists, bands, drawers, queue panel onto zui; ship
- [ ] 8: Modal frame as kit Modal card, menus as kit Menu; ship
- [ ] 9: popups and cards on kit Popup/Tooltip (render_popup + render_popup_scrolled); ship
- [ ] 10: chat in both apps onto zui (split 10a/10b); ship
- [ ] 11: close-out: remove superseded code, rewrite design-system.md, empty allowlist; ship

<!-- end of generated header: edit below -->

## Where things stand

Batches 0 to 4a are on main. Batch 5a (line_view's column logic moved into zui-kit's `TextInput`) is waiting in the merge queue on `aura/zui-batch-5-line-view-into-textinput-rus494`. Each of my batches pulls main before it ships, so 5a comes in once it lands. If 5a fails in the queue and RUS494 can't fix it, I take that branch over before going on.

The allowlist in `aura-desktop/tests/it/zui_only/allowlist.rs` holds about 90 files: 7 in batch 4, 8 in batch 5, 25 in batch 6, 14 in batch 7, 7 in batch 8, 9 in batch 9 and 20 in batch 10. COO2 has now given me batch 8 too, so the allowlist has to end up completely empty.

## What every terminal batch needs first: three bridge pieces in zui

Almost every terminal file draws ratatui `Line`s of styled spans, box-drawing frames and `Clear`. The cell painter (`aura-ui-widgets/src/zui_look/cells.rs`) handles none of these today, so batch 4b adds three pieces that every later batch uses:

- **Borders in cells.** zui's `Border` gains sides (top, right, bottom and left; all four by default), set by a `border_sides` declaration. The cell painter draws a box's border as line segments and merges each segment into whatever line already sits in the cell, using ratatui 0.30's `Cell::merge_symbol` with `MergeStrategy::Exact`. Corners and joints (`┌ ├ ┬ ┼`) come out of the merge, so a rule whose ends reach the side borders gives `├ ┤`, as `render_divider` and the hosted body draw today. A border 1 wide draws light lines and one 2 wide or more draws heavy ones, which is how the scrollbar's thumb `┃` gets drawn. The desktop painter keeps drawing borders on all sides unless they are turned off.
- **Rich text.** Some text gets its colours and marks from the app's data: highlighted code, markdown, and the spans the existing row builders produce. zui gains `Content::Rich(Vec<Run>)`. A `Run` is text with an optional colour, an optional backdrop and marks (bold, italic, underline, dim, reversed, crossed out). It is laid out as one row, and each run paints as an `Item::Text` that now also carries `backdrop` and `marks`. This follows the same decision as `Node::tint`: design colours still come from the theme, and a run's colour is what the data reports. The cell painter writes the backdrop and marks into the cells. The desktop painter draws the backdrop as a box and the marks with its fonts.
- **Line bridge.** `aura_ui_widgets::zui_look::text` turns ratatui `Line`s into rich-text nodes. `zui_look::draw_lines(buf, area, lines, theme)` lays them out one cell per unit and paints them with `cells::paint_in`. `crate::view::draw_lines` and every `Paragraph::new(lines)` in a migrated file then go through it. `Clear` becomes a box filled with the background. `TermColors` maps a role the theme leaves at `Reset` back to `Reset`, so the cells come out exactly as they did before.

This makes the drawing go through zui everywhere. It does not, on its own, make every row builder a component. Each batch does that for its own area's chrome (frames, bars, buttons and tabs): logic in the module root, the node tree in `view.rs` and rules in `style.rs`. A row's text stays the data its builder makes. I record this as a decision in design.md.

## Batch 4b: terminal panel chrome, the tab swipe and the dividers

Files that leave the allowlist: `renderer/chrome/mod.rs`, `renderer/tabs/draw.rs`, `renderer/header/draw.rs`, `renderer/app_header.rs`, `renderer/plan_bar/mod.rs` and `renderer/review_bar.rs`.

- `renderer/chrome/` becomes an app component. `view.rs` builds the panel's frame: the body, hosted body and stacked-part borders, the divider rule with its joints, and the scrollbar track and thumb, with the thumb placed by zui's `Scroll` thumb math. `style.rs` holds the `panel-frame`, `rule` and `scrollbar` rules, with variants for borders on and off and for the body's bottom rule. `body_block` and `stacked_block` become a `Frame` value with `inner(area)` and `draw(buf, area, theme)`, plus a bottom title for `detail` and `plan_doc`. All 58 call sites move to it. `Body::draw`, `draw_document` and the pinned row go through `zui_look::draw_lines`.
- `renderer/header/` and `renderer/tabs/` build the bar as nodes: frame edges with their dividers, the labelled and icon tabs lit by state classes, the scope, close and expand buttons, and the title and info cell, whose info keeps its colour through `tint`. The accent is a border segment, so it is a coloured run of the frame's own line rather than a recolouring of cells after they are drawn. `draw.rs` is deleted.
- `app_header.rs`, `plan_bar` and `review_bar` draw their frame through the chrome component and their rows through the line bridge.
- **The swipe becomes kit Tabs.** zui-kit's `Tabs` gains an index-space accent: `TabsState::accent`, a `Transition<f32>` of the accent's left edge on the theme's standard motion (150 ms, cubic ease-out, the same curve `TabSwipe` uses today), and `cover(index)`. The terminal (`app/tab_swipe.rs`) and the desktop (`chrome/tabs`) both hold it. `aura-ui-widgets/src/animation/swipe.rs` (`AccentSpan`, `TabSwipe`) is deleted. Its tests move to the kit as `Transition` tests: the swipe starts on the old tab, the old tab drains as the new one fills, a retarget mid-flight picks up from where it is, and the swipe settles exactly on its tab.
- **Dividers move onto Drag.** While a divider is dragged, the desktop pointer (`shell/pointer/mod.rs`) holds a `zui_kit::DividerState` and feeds it pointer events. It adds the `Moved` deltas to the edge where the press started and hands that edge to `chrome.drag`, so the splits come out the same as now.
- Verification: the terminal's `TestBackend` tests (`chrome`, `header`, `plan_bar`, `tabs`, `side_panel_tabs`, `panel_border_toggles`, `day_colors`) and the desktop goldens (`chrome`, `fold_motion` and the rest) pass unchanged. Before changing any code I record cell goldens of the bars mid-swipe, in each tab style, with borders on and off, and of a hosted body, then check they still pass after.

## Batches after 4b

Each batch follows the same shape. I record a golden first, move the area's chrome into `view.rs` and `style.rs`, route its lines through the bridge, delete the old drawing code, remove its files from the allowlist and write it up in design.md.

- **5b primitives:** `Button`, `IconView`, `CopyButton`, `StatusDot`, `RowBadge`, `Progress`, `RelativeTime`, `DropMark`, `SearchField` and `Status` are drawn as kit `Button`, `IconButton` and `CopyButton` nodes, or as app components, in the terminal. `paint/brush/{buttons,glyphs,mod}.rs` draw through `zui_paint`. The button marks (`Button::mark`, `text_button_mark`) go away; the desktop finds buttons from the display list's hit regions. Widgets leaving the allowlist: `animation/fade`, `header`, `notice`, `progress` and `status`.
- **6 side views:** canvas, graph, flow, minimap and timeline, workflow, BENCH, HOST, REPO strip, plan doc, run log and `view.rs`. The canvas pens become zui boxes and icons.
- **7 lists:** the list drawer, side list, detail, queue panel, todo drawer and its row fitting, in-flight queue, list bands, the desktop's `paint/bands*` and `panels`, and `pointer/turn`. Rows become kit `ListRow` and `ListHeading`, and the scrollbar uses the chrome component.
- **8 menus and modals:** the ratatui `Modal` frame and backdrop (`modal/backdrop.rs`) become zui-kit's `Modal::view` card with its title, which moves every dialog at once (help, project info, plan, merge entry, approval, model picker, folder picker and power menu). Slash, mention, context and `Dropdown` menus become kit `Menu` views (`menu/look.rs`, `slash_menu`, `mention_menu`, `modals/context`, `modals/image` and the desktop's `paint/menu_card`).
- **9 popups and cards:** `components/popup.rs` with `render_popup` and `render_popup_scrolled` together, the desktop's `context.rs` and `paint/overlay`, the HUD and its notice, images and the swarm view. These go onto kit `Popup` and `Tooltip`, with zui's `anchor::place`. The context card already uses the standard popup.
- **10 chat:** both apps' chat. Header and avatar, blocks, code, folds, hover, selection light, input with IME and ring, prose, copies, links, waiting, text slide, notice, cursor, the message renderer, tool cards and the diff. Folds run on `Expand` and slides on `Transition`.
- **11 close-out:** remove the superseded motion and design code (`FoldMotion` users, the old `animation/` types) and any mark left. Rewrite `docs/design-system.md` around zui. Leave the allowlist empty and change the test to require that, with `(4..=10)` dropped.

## How each batch ships

Each batch starts on its own branch with `git_start_task`. Before shipping it runs `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` in `repos/aura-harness` and in `repos/zui`, `cargo test` for each crate it touches (`zui`, `zui-kit`, `aura-ui-widgets`, `aura-ui-terminal`, `aura-desktop` with `--test it zui_only::`), and `bash repos/aura-harness/scripts/check_file_size.sh`. It ships with `git_ship` and adds changelog fragments in `repos/aura-harness/changelog.d/` and, when zui changes, `repos/zui/changelog.d/`. The next batch starts only after the queue reports the merge. Large batches are split as 4 was (6a/6b, 10a/10b and so on), and each split is noted in design.md. If my budget runs short, I report exactly which batches landed and which remain.

## Decisions

- The terminal's frames are zui borders with sides, and ratatui's exact merge turns them into joints. Recolouring cells after they are drawn goes away.
- Text whose look is data (highlighting, markdown, the spans of row builders) is rich text: runs with data colours and marks. Design colours stay in the theme.
- The tab accent is the kit `Tabs` accent in tab-index space rather than its pixel indicator. Tabs of different widths then swipe exactly as they do now.
- Batch 8 goes between 7 and 9, so the popups of batch 9 build on the modal card and the menus.
- "The tab strip's swipe" means the panel bars' accent swipe. The desktop's ATTACHED strip slide belongs to the chat, batch 10.

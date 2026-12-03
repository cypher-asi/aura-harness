---
name: Panel tabs component with accent swipe
overview: Pull panel tab drawing into one tab component per front end, nested in the panel header (terminal `renderer::tabs::Tabs`, desktop `chrome::tabs::TabStrip`). Both draw from one shared, clock-driven accent swipe model, so switching tabs drains the accent border out of the old tab and fills it into the new one in 150 ms.
created_at: 2026-12-02T07:22:42Z
author: 5b61c6b06f4425023b1cbd9afa94058b4a354aad5590f853d9553400f41c32fd
model: claude/claude-opus-5-5
machine: aura-rus230-5b61
todos:
- id: branch
  content: git_start_task for the panel tabs swipe branch
  status: pending
- id: swipe-core
  content: Add animation/swipe.rs in aura-ui-widgets (TAB_SWIPE, AccentSpan, TabSwipe) with unit tests
  status: pending
- id: app-state
  content: 'Add app/tab_swipe.rs TabSwipes on App: frame clock, tab_accent, tabs_swiping, set_frame_time, settle_tab_swipes'
  status: pending
- id: term-tabs
  content: Create renderer/tabs component (Tabs, IconTab, tab_style, label + accent drawing by cells) with tests
  status: pending
- id: term-header
  content: Nest Tabs in PanelHeader, compute accent in header::show, update all panel call sites and header tests
  status: pending
- id: pane-chrome
  content: Add accent to PaneChrome with accent_span(), fix literals
  status: pending
- id: desktop-strip
  content: Create chrome/tabs.rs TabStrip (layout, hit, pixel-level swipe quads), nest in BarLayout, update chrome tests
  status: pending
- id: desktop-shell
  content: Pass frame time to the TUI and keep dirty while tabs swipe; desktop swipe tests
  status: pending
- id: e2e-tests
  content: Add renderer/tests/tab_swipe.rs (keyboard switch, start/middle/end, interrupted) and fix tests caught mid-swipe
  status: pending
- id: docs
  content: Update STYLEGUIDE Panel Headers and desktop chrome, add changelog.d entry
  status: pending
- id: checks-ship
  content: cargo fmt, clippy -D warnings, tests for the three crates, file-size check, then git_ship
  status: pending
---

# Panel tabs component with accent swipe

Pull panel tab drawing into one tab component per front end, nested in the panel header (terminal `renderer::tabs::Tabs`, desktop `chrome::tabs::TabStrip`). Both draw from one shared, clock-driven accent swipe model, so switching tabs drains the accent border out of the old tab and fills it into the new one in 150 ms.

## Todos

- [ ] git_start_task for the panel tabs swipe branch
- [ ] Add animation/swipe.rs in aura-ui-widgets (TAB_SWIPE, AccentSpan, TabSwipe) with unit tests
- [ ] Add app/tab_swipe.rs TabSwipes on App: frame clock, tab_accent, tabs_swiping, set_frame_time, settle_tab_swipes
- [ ] Create renderer/tabs component (Tabs, IconTab, tab_style, label + accent drawing by cells) with tests
- [ ] Nest Tabs in PanelHeader, compute accent in header::show, update all panel call sites and header tests
- [ ] Add accent to PaneChrome with accent_span(), fix literals
- [ ] Create chrome/tabs.rs TabStrip (layout, hit, pixel-level swipe quads), nest in BarLayout, update chrome tests
- [ ] Pass frame time to the TUI and keep dirty while tabs swipe; desktop swipe tests
- [ ] Add renderer/tests/tab_swipe.rs (keyboard switch, start/middle/end, interrupted) and fix tests caught mid-swipe
- [ ] Update STYLEGUIDE Panel Headers and desktop chrome, add changelog.d entry
- [ ] cargo fmt, clippy -D warnings, tests for the three crates, file-size check, then git_ship

<!-- end of generated header: edit below -->

## How tabs are drawn today

Panel tabs already share one description, but the drawing is spread across the header code in each front end.

- **Terminal** (`crates/ui/aura-ui-terminal/src/renderer/header/`). Every tabbed panel builds a `PanelHeader`: the agents panel in `renderer/agents/mod.rs`, the chat panel's app bar and member bar in `renderer/chat_panel/mod.rs`, the kernel/records panel in `renderer/record_panel.rs`, and the side panel in `renderer/sandbox.rs`. The tab fields live loose on the header (`layout`, `active`, `hovered`, `icon_tab`, `lead_icons`). `header/draw.rs` draws labels (`draw_tabs`, `draw_icon_tab`), styles them (`tab_style`) and tints the accent frame (`outline_selected_tabs`, `outline_tab`). The REPO filter strip borrows `tab_style`.
- **Desktop** (`crates/surface/aura-desktop/src/chrome/`). A hosted bar is handed over as `PaneChrome` (`app/panes.rs`). `chrome/layout.rs` packs the title and the tab boxes together into `BarLayout.boxes`, with icon tabs in separate fields. `chrome/quads.rs` draws them (`label_box`, `icon_tab_quads`, `tab_box`). The active box's outline turns accent instantly.
- **Not panel tabs, so left as they are:** the BENCH progress strip's closable run chips (`renderer/bench_panel`), the model picker modal's Ready/Sign in toggle, the REPO filter chips, and the window's workspace tab bar (`aura-desktop/src/tab_bar.rs`). None has an accent border to swipe. The report will say so.

## The swipe model, shared by both front ends

A new pure module, `crates/ui/aura-ui-widgets/src/animation/swipe.rs`, is re-exported through `animation` so both front ends reach it as `aura_ui_terminal::animation::...`.

- `TAB_SWIPE: Duration = 150 ms` is the one tunable constant. The easing is ease-out cubic (`1 - (1 - t)^3`). It moves on the first frame after the click and settles softly, which is the usual curve for a direct response to input.
- `AccentSpan { start, end }` places the accent in **tab-index space**: tab `i` spans `i..i+1`, counting every tab left to right (labelled tabs, then lead icon tabs, then the icon tab). `AccentSpan::on(i)` is the resting state. `cover(i) -> Option<(f32, f32)>` gives the lit share of tab `i`, measured from its left edge.
- `TabSwipe { from: AccentSpan, to: usize, started: Instant }` has `rest(index, now)`, `span(now)`, `moving(now)`, `target()`, and `retarget(index, now)`. `retarget` takes `from = span(now)`, so a click during a swipe picks up from where the light is. Retargeting to the current target does nothing.
- The span's two ends move together from `i..i+1` to `j..j+1`. Going right between neighbours, the old tab drains from its far edge toward the new one while the new tab fills from its near edge. The total lit length is always one tab, so there is never a gap and never a moment with both tabs fully lit. A swipe across several tabs lights the ones in between briefly as it passes.
- Everything takes `now` or an elapsed `Duration` as a parameter, so tests are deterministic. Unit tests cover the start, middle and end of a swipe, an interrupted swipe staying continuous, `cover` at tab edges, and never covering two whole tabs.

## Where the swipe state lives (App)

A new module, `crates/ui/aura-ui-terminal/src/app/tab_swipe.rs`, adds a `TabSwipes` field to `App` (`app/mod.rs`). It holds a render counter, this frame's time, an optional injected clock, and one entry per `Pane`: that pane's tab order (`Vec<PaneTab>`), its `TabSwipe`, and the frame it was last drawn.

The swipe is detected when the bar is drawn, so clicks, Alt+digit, Shift+Left/Right and the desktop's `select_pane_tab` all animate through one path without touching any setter:

- `begin_tab_frame()` is called at the top of `renderer::render`. It counts the frame and reads the clock: the injected time if set, otherwise `Instant::now()`.
- `tab_accent(pane, tabs, active) -> Option<AccentSpan>` handles four cases:
  - It snaps to rest when the entry is new, when the tab order changed (the side panel with a channel open, or the chat's member bar against its app bar), or when the pane was not drawn last frame (expanded or hidden panels).
  - It retargets when the active index changed.
  - It returns `None` when there is no active tab.
  - Otherwise it returns `span(now)`.
- `pub fn tabs_swiping(&self) -> bool` tells front ends to keep drawing frames.
- `pub fn set_frame_time(&mut self, now: Option<Instant>)` lets a front end inject its own clock. The desktop uses it in production, and tests use it to pin time.
- `#[doc(hidden)] pub fn settle_tab_swipes(&mut self)` finishes every swipe. Existing tests that render, switch a tab and render again can call it, following the `settle_notification` precedent.
- `cells_move()` in `app/redraw.rs` also returns true while `tabs_swiping()`, so the desktop never retouches quads in place mid-swipe.

## Terminal: the tab component

A new module, `crates/ui/aura-ui-terminal/src/renderer/tabs/`, has three files.

- `mod.rs`:
  - `Tabs<T> { layout: TabLayout<T>, active, hovered, icon_tab: Option<IconTab<T>>, lead_icons: Vec<IconTab<T>> }` and `IconTab<T>`, both moved here from `header/mod.rs`.
  - Helpers: `icons()`, `order()` (every tab, left to right), `resting_accent()`, the `PaneTab` lists for `PaneChrome`, and a small constructor so call sites stay short.
  - `tab_style`, moved here from `header/draw.rs`.
- `draw.rs`:
  - Draws the labels and icon tabs (moved from `header/draw.rs`).
  - Draws the accent from an `AccentSpan`. Every tab is a slot of bar columns, both of its dividers included: labelled cells clipped at the button limit, then icon cells. A tab's lit share `(a, b)` of its `n` columns lights columns `round(a·n)..round(b·n)` on the top and bottom frame rows. Its middle-row dividers light when their column is lit. Shared dividers simply stay lit across both tabs.
  - Exposes the same outline helper to the header's scope button, so a lit `*` still looks like a shown tab.
- `tests.rs`: drawn buffers at the start, middle and end of a swipe, and mid-swipe after an interruption.

The terminal steps **by whole cells**. A cell has one foreground color, and the frame's `─` fills the whole cell. Half-line glyphs (`╴`, `╶`) would leave a half-cell hole in the gray line instead of a two-colored cell. A tab is about 8 to 14 columns, so a 150 ms swipe at the loop's 16 ms frame rate moves one or two columns a frame, which still reads as a smooth drain and fill.

The header changes to match:

- `PanelHeader` replaces its five loose fields with `tabs: Tabs<T>`. `BarParts`, `draw_info_cell` and `chrome()` read through it.
- `header::show` computes `app.tab_accent(pane, &order, active)`, draws with it, puts it on the `PaneChrome`, and calls `app.request_redraw()` while `tabs_swiping()`. That keeps the terminal's loop drawing at its 16 ms frame rate until the swipe ends.
- `render_panel_header` takes the accent as a parameter. Tests pass `tabs.resting_accent()`.
- The call sites in `agents/mod.rs`, `chat_panel/mod.rs` (detail, member and app bars), `record_panel.rs` and `sandbox.rs` build `Tabs` instead of the loose fields. `repo_tab/strip.rs` imports `tab_style` from its new home.
- `header/tests.rs` (490 lines) moves to the nested struct. Tab-specific tests move into `tabs/tests.rs` so the file stays under 500 lines.

## Shared handoff: PaneChrome

`PaneChrome` in `app/panes.rs` gains `pub accent: Option<AccentSpan>`, documented as tab-index space over `tabs ++ lead_icon_tabs ++ icon_tab`. It also gets `accent_span()`, which returns the accent or rests on the active tab when the accent is `None`, so hand-built chromes in tests still light their active tab. The struct literals in desktop tests (`chrome/tests.rs`, `shell/pointer/tests/support.rs`) and any `PaneChrome` comparison in `renderer/tests/channel_member_chat.rs` gain the field.

## Desktop: the tab component

A new module, `crates/surface/aura-desktop/src/chrome/tabs.rs` (with `tabs/tests.rs` if needed), holds `TabStrip`.

- **Contents:** labelled tab boxes (rect, label, tab), lead icon boxes, the icon box, `active`, and the accent span.
- **Layout:** placement moves here from `layout.rs` (`label_boxes`, the icon-tab placement in `Row`), with geometry unchanged.
- **Methods:** `hit(at)`, `rect(tab)` for `spot`, `boxes_in_order()` for index-space lookups, and `quads(...)`, which takes the label drawing and glyph choice from `quads.rs`.
- **Drawing:** each box gets the faint outline and its hover fill as today. The accent then goes over the lit share `(a, b)`: top and bottom strokes from `x + a·w` to `x + b·w`, rounded to whole pixels. The left side lights while the lit range still covers its stroke, and likewise the right. The motion is continuous at pixel level, and the gap between boxes is never lit. The label ink follows the active tab at once, and only the border moves. `tab_box` stays for the scope box.

`BarLayout` in `chrome/mod.rs` becomes `title: Option<TitleBox>` plus `tabs: TabStrip`, so the tab strip is nested in the panel bar. `layout.rs` hit-testing and `Chrome::spot` delegate to the strip. `chrome/tests.rs` assertions move from `bar.boxes` and `bar.icon_tab` to `bar.title` and `bar.tabs.*`.

The shell needs two small changes:

- `shell/refresh.rs` passes the frame's `now` to `tui.set_frame_time(Some(now))` before rendering, so the swipe runs on the desktop's frame clock, which tests already drive through `Stage.now`.
- `shell/mod.rs`'s `frame()` keeps `dirty` true while `tabs_swiping()`, next to `notice_animating()`, so every display frame is drawn until the swipe ends.

## Tests

- **Widgets:** the swipe unit tests in `animation/swipe.rs`.
- **Terminal, unit:** buffer tests in `renderer/tabs/tests.rs`.
- **Terminal, end to end:** a new `renderer/tests/tab_swipe.rs` with a pinned clock. It renders, switches the agents tab with Alt+digit, and renders at `t0`, `t0 + 50 ms` and `t0 + 150 ms`, checking which frame cells carry the accent. A second switch at the midpoint proves the swipe continues from where it is.
- **App:** a test that a pane not drawn last frame, or whose tab order changed, snaps instead of swiping.
- **Desktop:** `TabStrip` quads at the start, middle and end of a swipe (accent stroke x-ranges), plus a shell or pointer test that clicking a panel tab keeps `dirty` set until `TAB_SWIPE` has passed on the stage clock.
- **Existing tests:** any that now catch a swipe mid-flight call `settle_tab_swipes()`, or wait `TAB_SWIPE` on the stage clock.

## Docs, changelog and checks

- **STYLEGUIDE:** in `crates/ui/aura-ui-terminal/STYLEGUIDE.md`, the Panel Headers section names the tab component (terminal `renderer::tabs::Tabs`, desktop `chrome::tabs::TabStrip`) as the only place tabs are drawn. It describes the swipe (drain toward the new tab, fill from the near side, 150 ms ease-out, `TAB_SWIPE`), the terminal's cell steps, and the selectors that are not panel tabs. The desktop chrome paragraph near line 1275 mentions the pixel-level swipe.
- **Branch and changelog:** start a fresh branch with `git_start_task` and write `repos/aura-harness/changelog.d/<branch-last-part>.md` with a Changed entry.
- **Checks,** run from `repos/aura-harness`:
  - `cargo fmt`
  - `cargo clippy -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
  - `cargo test -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop`
  - `bash scripts/check_file_size.sh`

  No dependency changes, so hakari is untouched. Ship with `git_ship`.

## Overlap and risks

RUS226 is on the chat input's "+" button. This change touches only the header-bar functions in `renderer/chat_panel/mod.rs` and one line each in the desktop's `shell/mod.rs` and `refresh.rs`, never the input. If the merge queue reports a conflict, settle the order with RUS226 directly.

Detecting the switch when the bar is drawn means a tab changed by the program (switching agents, say) also swipes when its panel was on screen. That is consistent and harmless. Panels coming back on screen and tab-set changes snap instead.

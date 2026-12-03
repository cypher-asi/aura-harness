---
name: 'Design doc: native wgpu chat panel'
overview: Write and ship a docs-only design doc, `repos/aura-harness/docs/desktop-native-chat.md`, covering how the chat panel is drawn today, what the wgpu panels already provide, the target design, a phased migration behind a switch, and the decisions the user has to make.
created_at: 2026-12-02T06:56:54Z
author: 9eacf3d7d2ef2f663d9d5f5d6d6faa6b1c25064198fe47f088038da295c7f2ac
model: claude/claude-opus-5-5
machine: aura-rus225-9eac
todos:
- id: branch
  content: Start a fresh task branch with git_start_task
  status: pending
- id: doc
  content: Write repos/aura-harness/docs/desktop-native-chat.md (today, wgpu panels, target, phases, risks/decisions)
  status: pending
- id: changelog
  content: Add changelog fragment in repos/aura-harness/changelog.d named after the branch
  status: pending
- id: verify
  content: Confirm only docs/changelog changed (git status/diff --stat)
  status: pending
- id: ship
  content: git_ship the docs-only change and report phases plus open decisions to COO2
  status: pending
---

# Design doc: native wgpu chat panel

Write and ship a docs-only design doc, `repos/aura-harness/docs/desktop-native-chat.md`, covering how the chat panel is drawn today, what the wgpu panels already provide, the target design, a phased migration behind a switch, and the decisions the user has to make.

## Todos

- [ ] Start a fresh task branch with git_start_task
- [ ] Write repos/aura-harness/docs/desktop-native-chat.md (today, wgpu panels, target, phases, risks/decisions)
- [ ] Add changelog fragment in repos/aura-harness/changelog.d named after the branch
- [ ] Confirm only docs/changelog changed (git status/diff --stat)
- [ ] git_ship the docs-only change and report phases plus open decisions to COO2

<!-- end of generated header: edit below -->

## What this task delivers

The user wants the desktop app's main chat panel to get the speed and custom look the side panels have. This task is the plan only: one design doc committed under the harness's `docs/` folder plus a changelog fragment, shipped through the merge queue. No product code changes. RUS224 is editing the side list (project-group gap), which lives in `paint/bands*`, `paint/panels.rs`, `view.rs` and the projects renderer. This task doesn't touch them, and the doc marks them as files the later phases should keep out of while that work is open.

The doc goes in `repos/aura-harness/docs/desktop-native-chat.md`, because the code it describes is in the aura-harness project (`docs/monorepo.md`). The changelog entry is `repos/aura-harness/changelog.d/<branch-last-segment>.md`, one short "Added" note about the design doc.

## What the research found (the doc's facts)

**The desktop is still a grid renderer at heart.** `aura-desktop` (winit + wgpu 27 + cosmic-text) runs one `aura_ui_terminal::App` per tab. Each frame it calls `aura_ui_terminal::render` into a ratatui `Buffer` backend (`grid.rs`, `shell/refresh.rs::render_front`). Then `paint::Painter` turns cells into quads in a `Scene`, which the GPU draws in one call (or `raster.rs` on the CPU). `RowCache` keeps the quads of each row piece.

**The "native" panels are a hybrid built on host switches.** Each switch is an `App::set_host_*` flag. The terminal UI leaves cells blank (marked `skip`) and hands the front end a view to draw:
- `set_host_chrome` passes title bars as `PaneChrome`, drawn by `chrome/`.
- `set_host_panels` passes side lists and docs (HOST, POLICIES, INFO) as `PaneView`/`ListView`/`DocView` (`aura-ui-terminal/src/view.rs`). The desktop still lays them out with `PaneView::draw` into a ratatui buffer. Then `paint/panels.rs` and `paint/bands.rs` stretch the rows to a taller pitch and set content runs in Inter. Pointer and wheel go through `App::panel_target_at` and `App::panel_wheel`. Turning it off: `AURA_DESKTOP_NATIVE_PANELS=0`.
- `set_host_canvas` passes the GRAPH flow (`FlowState`), drawn fully natively by `canvas/` with pixel pan and zoom. It is clipped to `App::flow_canvas_clip`, so menus stay on top.
- `set_host_rings` passes the context ring and card (`context.rs`). Fold chevrons (`paint/fold.rs`) and the notice border (`paint/notice.rs`) are animated natively.

**The chat panel today.** The conversation is formatted by `renderer/chat_lines/` into `ratatui::Line`s, one `BlockLines` per block, cached in `ChatLineCache` by block id and revision. The cache also holds the header line, toggles, image, copy and link hits, which lines are prose, and incremental streaming (`stream/`, `stream/code.rs`). `renderer/chat_panel/rows.rs` picks the visible rows. In the desktop, prose is wrapped with a `ProseMeasure` (Inter widths in cell units) and packed back into cells (`chat_panel/prose.rs::pack_prose`). Those rows are published as `ProseRow`s, and the desktop sets them in Inter over the grid (`paint/brush/prose.rs`).

The other parts of the chat panel work like this:
- **Header line:** `@ name · 3m ago` in `theme.colors.secondary` (`chat_lines/header.rs`), redrawn when its time text changes (`time_due`).
- **Markdown:** `renderer/markdown*`. Code blocks with syntax highlighting go through `components::syntax`, and long code is highlighted off-thread.
- **Tool steps and groups:** `renderer/activity/`. Diffs, shell runs and the boot console are fixed-width text.
- **Live tail:** the working line.
- **User band:** `user_band.rs`.
- **Scrolling:** whole rows in the App. The desktop's `shell/glide.rs` slides the body by up to one row in pixels (`Slide`, `App::chat_scroll`, `App::chat_row_below`).
- **Selection and copy:** `app/selection.rs` works on screen cells (`take_copy_text(buffer)`).
- **Links and copy buttons:** hits in cell columns (`app/chat_links.rs`, `chat_hits.rs`).
- **Input box:** `renderer/input/`. Editing logic is in `app/line_edit.rs`, and keys reach it as crossterm events (`shell/keys.rs`).
- **IME:** none (only `Ime::Commit` is noticed, in pacing).
- **Images:** shown through the kitty protocol in the terminal. The desktop doesn't draw real thumbnails.

**What the two front ends share:** the whole `App`, the message model (`aura-ui-widgets::components::Message`), the markdown and activity formatters, the line cache, and all chat behavior (follow tail, jumps, toggles, link safety rules).

## The doc's target design

The recommendation is one shared chat model with two front ends. The terminal keeps its own line renderer. A new ratatui-free view model, `ChatDoc`, is published the way `PaneView` is. It holds blocks keyed by id and revision, and each block is a list of elements:
- **Rich elements:** Header, Paragraph of styled inline spans (strong, emphasis, inline code, link, agent code), Heading, List and Quote with marker and depth, CodeBlock (language, highlighted token spans, copy text), Table, Rule, Image, Notice or Error, and the turn's meta footer.
- **Fixed-width escape hatch:** `Mono(lines)` for tool steps, groups, diffs, shell runs and the boot console, mirroring `ListRow::Lines`. These can stay as they look today until a later phase redraws them.

The model is built in `aura-ui-terminal` (new `view/chat/`), from the same parsers the line renderer uses (`parse_content_segments`, the inline markdown parser, the activity summaries). So both front ends read one source, but the terminal's wrapping code stays untouched.

`App::set_host_chat(true)` makes the renderer leave the conversation body blank and skipped, while still drawing overlays (menus, modals, notices) on top. The clip is like `flow_canvas_clip`. The App publishes `App::chat_view()`: the doc, hover state, body and input rects, and the scroll anchor. It takes back what the front end reports: the visible block range, and actions (open link, copy code, toggle group, open image, scroll requests from keys).

On the desktop, a new `src/chat/` module has these parts:
- `layout`: rich text wrapped by cosmic-text in real pixels, no cell packing, cached per block by (id, revision, width, font size, theme).
- `index`: a prefix sum of block heights, for virtualization.
- `paint`: quads into `Layers`, clipped to the body.
- `scroll`: pixel scroll anchored to a block and an offset, follow-tail, and the eased wheel and touchpad from glide's constants.
- `hits`: pointer hits.
- `select`: selection over text positions, copying from the model, so code copies raw.
- Later, `input`: a native input box drawn from the App's input state, with IME preedit and commit.

`AURA_DESKTOP_NATIVE_CHAT` switches it on. It stays off by default until parity, then on with `=0` as the way out for a release, then the prose-packing path (`ProseRow`, `pack_prose`, `Slide` for the chat) is removed.

## The phases the doc lists

| # | Phase | Main files | Size |
|---|---|---|---|
| 1 | `ChatDoc` model and builder, terminal unchanged | `aura-ui-terminal/src/view/chat/`, reads `renderer/chat_lines`, `renderer/markdown` | M |
| 2 | Host switch and handover (`set_host_chat`, `chat_view`, blank body, overlay clip, action APIs) | `renderer/chat_panel/*`, `app/chat_view.rs`, `app/mouse.rs`, new `app/host_chat.rs` | M |
| 3 | Rich-text layout engine (multi-span shaping, wrap, measure) | `aura-desktop/src/text/mod.rs`, new `src/chat/layout` | M-L |
| 4 | Native read-only painter, virtualized, behind the switch | new `src/chat/paint`, `paint/mod.rs` (`View`), `shell/refresh.rs`, snapshots | L |
| 5 | Pixel scrolling, scrollbar, lines-below hint, jumps, follow-tail | new `src/chat/scroll`, `shell/glide.rs`, `shell/pointer/mod.rs`, `shell/bench/scroll.rs` | M |
| 6 | Hover, links, copy buttons, toggles with the fold animation, real image thumbnails | `src/chat/hits`, `shell/pointer/*`, `scene.rs` and atlas for images | M |
| 7 | Native selection and copy | `src/chat/select`, `shell/pointer/*`, `shell/keys.rs` | M |
| 8 | Streaming tail performance and spinner retouch | `src/chat/layout`, `paint/motion.rs`, bench | S-M |
| 9 | Native input box and IME | `src/chat/input`, `shell/keys.rs`, `shell/window/mod.rs`, `renderer/input/*` | M-L |
| 10 | Cutover: default on, then remove prose packing | `paint/brush/prose.rs`, `chat_panel/prose.rs`, `app/prose.rs`, `app/smooth.rs` | S then M |
| 11 | Optional: terminal lowers from `ChatDoc` (single source) | `renderer/chat_lines/*`, `renderer/markdown*` | L |

The doc also lists which phases share files and must not run in parallel:
- 1 and 11 share the formatters.
- 2 and 9 share the chat panel renderer.
- 4, 5 and 6 share `shell/refresh.rs` and `paint/mod.rs`.
- 5, 6 and 7 share `shell/pointer/*`.
- 7 and 9 share `shell/keys.rs`.
- 3 and 8 share layout.

What can run in parallel: 1 with 3, and 9's IME groundwork with 4-6. Each phase gets tests in the doc: builder unit tests on markdown fixtures, App tests for the host switch, CPU-raster snapshots in `shell/snapshot/` (with the GPU check under `AURA_DESKTOP_GPU=1`), pointer tests, bench timings, and selection round-trips.

## Risks and decisions the doc puts to the user

**Risks:**
- Two layouts of one chat can disagree (row counts, jumps, the lines-below count). That's why scroll is anchored to blocks, not rows.
- Long chats: total height needs every block measured. Plan for cached layouts plus estimates that are corrected in place, without moving what's on screen.
- Atlas pressure from more faces and sizes.
- Scope creep into GRAPH, LOG and BENCH, which stay on the grid.
- Both front ends must keep the link safety rules.
- The cost of running two paths until cutover.

**Decisions:**
- Whether `ChatDoc` lives in `aura-ui-terminal` (the default here) or moves to `aura-ui`.
- Whether tool steps, diffs and shell output stay fixed-width.
- Proportional or mono text in the input box.
- Whether real image thumbnails are in scope.
- Selection semantics (copy as plain text or markdown; whether one selection can cross blocks).
- Performance targets. The proposed default: 60 fps scroll with frame p99 at most 8 ms on a 2,000-message chat, a streaming chunk to frame within 16 ms, and no full re-layout per chunk.
- The cutover bar and whether the terminal later shares the model (phase 11).

## Shipping

Start a fresh branch with `git_start_task`, write the doc and the fragment, check that no `.rs` file changed (`git status`), then `git_ship`. GitHub Actions is billing-locked, so don't wait on PR checks. Report the phase list and the open decisions to COO2.

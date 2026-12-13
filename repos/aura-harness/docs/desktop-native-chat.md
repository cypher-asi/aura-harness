# The chat panel, drawn natively on the desktop

Status: approved and built; phase 11 is deferred and the grid's chat
is gone (decision 25). The user asked for this migration; where
this doc left a choice open, the recommended option was taken (section
6 records each decision), and section 7 records which phases have
landed. This doc says how the desktop app's main chat panel is drawn
today, what the wgpu side panels already give us, the design for a chat
panel the desktop draws itself, and the steps to get there.

Paths are relative to `repos/aura-harness/crates/`. `desktop/` is
`surface/aura-desktop/src/`, `terminal/` is `ui/aura-ui-terminal/src/`.

## 1. How the chat panel works today

### One renderer, two screens

The desktop app (`aura-desktop`: winit, wgpu 27, cosmic-text) has no UI
of its own for the chat. Each window tab holds its own
`aura_ui_terminal::App`, the same state machine the terminal runs. Every
frame, `desktop/shell/refresh.rs::render_front` calls
`aura_ui_terminal::render` into a ratatui backend that only keeps a cell
grid (`desktop/grid.rs`). `desktop/paint/` then turns the grid's cells
into quads (`desktop/scene.rs`), one shaped run per stretch of
same-styled text, and the GPU draws them in one call
(`desktop/gpu/`), or the CPU does (`desktop/raster.rs`). `RowCache`
keeps each row piece's quads by what it holds, so a row that scrolled is
the same quads lower down.

So the chat is a grid of Geist Mono cells, 0.6 em by 1.3 em
(`desktop/theme.rs`), with one exception, prose, described below.

### How each part of the chat flows

| Part | Where it is made | How the desktop shows it |
|---|---|---|
| Messages | `terminal/renderer/chat_lines/`: one `BlockLines` per block (a message, or a run of agent steps), a list of `ratatui::Line`s, kept in `ChatLineCache` by block id and revision | grid cells |
| Prose (what the user and agents write) | wrapped with `ProseMeasure`, the desktop's Inter widths in cell units (`desktop/text/mod.rs::prose_cells`), then packed back into the cells it covers (`terminal/renderer/chat_panel/prose.rs::pack_prose`) and published as `ProseRow`s (`terminal/app/prose.rs`) | set again in Inter over the grid (`desktop/paint/brush/prose.rs`); list markers, quote bars and inline code stay on the cells |
| Streaming replies | `chat_lines/stream/`: what comes before the last safe break is laid out once and kept; only the open paragraph or table is laid out again; an open code block highlights a line once (`stream/code.rs`) | grid cells, redrawn per frame of change |
| Tool calls and groups | `terminal/renderer/activity/`: a one-line header or the full detail, steps grouped under a summary line, a running step's spinner and clock | grid cells; the spinner and shimmer are retouched in place (`desktop/paint/motion.rs`) |
| Markdown and code blocks | `terminal/renderer/markdown*` (inline styles, tables, links, fields) and `segments.rs`; code highlighted by `components::syntax`, long code on other threads | grid cells, monospace |
| Diffs, shell runs, boot console | `renderer/diff.rs`, `command.rs`, `boot/` | grid cells |
| Header line | `chat_lines/header.rs`: the author and the clock time over each group of one author's messages, the name in `text` and the time in `secondary`, redrawn alone when the time reads differently (`ChatView::time_due`); an avatar box in the gutter (`chat_panel/avatars.rs`, decision 27) | grid cells |
| Working line | `chat_panel/live_tail.rs`: `⬢ Thinking… 12s` under the conversation | grid cells, the light sweep retouched in place |
| User's messages | the same row as every author's since decision 27; `chat_panel/user_band.rs` painted a band behind them before | grid cells |
| Input box | `terminal/renderer/input/`; editing in `app/line_edit.rs`, history, slash and mention menus, pasted images as chips | grid cells; keys arrive as crossterm events made from winit keys (`desktop/shell/keys.rs`) |
| Scrolling | the App scrolls by whole rows (`app/scroll.rs`) | `desktop/shell/glide.rs` slides the body up to one row in pixels between them (`App::chat_scroll`, `App::chat_row_below`, `paint::Slide`) |
| Scrollbar, lines below | `renderer/chrome.rs`, `chat_panel/below.rs` | grid cells |
| Selection and copy | `app/selection.rs`: a drag over screen cells, rows kept by content row; copy reads the cells (`App::take_copy_text(buffer)`) | the pointer is turned into crossterm mouse events cell by cell (`desktop/shell/pointer/mod.rs`) |
| Links, copy buttons, toggles | hits in cell columns: `app/chat_links.rs` (only web and mail links open), `app/chat_hits.rs` | the same mouse events |
| Images | kitty graphics in a terminal that has them (`aura-ui-widgets/src/graphics`) | not drawn as pixels; no thumbnails |
| Attachments (today: images only) | a pasted image puts an `[image N]` chip in the input text (`app/images/`, `renderer/input/spans.rs`); its thumbnail waits in a strip over the bottom of the chat (`renderer/images.rs`, `ChatView::pending_image_areas`); a sent message keeps its images (`Message::images`) and shows them under its text | the chip as styled cells; thumbnails as above |
| Attachments (being built now) | a `+` button at the far left of the input opens a picker for images and files; picked files show as chips before sending, and as attachments on the sent message | lands in the terminal UI, so on the desktop it shows in cells like the rest of the input until phase 9 |
| IME | none | winit `Ime::Commit` is only noticed by the frame pacing; there is no preedit |

### What the terminal and the desktop share

Everything except the last step from cells to pixels: the `App`, the
message model (`aura_ui_widgets::components::Message`, with its id and
revision), the markdown, activity and syntax formatters, the line cache,
and all behavior (following the tail, jumps from HISTORY, open and
closed groups, link safety, approvals). The desktop adds only fonts,
the prose face, pixel sliding and pointer translation.

This is why the chat looks like a terminal on the desktop: wrapping,
indentation, code blocks, headers and the input are all decided in
cells, and prose is squeezed into the cells its Inter width rounds to.

## 2. How the wgpu panels are built

The desktop's "native" parts are switches on the `App`
(`App::set_host_*`). With one on, the terminal UI still lays out the
screen, leaves the hosted cells blank (marked `skip`) and hands the
front end a description of what it would have drawn:

| Switch | What is handed over | How the desktop draws it |
|---|---|---|
| `set_host_chrome` | title bars as `PaneChrome` | `desktop/chrome/`: boxes, tabs, expand and close, dividers you drag |
| `set_host_panels` | side lists and documents as `PaneView` (`terminal/view.rs`: `ListView`, `ListRow`, `ListItem`, `DocView`) | `PaneView::draw` still lays the rows out in a ratatui buffer; `desktop/paint/panels.rs` and `paint/bands.rs` paint those rows at the taller list pitch and set item text in Inter. Clicks and the wheel go back through `App::panel_target_at` and `App::panel_wheel`. `AURA_DESKTOP_NATIVE_PANELS=0` turns it off |
| `set_host_canvas` | the GRAPH tab's `FlowState` | `desktop/canvas/`: fully native cards and wires, pan and zoom by the pixel, clipped to `App::flow_canvas_clip` so menus stay on top |
| `set_host_rings` | the context indicator | `desktop/context.rs`: the ring; its card stays the terminal UI's popup, the CONTEXT panel's lines, painted with the other popups |

Native animation sits on top: chevrons turning and lists opening
(`paint/fold.rs`, `shell/pointer/turn.rs`), the notice border gliding
(`paint/notice.rs`), status lines sliding (`TextSlide`).

What the chat panel can reuse as it is:

- **Display list and GPU path.** `Scene`, `Quad` (solid, mask, image
  fills, rounded corners), `Layers`, one instanced draw, the CPU
  rasterizer for tests and machines without a GPU, presenting from its own
  thread (`shell/present.rs`), frame pacing (`shell/pacing.rs`,
  `shell/window/pacing.rs`).
- **Text.** `TextSystem`: cosmic-text shaping into an LRU of runs, a
  glyph atlas per size and sub-pixel position, the two families
  (`Family::Mono`, `Family::Sans`), bold and italic, `Label` for one line,
  `Measurer` for threads that only measure.
- **Theme.** The terminal `Theme` mapped to pixel colors (`grid::Palette`,
  `canvas::Colors`), font size and families from `AURA_DESKTOP_*`.
- **Event model.** `Shell` is told things (keys, pointer, wheel, commands,
  time), says whether it is dirty and when it next needs waking, and
  leaves window-only work as `Effect`s (copy, open a link, start an
  editor). Wheel easing constants and touchpad gain are in `glide.rs`.
- **Tests.** Whole screens drawn offscreen by the CPU rasterizer
  (`shell/snapshot/`, PNGs with `AURA_DESKTOP_SNAPSHOTS`, the GPU checked
  against them with `AURA_DESKTOP_GPU=1`), and timings in `shell/bench/`
  (`scroll.rs` already scrolls a long chat with a swarm streaming).

What does not exist yet and the chat needs:

- **Rich text layout.** `TextSystem` shapes one line in one face. The
  chat needs a paragraph of mixed spans (regular, bold, italic, inline
  code, links, agent codes) wrapped to a width in pixels, with the
  break positions and the glyph positions kept for hits and selection.
- **A layout model for the chat.** The panels still arrive laid out in
  cells. The chat needs a description with no cells in it.
- **Virtualizing a long scrollback.** The App lays out every block in
  cells and draws only the rows on screen. The desktop has no index of
  block heights in pixels.
- **Text selection by glyph**, with copy from the model rather than
  from cells.
- **IME**: preedit drawing, `Window::set_ime_allowed`, and the cursor
  area for the candidate window.
- **Code block styling**: a filled box with rounded corners, the
  language label and the copy button, highlighted spans as colored runs.
- **Images**: the atlas only holds glyphs and shapes; thumbnails need
  their own texture region or a second texture, decoded and scaled off
  the window thread.
- **A file picker.** The window has no dialogs. The `+` button needs a
  system picker opened as an `Effect`, off the window thread (it blocks
  until the user picks), with the chosen paths handed back to the App.
  Dropping files on the window already reaches the shell
  (`shell/pointer/mod.rs::path_dropped`).

## 3. Target design

### One model, two front ends

The terminal keeps its own chat renderer. Both front ends read one
model of the chat, so behavior stays in one place:

```mermaid
flowchart LR
    M[Message list in App] --> P[markdown + activity parsers]
    P --> L[ChatLineCache: ratatui Lines]
    P --> D[ChatDoc: blocks of elements]
    L --> T[terminal: cells]
    L --> G[desktop with the switch off: cells + prose rows]
    D --> W[desktop chat module: pixels]
```

**`ChatDoc`**, new in `terminal/view/chat/`, beside `PaneView`, with no
ratatui in it. It is a list of blocks, each keyed by its id and
revision like `BlockLines`, and each a list of elements:

- `Header { sender, at }`: the `@ name · time` line, its time text left
  to the front end so it can tick on its own.
- `Paragraph(Vec<Span>)`: spans of text with a style (strong, emphasis,
  inline code, link with its index, agent code with its link).
- `Heading { level, spans }`, `List { marker, depth, spans }`,
  `Quote { depth, spans }`, `Rule`.
- `Code { language, lines of highlighted spans, copy text }`.
- `Table { header, rows, alignments }`.
- `Attachments(Vec<Attachment>)`: what a sent message carries, after its
  text. An attachment is an image (its id, pixel size and name) or a
  file (name, size, type), with its index in the message so a click can
  open it. Today's `Message::images` becomes the image case.
- `Notice`, `Error`, `Meta` (the turn's model, tokens and cost line,
  one `Space` under the block's last content, as the terminal leaves a
  blank row over its footer).
- `Mono(Vec<Line>)`, the escape hatch: rows already laid out in cells,
  as `ListRow::Lines` is for QUEUE. Tool steps and groups, diffs, shell
  runs and the boot console start here and look exactly as they do now.

The builder uses the parsers the line renderer already uses
(`parse_content_segments`, the inline markdown parser, the activity
summaries and `StepTally`), and keeps a block's elements until its
revision moves. A live block's revision also covers the rows it was
laid out in (`layout.rs`, `revision_of`), since a running boot
console's or step's clocks move with no message changing. A streaming
reply rebuilds only its open tail, as `stream/` does for lines. The
terminal's wrapping code is not touched.

**The host switch.** `App::set_host_chat(true)` makes the chat panel
leave the conversation body blank and skipped, and publish:

- `App::chat_view()`: the `ChatDoc`, the body and input rectangles, the
  scroll anchor (a block id and pixel offset, not a row), hover and
  open/closed groups;
- a clip like `flow_canvas_clip`, so menus, modals, notices and the
  mention menu are still drawn over the chat from the grid.

It takes back what the front end reports: the blocks on screen (for
"lines below", jumps and image loading), and actions: open link N of
block B (still through `chat_links`' safety rules), copy code block K,
toggle a group, open attachment K of block B, and the scroll requests
the page keys make. Keys, slash commands and everything outside the body
are unchanged.

**The input, attachments included.** The input box stays the terminal
UI's, in cells, until phase 9, so the `+` button, the picker and the
chips being built now work on the desktop from the day they land. From
phase 9 the App also publishes an `InputView` (`App::input_view()`):
the text and cursor, the `+` button, one chip per pending attachment
(kind, name, thumbnail id, upload state, its remove button) and the
stop button. The desktop draws it and sends back: open the picker,
remove chip K, open chip K's preview, and the files the picker or a
drop gave it (`App::attach_paths`). The App keeps the rules it has for
images (size and count limits, what a chip deletes) and applies them to
files the same way, so both front ends accept the same attachments.

The picker itself: the App asks for one the way it asks for an editor
(`take_*_request`); the terminal opens its own, the desktop opens the
system's from a thread and hands the paths back. Opening a sent
attachment goes through the App too, which opens images in its viewer
and files only by the same safe rules as links.

**The desktop chat module**, new in `desktop/chat/`:

| Part | Does |
|---|---|
| `layout` | wraps a block's elements to the body width with cosmic-text, in pixels; caches each block's layout by (id, revision, width, font size, theme) |
| `index` | heights of all blocks as a prefix sum, so the blocks on screen are found by a search; blocks not yet laid out use an estimate, corrected without moving what is on screen |
| `paint` | quads for the blocks on screen into `Layers`, clipped to the body; code boxes, the user band, quote bars, table rules |
| `scroll` | pixel scroll anchored to a block, following the tail while at the bottom, wheel and touchpad eased with `glide`'s constants |
| `hits` | the pointer on a link, copy button, toggle, attachment or header; a copy button drawn in a block's rows (`ChatBlock::copies`, a boot console's header) is its own spot and takes the click before the row's fold |
| `select` | selection between two text positions (block, element, byte), drawn as rectangles, copied from the model |
| `attach` | attachments as one look in messages and in the input: an image as a thumbnail of its own shape with a 1 px border and no fill, a file as a card with an icon, name and size; thumbnails decoded off the window thread into a second texture, kept by id and size |
| `input` (later) | the input box drawn from `InputView`: the `+` button at its left, the chips row, the text with an IME preedit, the stop button |

`Mono` elements are painted with the grid painter's own brush, cell by
cell, at the chat's left edge, so tool output keeps its columns.

The window always draws the chat this way. During the cutover a switch
let the grid's chat stand in for one release; it is gone (decision 25).

### What happens to the terminal UI

Nothing in what it shows. It keeps `ChatLineCache` and its cells. It
gains the `ChatDoc` builder, which only runs while a front end hosts the
chat. Phase 11 (optional) would later make the terminal's lines come
from `ChatDoc` too, so the two never disagree; it is not needed for the
desktop.

## 4. Phases

Each phase lands on main alone. Until phase 10, everything new was
behind a switch or unused, and the grid's chat kept working; the switch
and the grid's chat went after the cutover (decision 25).

| # | Phase | Main files | Tests | Size |
|---|---|---|---|---|
| 1 | `ChatDoc` model and its builder, `Attachments` included. Nothing calls it from the renderer yet | new `terminal/view/chat/`; reads `renderer/chat_lines/`, `renderer/markdown*`, `renderer/activity/` and the message's attachments | unit tests on markdown and activity fixtures: paragraphs, lists, tables, code, links, agent codes, headers, a message with images and files; a streaming reply rebuilt chunk by chunk equals one built whole | M |
| 2 | Host switch and handover: `set_host_chat`, `chat_view`, blank body, overlay clip, actions back, anchor scroll | `renderer/chat_panel/*`, `app/chat_view.rs`, `app/mouse.rs`, `app/scroll.rs`, new `app/host_chat.rs` | App tests: switch off draws as today (existing snapshots unchanged); switch on leaves the body blank, keeps menus over it, publishes the doc; actions open only safe links | M |
| 3 | Rich text layout: spans in several faces wrapped in pixels, break and glyph positions kept | `desktop/text/mod.rs`, new `desktop/chat/layout` | widths, wrap points, glyph positions, cache hits; measuring off the window thread | M-L |
| 4 | Native read-only chat behind the switch: virtualized painting of all elements, `Mono` through the grid brush, header in secondary color, user band, code boxes, attachments on sent messages (file cards; images as sized placeholders until 6) | new `desktop/chat/{index,paint,attach}`, `desktop/paint/mod.rs` (`View`), `desktop/shell/refresh.rs`, `shell/snapshot/` | CPU-raster snapshots of the chat screens with the switch on (GPU check with `AURA_DESKTOP_GPU=1`), one with a message carrying images and files; a 2,000-message chat paints only what is on screen | L |
| 5 | Scrolling: pixel scroll, scrollbar, lines below, follow the tail, HISTORY jumps and their flash, page keys | new `desktop/chat/scroll`, `shell/glide.rs`, `shell/pointer/mod.rs`, `shell/bench/scroll.rs` | jumps land on the block; a streaming reply keeps the view still unless at the bottom; bench scroll timings with a swarm streaming | M |
| 6 | Pointer: hover, links, copy buttons, group toggles with the fold animation; real thumbnails for sent images, and a click on an attachment opens it | `desktop/chat/{hits,attach}`, `shell/pointer/*`, `scene.rs` and `text/atlas.rs` or a second texture (images) | pointer tests for every hit kind, attachments included; image snapshots; thumbnails decoded off the window thread and kept within a memory cap | M |
| 7 | Selection and copy: drag, double and triple click, select while scrolling, copy as the model's text | `desktop/chat/select`, `shell/pointer/*`, `shell/keys.rs` | round trips: select over prose, code, a mix and across blocks, and compare the copied text | M |
| 8 | Streaming speed: lay out only the open tail of a reply, retouch the spinner and working line without a full repaint | `desktop/chat/layout`, `paint/motion.rs`, `shell/bench/` | a streamed 2,000-line block lays out each line once; bench chunk-to-frame time | S-M |
| 9 | Native input box and IME: `InputView`, drawing the `+` button, the chips row (thumbnail or file icon, name, remove, upload state), text, cursor, wrap and stop button; the system file picker as an `Effect` on its own thread; files dropped on the input attach; preedit and candidate position | new `desktop/chat/input`, `desktop/chat/attach`, `shell/keys.rs`, `shell/window/mod.rs`, `shell/pointer/mod.rs` (drops), `terminal/renderer/input/*`, the App's attachment state | key and IME tests (preedit shown, commit typed once); `+` asks for a picker and the paths it returns become chips; remove drops the attachment; the limits the terminal applies hold; input snapshots with chips | L |
| 10 | Cutover: on by default for one release, then the grid's chat and its switch removed (decision 25; `ProseRow`, `pack_prose` and the `Slide` stay for other screens) | `chat/mod.rs`, `tab.rs`, `shell/mod.rs`, the desktop's tests | the whole desktop suite with the chat hosted | S, then M |
| 11 | Optional: the terminal's lines come from `ChatDoc` | `renderer/chat_lines/*`, `renderer/markdown*` | the terminal's existing chat tests unchanged | L |

### Phases that touch the same files

Don't run these at the same time:

- **1 and 11**: the chat formatters.
- **2 and 9**: the chat panel renderer (`renderer/chat_panel/`, input).
- **4, 5 and 6**: `shell/refresh.rs`, `paint/mod.rs`, the chat painter.
- **5, 6 and 7**: `shell/pointer/*`.
- **7 and 9**: `shell/keys.rs`.
- **3 and 8**: `desktop/chat/layout`, `text/mod.rs`.
- **4, 6 and 9**: `desktop/chat/attach`, the one look attachments share
  in messages and in the input.

The file uploads work being built now (the `+` button, the picker, the
chips, attachments on sent messages) touches the input renderer
(`renderer/input/*`), the App's input and image state (`app/images/`,
`app/input_state.rs`), the thumbnail strip (`renderer/images.rs`) and
the message model (`Message::images`). So:

- **Phases 1, 2 and 9 wait for uploads to land.** Phase 1 builds
  `Attachments` from the message model the uploads work settles; 2 and
  9 edit the same chat panel and input files.
- **Phases 3 to 8 can run beside it**: they are on the desktop side and
  read the App only through `ChatDoc`.
- The uploads work needs nothing from this plan. It is drawn in cells
  and shows on the desktop as it does in the terminal.

These can run side by side: **1 with 3**, and the IME groundwork of 9
(window and key plumbing, no drawing) with 4 to 6.

Order: 3 first (and 1 beside it once uploads have landed), then 2, 4,
5, 6, 7, 8, 9, 10, and 11 if wanted.

None of the phases touch the side list's files (`paint/bands*`,
`paint/panels.rs`, `terminal/view.rs` and its `view/` list rows,
`renderer/agents/projects.rs`). Phase 1 adds `view/chat/` beside them,
so it should wait for open side-list work there to land first.

## 5. Risks

- **Two layouts of one chat can disagree.** The App counts rows; the
  desktop counts pixels. Jumps, "lines below" and the scrollbar must not
  depend on rows while the chat is hosted, which is why the scroll is
  anchored to a block and an offset.
- **Long chats.** A true total height needs every block measured. The
  plan is cached layouts plus estimates corrected in place; the
  scrollbar may move a little as blocks above the view are measured.
- **The glyph atlas fills faster** with more faces and sizes (headings,
  bold, italic, mono and sans). It may need a second page or a larger
  limit (`Atlas::set_limit`).
- **Scope creep.** GRAPH, LOG, BENCH, the TERMINAL tab and detail views
  (files, records, plans) over the chat stay on the grid. They are their
  own work.
- **Link safety.** The native chat opens links only through the App, so
  `chat_links`' rule (web and mail only) holds on both front ends.
- **Two paths cost upkeep** until the cutover: every chat change before
  phase 10 lands in the line renderer and must show in `ChatDoc` too.
  The builder sharing the parsers keeps that small.
- **Accessibility and fonts.** Inter and Geist Mono stay the defaults;
  right-to-left text and complex scripts come from cosmic-text but were
  never tested in the chat.
- **Attachments are still being designed.** The uploads work sets the
  model `ChatDoc` and `InputView` read (what a file attachment holds, how
  upload progress and failures show). Building phase 1 before it lands
  means building the attachment part twice.
- **Big images and many of them.** A chat can hold hundreds of
  thumbnails. They are decoded and scaled off the window thread, only
  for blocks near the screen, into a texture with a fixed budget; a
  thumbnail not ready yet shows as a placeholder of its final size, so
  nothing jumps when it arrives.
- **The picker blocks.** A system file dialog holds its thread until the
  user picks, so it can never run on the window's thread. A picker crate
  is a new dependency (`rfd` is the usual one); the uploads work may
  already choose one, and the desktop should use the same.
- **Opening attached files.** Opening a file someone else attached could
  run it. The App opens images in its own viewer and treats files as it
  treats links, never running them.

## 6. Decisions

The user approved the migration. Each choice below is the option this
doc proposed; where it proposed none, the safe default was taken and
the reason is given.

1. **Where `ChatDoc` lives:** in `aura-ui-terminal` beside `PaneView`,
   in `terminal/view/chat/` (proposed: least churn).
2. **Tool steps, diffs and shell output:** fixed-width in the native
   chat, as `Mono` elements (proposed).
3. **Input box face:** proportional, like the prose (no proposal). The
   native input then reads like the messages above it; the terminal
   keeps its monospace input.
4. **Image thumbnails:** in scope for phase 6 (proposed).
5. **Copy:** plain text, and one selection may span several messages
   (proposed).
6. **Speed targets:** scroll at 60 fps with frame p99 at most 8 ms on a
   2,000-message chat; a streamed chunk on screen within 16 ms; no full
   re-layout per chunk (proposed).
7. **Cutover:** on by default only after phase 9 (input and IME), so the
   default never loses the input box; the grid's chat stayed as the way
   back for one release (no proposal), then went (decision 25).
8. **Phase 11:** deferred, not built now (no proposal).
9. **Attachments on the desktop:** clicking a sent image opens it in the
   app's viewer; clicking a sent file shows it in the system's file
   manager and never runs it; dropping files anywhere on the chat panel
   attaches them; chips show their upload state, pending, sent or
   failed (proposed).
10. **File picker:** `rfd` with its xdg-portal backend (approved by the
    user, ashpd and zbus included), opened as `Effect::PickFiles` on a
    thread of its own the way `Effect::Edit` starts an editor. The
    terminal keeps its path prompt (`App::ask_attach_path`). Built
    ahead of phases 5 to 8, as it needs nothing from them: the desktop's
    `+`, Alt+A and `/attach` now open the picker
    (`shell/window/picker.rs`), and the files picked attach through
    `App::attach_paths`. The chip upload state and the hover on the
    remove buttons came next (decision 13). The picker first called
    rfd's blocking dialog on a plain thread, and zbus (built with tokio
    as its only runtime) panicked there for want of one, so the `+` did
    nothing: it now awaits rfd's async dialog on a one-worker tokio
    runtime of the picker's own, kept for the process since ashpd keeps
    its D-Bus connection, and the task reading it, for good. A picker
    that fails or panics comes back as `Err` and the input asks for a
    path (`App::attach_picker_failed`). The `+` is Carbon's `add`
    (`Icon::Add`) and takes two cells, its icon's and the one it spills
    into, so both light and click.
11. **Attachment ids:** an attachment is keyed by `(upload_id, name)`;
    an image's pixel size is not in the model. The desktop reads it
    from the encoded header when it lays the block out
    (`Thumbs::dimensions`, kept by key), so the thumbnail's box has the
    image's own shape from the first frame and the block does not move
    when the decoded pixels land off the window thread. `ChatDoc`'s `Attachments` comes from
    `MessageData.attachments` (`AttachmentView`), never from the caption
    strings of `Message::files()`. `AttachmentView` keeps its
    `upload_id`, and `Message::attachments()` holds the views a message
    was sent with or reloaded with.
12. **How the model is built (phase 1).** The types are in
    `terminal/view/chat/`; the builder is in
    `terminal/renderer/chat_lines/doc/` and the markdown part in
    `terminal/renderer/markdown/doc.rs`, so it reuses the line
    renderer's private parsers instead of copying them. It reads the
    blocks the line cache laid out (`ChatLineCache::chat_doc`), so a
    block's id, revision, header and footer are the terminal's, and a
    `Mono` element is the block's rows exactly as the terminal laid them
    out. The model holds no cells; span colors stay the theme's ratatui
    `Color`s, which the desktop already maps. One element was added to
    the list in section 3, `Space`: the height of a blank line where the
    terminal leaves a blank row, so both front ends part blocks alike.
13. **Upload state (phase 9, built first).** `AttachmentView::state`
    (`UploadState`: pending, stored, failed with why) is never saved, so
    a message read back from history is stored. A message goes out with
    its attachments pending; the app says how staging them went with
    `UiCommand::Uploads(UploadOutcome::Stored)` (the stored views, upload
    ids and the app's copy included) or `UploadOutcome::Failed` (the
    warning note still comes too). The App settles the agent's oldest message,
    shown or still queued for a busy agent, whose pending attachments
    match by kind and chip number in order: the event loop stages each
    agent's messages in order, and staging may rename a file, so the
    name is not matched. The terminal's chips end in `· sending…` or
    `· failed`; the native chat's file cards say the same, and a failed
    image shows as a card. The ATTACHED strip lights the ✕ under the
    pointer (`HoverTarget::RemoveAttachment`) as it lights the `+`.
    Checked from RUS226's attachment UI, each with a test: the `+` cell
    with its hover and `request_attach`, the ATTACHED strip and its
    chips, ✕ remove, and drops (a file dropped anywhere on the window
    attaches, `shell/pointer/mod.rs::path_dropped`; a folder starts a
    project).
14. **Who owns the scroll (phase 5).** The App keeps scrolling the
    chat by its grid rows, so the wheel, page keys, Home and End,
    HISTORY jumps, following the end, the unread count and the
    scrollbar on the panel's border stay in one place and work the same
    on both front ends. `ChatAnchor` says how many grid rows the anchor
    block takes (`of`, the gap above it included) and how many are above
    the body (`rows`); the desktop puts the top of the body that share
    of the way into the block as it lays it out in pixels, and scales
    the glide's slide between rows by the same block, so scrolling is
    by the pixel and meets each row without a jump
    (`desktop/chat/scroll.rs`). This answers section 5's first risk the
    way it asks, with a block and an offset, without a second scroll
    state that could disagree with the App's. Near the end, where the
    blocks below the anchor are shorter in pixels than in rows, the chat
    sits on its end rather than leave a gap. Neither end keeps a blank
    band: the first block starts on the body's top, the last ends on its
    bottom. A jump flashes its block while `App::chat_flash` lasts
    (`HostedChat::flash`, a `ChatFlash`, for `design::JUMP_FLASH`): the
    accent across its text column over the block's fills and under its
    text, the glyphs on it inked in the selected text's colour, both
    faded by `ChatFlash::strength` (`design::jump_flash_strength`).
    Images and color glyphs keep their colors. The grid's row that slides in under the body
    is not drawn while the window draws the chat.
15. **Pointer and thumbnails (phase 6).** Painting a block notes where
    its text, copy buttons, step rows and attachments went
    (`desktop/chat/hits.rs`); the painter keeps where each block went
    last frame, so a click goes to `App::chat_action` and keeps the
    App's rules. Over the chat, where no menu covers it, the terminal UI
    hears nothing of the pointer. Thumbnails are decoded and scaled on a
    worker thread with the `image` crate the workspace already has
    (`desktop/chat/thumbs.rs`), kept within 24 MiB, newest used last,
    and drawn from the glyph atlas as RGBA shapes (the doc's own
    option, which keeps the one instanced draw); until the pixels come
    the box shows its border and the image icon. An image is its own
    shape, at most 6 rows tall and twice that wide, never enlarged, with
    no fill behind it and a 1 px `faint` border just outside its pixels;
    under the pointer the border turns `muted` and a veil of the text
    colour lies over it. A click opens the image viewer's lightbox
    (`desktop/viewer/lightbox.rs`; `docs/design-system.md`, Image
    viewer) in the channel's chat and in a member's chat alike.
16. **Selection model (phase 7).** A place in the chat is a `Mark`:
    block, element, part and byte (`desktop/chat/select/`). An
    element's parts are its texts as the painter lays them out: a list
    item's mark (0) and words (1), a code block's lines (1 and on; its
    language is not selected), a table's rows, and each row of steps,
    diffs and shell runs (0 and on), selected by column through their
    cells; every other element has one text, part 0. The painter's text
    spots carry their part (`SpotKind::Text`, `SpotKind::Cells`), and
    `select::text::parts` rebuilds the same strings from the doc; a test
    checks the two agree for every text painted, so a mark means the
    same in a block on screen and in one scrolled away. A selection holds
    marks, never rows or pixels, so it stays on its text as the App
    scrolls (decision 14 stands: the desktop adds no scroll state). A
    press on text starts one, a drag carries its end to the nearest
    text, two presses take a word (letters, digits and `_`, with no new
    dependency), three a whole text; holding the drag past the body's
    top or bottom scrolls the App a row each tick. A selection whose
    block is gone selects nothing; one whose block changed is cut to its
    text. The grid's selection and the chat's never stand together.
17. **Copy path (phase 7).** Ctrl+Shift+C, and Ctrl+C ahead of its
    cancel and quit rules, copy the chat's selection when it takes any
    text, through `App::copy_chat_text`, so the clipboard and the
    "Copied N characters" notice are the grid's. The text is plain
    (decision 5): the texts of an element joined as it shows them (a
    list mark and its words with a space, lines of code and rows with a
    newline), elements on lines of their own and blocks parted by a
    blank line.
18. **Streaming (phase 8).** A text's layout is kept by what it says
    (a hash of its spans' text, faces, colors and links, and their
    length) instead of its block's revision, so while a reply streams
    only its open end is laid out again; the paragraphs and code lines
    before it are laid out once. A streamed 2,000-line reply makes one
    layout per line plus about two per frame
    (`shell/bench/stream.rs::a_streamed_reply_lays_out_each_line_once`;
    keyed by revision it made 104,283). At first the block's glyphs
    were still written again each frame it changed:
    `native_chat_stream_timings` (release, 4 cores) put a chunk on
    screen in p50 0.97 ms and p99 1.5 ms for a 200-line reply, and
    p50 4.3 ms, p99 9.5 ms, max 12.1 ms at the end of a 2,000-line
    one. Ten runs on an idle 4-core machine later put the 2,000-line
    reply at p50 7.1 ms, p95 13.7 ms and p99 15.5 ms (14.4 to 16.6),
    nearly all of it in writing that one block's 2,000 paragraphs
    again each frame (4 ms mean, 9.5 ms p99) and copying all their
    quads into the frame. So a block painted at a new revision now
    keeps the quads and spots of the elements it shares from the start
    with the revision painted before (an element's quads depend only
    on itself and where the ones before it end) and paints from the
    first that differs (`chat/kept.rs`, `Pen::block`); a user's block,
    whose band is sized to it, is still painted whole. Each block
    keeps where each element's quads begin, so only the elements on
    screen and one either side go into the frame
    (`Painted::lowered_into`). Over ten runs on the same idle machine
    the 2,000-line reply is at p50 2.0 ms, p95 3.4 ms, p99 3.9 ms
    (3.3 to 4.6), max 4.9 to 10.9 ms, and the 200-line one at p99
    1.9 ms; most of what is left is the App laying the conversation
    out in cells. The
    spinner and the working line are painted from `HostedChat::tail`
    each frame and cost nothing measurable.
19. **Native input (phase 9b).** The App keeps laying the input out in
    cells: where its text wraps (by cell widths, so a row set in Inter
    ends short of the box rather than overflowing it), how tall the box
    is, which rows show, the `+` and stop buttons and their hover, the
    ATTACHED strip with its captions and ✕ buttons, every hit area and
    every attachment rule. With the chat hosted it leaves the typed
    text's cells and the strip's thumbnails blank and publishes
    `App::hosted_input()` (`HostedInput`: the shown rows as spans, the
    bytes of each `[image N]`, `[file N]` and `@path` chip, the caret,
    the placeholder) and `App::pending_thumbs()`, with `App::input_clip()`
    for what menus and modals cover. The desktop sets each row in the
    prose face on its grid row (decision 3), shades the chips, draws the
    caret on the cursor's blink, decodes the strip's thumbnails on the
    thumbnail worker (`desktop/chat/input.rs`), and puts the cursor where
    a press on the text lands (`App::set_input_cursor`). Up, Down,
    history, the slash and mention menus, `request_attach`,
    `take_attach_request`, `ask_attach_path`, drops and the sending… and
    failed chips are unchanged, as they were the App's already; tests
    cover the `+`, the ✕ hover and click, the attach-path prompt, a
    dropped file's chip and a waiting image's thumbnail with the native
    input on. The terminal app draws its input as before. At first the
    input was handed over only beside a conversation; since decision 26
    it is handed over in every state of a hosted chat and on the
    TERMINAL tab.
20. **IME (phase 9b).** The window allows an input method only while
    the input is drawn natively (in every chat state and on the
    TERMINAL tab since decision 26) and keeps its candidate window under the
    caret (`shell/window/ime.rs`). Text being composed is drawn at the
    caret, shaded like a chip, and never reaches the App; while it is
    being composed, keys are the input method's and the window does not
    type them. A commit is typed once: a commit of exactly what the last
    key press typed (systems that send both) is dropped (`shell/ime.rs`).
    A run with real input methods (ibus and fcitx5 with Mozc and Pinyin,
    on Xvfb and headless sway, against the grid as baseline) and what
    is left to verify on Windows are in
    [`desktop-native-chat-ime.md`](desktop-native-chat-ime.md); its
    script is `scripts/ime_check/`.
21. **Cutover (phase 10).** With 9b landed (decision 7), the native
    chat went on by default, with a switch that brought the grid's chat
    back for one release; decision 25 removed it. The switch was read
    once at startup and handed to each tab, and the shell's test stage
    pinned it off, so the tests that read the chat from the grid's
    cells kept testing the grid's chat. The whole
    desktop suite was run once with the stage on: of the ten tests that
    failed, nine read the conversation's text, links or selection from
    the grid's cells or check the grid's prose and kept rows, each
    covered by a native test (phases 4 to 7). One was a real gap, fixed
    here: the two blank columns beside the chat's scrollbar, which take
    hold of it, were taken by the native chat's selection; the chat now
    leaves the pointer to the scrollbar there (`App::on_scrollbar`).
22. **A run of notices keeps its links.** The chat puts notices that
    follow one another (successes, warnings, errors, `policy:` lines)
    in one block. The doc made any block of more than one message
    `Rows`, one `Mono` element of cells, which carry no links, and gave
    its first row a step toggle: a URL in a warning was a link on its
    own but not after another notice, and a click on the run's first
    row asked to fold it. Now a block whose members are all notices is
    `System`, each member's lines `Notice` elements (an error `Error`),
    its links numbered on across the members as the grid numbers them
    (`renderer/chat_lines/doc/mod.rs`). The painter needed no change.
    The grid's own test reads cells, so a native one covers a warning
    alone and after a success
    (`a_url_in_a_warning_is_a_link_alone_or_after_another_notice`), and
    an App test opens it through `ChatAction::OpenLink`.
23. **The fold of a group of steps.** A click on a group's or a
    step's row opens or closes it with the one fold motion,
    `aura_ui::design::FoldMotion` (`FOLD`, 150 ms, eased out), which
    the grid's lists run on too, so the two chats keep one time and
    curve. The block as painted before
    the click is taken from the painter's kept blocks; the block after
    it is painted once, as any block whose revision moved, so nothing
    is laid out again and phase 8's layouts by content stay as they
    are. While it folds the block is placed at a height eased from the
    one it was drawn at to its new one, so the blocks around it move
    with it; opening, its new rows are cut to that height; closing,
    the rows going are drawn from the block before the click, cut to
    the gap closing under the rows that stay. The fold arrow on its
    first row turns as the grid's chevrons do, drawn through the grid's
    brush (`Pen::mono`) in its cell, the painted arrow left out; an
    arrow in Carbon's face (`shapes::fold_arrow`) turns as Carbon's
    chevron (`shapes::chevron_in`). A fold turned back midway goes on
    from the height and angle shown. Folds
    with keys switch at once, as in the grid (`desktop/chat/fold.rs`).
    The shell asks for frames while a fold is asked for or under way;
    any other frame checks one `Option`.
24. **IME, checked before the manual pass.** Before anyone types
    through a real input method, the IME path was read against winit
    0.30's platform code and fed the event orders each platform sends
    (`shell/window/ime/tests/`). Six gaps were fixed. A composition
    that never heard its end took every key, so the shell now drops it
    (`Shell::ime_reset`) when the input method is switched on or off,
    when the window loses the keyboard, and when a key comes with the
    input box no longer drawn natively. A composed commit of what the
    last key had typed was dropped as that key's echo; any preedit now
    clears the echo. A preedit caret past its text, or inside a
    character, is clamped to it, and the caret (with the candidate
    window) is kept inside its row however long the preedit grows.
    The text past the row's end was cut until it was committed (fixed
    since, below). X11
    takes only a spot for the candidate window and puts the window's
    top there, so it is given the caret's bottom; Windows and Wayland
    get the caret's rectangle (`ImeState::requests`, now worked out
    apart from the window so it is tested). A preedit counts as input
    for frame pacing, as X11 and Wayland send no keys while composing.
    A commit forwards the App's events and restarts the caret's blink,
    as a key does. What's left for real machines is in
    [`desktop-native-chat-ime-checklist.md`](desktop-native-chat-ime-checklist.md).
    The real input method run then found three bugs, since fixed
    ([`desktop-native-chat-ime.md`](desktop-native-chat-ime.md),
    section 8): ibus's silent cancel (an unanswered Escape ends the
    composition, a committed `\r` is Enter, and ibus is started afresh
    after a cancel and each commit), X11's spot (the caret's bottom, its
    top only where nothing fits under it), and the cut-off long
    composition, which the App now wraps with the typed text
    (`App::set_input_composing`, `InputRow::composing`) instead of the
    caret's row holding it all.
25. **The grid's chat removed.** The desktop no longer has a way back
    to the grid's chat: `AURA_DESKTOP_NATIVE_CHAT`, `chat::enabled`,
    `shell::Options::native_chat` and `tab::Settings::native_chat` are
    gone, and every tab hosts the chat (`tab.rs`). The IME check of
    both chats found the grid's took no input method at all, so the
    native panel's own IME bugs did not hold this up; they are fixed in
    the panel apart from this. The shell's test stage hosts the chat
    too, so the desktop's tests run against what ships:
    - Three tests that read the grid's chat were deleted, each covered
      by a native one: the hand over a link in the chat
      (`native_chat.rs::a_link_is_a_hand_and_the_words_round_it_are_text`),
      the hand over a URL in a warning
      (`a_url_in_a_warning_is_a_link_alone_or_after_another_notice`),
      and dragging over a reply to copy it
      (`chat_select.rs::dragging_over_a_reply_copies_its_words`). So
      was the snapshot of prose set over the grid, which the native
      chat's snapshot covers.
    - Tests that only looked for the conversation's words read them
      from what the chat painted on screen (`Shell::shown_text`, from
      `ChatPainter::shown_text`), and the queue and to-do `Show less`
      tests run once, with the chat hosted, as does RUS282's
      `todo_rows_open_agent` test (a channel's to-do row opens its
      member), which landed checking both chats. Two IME tests that
      turned the hosting off to take the input box away now empty the
      chat instead.
    - Painting a frame afresh in the tests paints the chat too
      (`refresh::chat_of`). The streaming test compares the grid's kept
      rows outside the chat's body; with the body in, the kept frame
      blends the first paragraph's inline-code shade and the code box's
      corners twice once a code block opens, up to 11 levels brighter.
      That native painter bug is left to the panel, its check ignored
      until then
      (`stream_tests.rs::the_native_chat_is_drawn_from_kept_blocks_as_it_would_be_afresh`).
    - The wheel test showed the hosted chat never scrolled by the pixel
      in the window: the App took its print of the body before the
      handover blanked it, so the blanking read as something drawn over
      the chat and dropped `chat_scroll`. The print is now taken again
      after the blanking (`App::reprint_chat_scroll`), and the wheel,
      touchpad and spin tests pass with the chat hosted. A move of the
      pointer over the chat's plain text still asks for a frame, since
      what is under it names the byte; the grid's chat asked for none.

    Not everything phase 10 meant to remove can go. `ProseRow` and
    `pack_prose` still set the plan document and an empty channel's
    welcome in Inter, and the `Slide`, `chat_row_below` and
    `chat_panel/below.rs` scroll the TERMINAL tab by the pixel, which
    is never hosted; the native chat's scrolling uses `Glide` and
    `App::chat_scroll` (decision 14). `App::set_host_chat` stays, off
    by default, for the terminal, which draws its chat in cells. The
    App then still handed the input box over only with a conversation,
    so the first message of a new chat could not be typed through an
    input method; decision 26 fixed that.

26. **Native input in every chat state.** The input was handed over,
    and an input method allowed, only beside a conversation: a chat
    with no messages, one waiting for its history, an empty channel's
    welcome, an app with nothing to show and the TERMINAL tab's prompt
    left the input in the grid's cells, which take no input method, so a first
    message could not be composed through ibus, fcitx5 or the Windows
    IME, and an image attached there showed blank cells where its
    thumbnail goes. Now `render_input` hands the input over whenever the
    chat is hosted, and the terminal's inline prompt
    (`renderer/input/inline.rs`) does too; its prompt (`[u@h d]$`)
    stays in the grid's cells as the box's `+` and stop button do.
    `App::take_chat_marks` takes the input's and the thumbnails' clip
    with no conversation on screen. On the desktop `ChatCanvas::view` is
    an `Option`, so the painter paints the input alone, keeping its laid
    out blocks for when the conversation comes back, and
    `ChatPainter::forget_frame` drops the input painted in an earlier
    frame once nothing of the chat is painted, so a click or the input
    method's window never goes where an input was frames ago. The
    terminal's prompt was set in the chat's prose face (Inter) as the
    box's text is; decision 28 sets it in the terminal's own. Tests:
    `terminal/app/host_chat/states_tests.rs` (each
    state hands its input over and wraps a composition in it; with the
    hosting off, as in the terminal app, the grid draws it) and
    `desktop/shell/window/ime/tests/states.rs` (the first message
    composed, committed once and sent in each state; the terminal's
    prompt composes; a cancel leaves nothing; no caret is left for the
    input method once the input is no longer native). An emptied chat
    keeps its native input now, so the two IME tests that emptied it to
    take the input away (decision 25) turn the hosting off again, and
    the tests that read typed text from the screen read the input as
    painted (`Shell::shown_text`).

27. **Slack-style message rows.** Each group of messages from one
    author opens with a header (the **Message row** of
    `docs/design-system.md`, which records the choices): the author's
    avatar in a gutter left of the text, an empty square with a rounded
    1 px `faint` border two prose lines on a side (36 px at 14 pt), top-
    aligned with the name in `text`, regular weight, and the time after
    it, smaller and in `muted`, on the name's baseline (`12:58 PM`,
    dated on another day). The body, steps and attachments start under
    the name at its left edge; the user's band is gone. The terminal's
    line cache works the groups out (`renderer/chat_lines/senders.rs`)
    and heads each group's first block, mixing its heading into the
    block's revision; the doc reads the same headings back as
    `Element::Header`, so both UIs group alike, and leaves the
    terminal's header line out of a block's `Mono` rows. The gutter
    (`AVATAR_GUTTER`, `HostedChat::gutter`) is taken off the column
    where the grid lays the rows out (`chat_panel/text_area.rs::
    chat_column`), for the grid's chat too, which draws a 4 by 2 box of
    border glyphs in it.

28. **The terminal's prompt in the terminal's face.** Text typed at the
    TERMINAL tab's prompt was set in the chat's prose face (Inter, a
    step larger, in `text`), while the prompt, the commands and their
    output around it are painted by the grid's brush in Geist Mono at
    the grid's size, `fg` its default ink, so what was typed changed
    font, size and color the moment it left the prompt. The App now
    says which face its input belongs to (`HostedInput::face`,
    `InputFace::Terminal` whenever the terminal pane shows, else
    `Prose`), and the desktop takes terminal input's look from the
    grid's own metrics and palette (`chat/look.rs::TypedLook`): the
    monospace face at `Metrics::font_size` on a `cell.height` line, a
    span with no color in `palette.fg`, its bold and italic kept as the
    brush keeps a cell's. One source for both, so they cannot drift
    apart; each character takes its cell, so the caret and clicks land
    on the App's columns. The chat's box keeps the prose face. Tests:
    `terminal/app/host_chat/input_tests.rs` (the face handed over per
    tab), `desktop/chat/look.rs` (the terminal look is the brush's) and
    `desktop/shell/window/ime/tests/states.rs` (typed text at the
    terminal's prompt is as wide as its cells, the box's is not).

29. **Code blocks scroll sideways, never overflow.** A fenced code
    block's lines were laid out at no width and never cut, so a long
    command, wide table-like output or a long web address drew past the
    box and over the panels beside the chat. Now (`desktop/chat/code/`):
    - Long lines **scroll horizontally inside the block** and keep their
      formatting; nothing wraps by default. Each line's glyphs are cut
      to the box's text window (its two-column inset, half a column of
      bleed each side), so nothing is drawn outside the block and the
      block never widens the chat. How far each block is scrolled is
      kept per block and element (`CodeScrolls`), so a reply still
      streaming or a scroll of the chat leaves it where the user put it.
    - A sideways wheel or touchpad swipe over the block, or the wheel
      with Shift held, scrolls it; a mostly upright swipe scrolls the
      chat, and a block that fits takes no wheel. A block that scrolls
      shows a thumb in the row under its code: a 6 px pill with 3 px
      corners in `color.line`, in `color.accent` under the pointer or
      while dragged; dragging it scrolls the lines.
    - The **copy button** copies the block's exact code
      (`CodeView::copy`: no language label, no line numbers, its own
      whitespace and tabs). Under the pointer it takes the hover fill
      (`color.hover`, 3 px corners) and its icon `text-strong`; copied,
      it shows the accent check for `duration.copied`. Hover changes are
      instant, as every hover in the chat is; the style guide's 150 ms
      is for folds, slides and fades.
    - Selecting text in a block and copying works as anywhere in the
      chat: a code line's spot is the box's text window and its layout
      starts left of it by the scroll (`SpotKind::Text::scroll`), so
      hits and the selection's shade land on the glyphs drawn.
    - The terminal UI keeps **wrapping** long code lines inside its
      frame (`aura-ui-widgets` `CodeBlock`), marking wrapped rows so a
      copy joins them back: a grid of cells has no sideways scroll
      inside a panel. Tool output in the native chat is drawn from those
      rows (`Element::Mono`), so it is wrapped and contained too.
    To wrap code in the native chat instead, lay the lines out at the
    text window's width in `chat/code/mod.rs::code_lines` and drop the
    window's cut. Tests: `desktop/chat/code/tests.rs` (a long command,
    wide output and a long URL stay inside the box, scrolled or not;
    hits land on what is drawn), `desktop/chat/code/scroll/tests.rs`
    (window, thumb and drag math) and
    `desktop/shell/pointer/tests/native_code.rs` (copy is exact; wheel,
    Shift+wheel and thumb drag; selection in a scrolled block).

## 7. Progress

| Phase | State |
|---|---|
| 3 | Landed: `desktop/text/rich/` lays a paragraph of spans in several faces out in pixels with cosmic-text, wrapping at words, and keeps each glyph's bytes and span for hits and selection (`RichLayout::caret`, `byte_at`, `link_at`); `desktop/chat/layout.rs` keeps element layouts by block id, revision, element, metrics and theme, and lays out on any thread |
| 1 | Landed: `ChatDoc` (`terminal/view/chat/`) and its builder; a reply being written settles at blank lines no later text can change and builds only what is new, equal to building it whole; `Attachments` from `MessageData.attachments`, keyed by `(upload_id, name)`. Nothing draws from it yet |
| 2 | Landed: `App::set_host_chat` leaves the conversation's cells blank and skipped after laying it out in the grid (so the wheel, jumps and the grid's scrollbar keep working) and publishes `App::chat_view()` (`HostedChat`: the doc, body and input cells, the anchor as a block and the grid rows of it above the body, whether it follows the end, the working line's rows); `App::chat_clip()` leaves out what menus and modals cover; `App::chat_action` opens links by `chat_links`' rule, copies code, toggles groups and steps, opens attachments (an image in the viewer, a file's folder in the file manager) and scrolls. Off by default; the grid's copy read blank cells while hosted until phase 7 |
| 4 | Landed: the cutover switch (removed since, decision 25) turned on `set_host_chat` and painted the conversation from the doc (`desktop/chat/{block,code,attach,paint}.rs`): prose, headings, lists, quotes and notices as rich text wrapped in pixels with inline code shaded, code in a rounded box with its language and a Carbon copy icon, tables in monospace columns, the user's messages on a rounded band, steps, diffs and the working line through the grid's brush (`paint::paint_cells`), file cards (Carbon file icon, chip, name, size) and image placeholders of the thumbnail's size. Only the blocks on screen are laid out (following the end, or from the grid's anchor block when scrolled up); each block's quads are kept by id and revision and cut to `chat_clip`. A CPU-raster snapshot (`shell/snapshot/native_chat.rs`) covers a message with an image and a file |
| 9a | Landed: upload state on sent attachments and the ✕ hover (decision 13) |
| 5 | Landed: pixel scrolling from the App's rows through the anchor block's share (decision 14), the slide scaled to the block, the end kept filled, the jump flash; `shell/bench/scroll.rs::native_chat_scroll_timings` (debug build: a quarter row p99 5.9 ms, a notch p99 8.4 ms) |
| 6 | Landed: hover, the hand and text cursors, links, copy buttons, step toggles and attachments by click (decision 15); thumbnails decoded off the window thread into the atlas. The fold animation on toggles came with the follow-ups (decision 23) |
| 7 | Landed: selection by drag, double and triple click, past the edge while scrolling, shaded under the text; Ctrl+C and Ctrl+Shift+C copy it from the doc (decisions 16 and 17). The grid's copy no longer reads blank cells for the chat |
| 8 | Landed: layouts kept by content, each streamed line laid out once; chunk to frame p99 9.5 ms on a 2,000-line reply (decision 18). Later, with the quads of a block's unchanged elements kept from the revision before and only the elements on screen drawn: p99 3.9 ms, against 15.5 ms before, on an idle 4-core machine (decision 18) |
| 9b | Landed: the input box drawn natively, its text in Inter with chips, caret and clicks, the ATTACHED strip's thumbnails as pixels, IME preedit and commit (decisions 19 and 20). Later, IME gaps fixed and covered by synthetic event tests before the manual check (decision 24, [checklist](desktop-native-chat-ime-checklist.md)) |
| 10 | Landed: the native chat on by default with the grid's for one release (decision 21), then the grid's chat and its switch removed, the hosted chat's pixel scrolling fixed (decision 25). `ProseRow`, `pack_prose` and the `Slide` stay for the plan document, the channel welcome and the TERMINAL tab |
| Follow-ups | Landed: a URL in a warning is a link alone or in a run of notices (decision 22); groups of steps fold open and shut over a turn with their arrow turning (decision 23); `native_chat_stream_timings` unchanged: 5,950 layouts on the 2,000-line reply as before; p99 16.0 to 16.6 ms against main's 16.6 to 17.7 ms on the same (slower, shared) machine where phase 8 measured 9.5 ms; ten runs on an idle 4-core machine gave main p99 14.4 to 16.6 ms, which led to the change in decision 18 |
| Column and flush ends | Landed: the text set in the grid's chat column (`HostedChat::text`), the user's band two cells past it; a code block's text two cells into its box, as the grid's. The blocks run flush to the body: scrolled to the top the first block's top is the body's top, and following, the last block ends on the body's bottom (the working line a gap under it), right on the input; a chat shorter than the body sits at its top (`desktop/chat/scroll/mod.rs::follow`). The body's edges are the border lines around its cells (`desktop/chat/rims.rs`): the chat runs on into the border row above and below to the stroke drawn through the row's middle, or across the row when a borderless theme leaves it blank, and keeps clear of whatever else the row holds, such as `↓ 3 lines below`; cut at the cells, half a row stayed blank under the bar and over the input or the to-do drawer. This replaced the blank bottom quarter (`breathing_room`, `HostedChat::room`), the rule that brought the message last sent to the top of the view, and a half-cell pad above and below the blocks, all of which showed as an empty band at the ends; the grid's chat adds no blank rows after its end either, so both front ends scroll the same rows |
| Sent to the top | Landed: a message the user sends heads the view again, a gap under the body's top as a jump leaves a block, and its reply streams in below it with the view still, past the bottom too. Unlike the rule the flush ends replaced, blank rows go under the end only right after a send and only while the message needs them to reach the top; a scroll, End, a jump or another chat lets the message go, after which the blank rows only shrink (`aura-ui-terminal/src/app/sent_top.rs`). The App hands the hold over as `HostedChat::held`, and `desktop/chat/scroll/mod.rs::place` keeps a held view on its anchor instead of falling back to following when its blocks end above the bottom. Tests: `renderer/tests/sent_to_top.rs`, `app/sent_top/tests.rs`, `chat/scroll/tests.rs`, `shell/pointer/tests/native_sent.rs` |
| Edge gaps and following the reply | Landed: both ends keep a gap (a cell tall, the gap between two blocks) as part of what scrolls: every block has its gap above it, the first one's at the chat's top, and following the end leaves `Scroll::end_gap` under the last block or the working line; scrolled partway the blocks run on to the rims and are cut there. A message just sent (`HostedChat::sent`) heads the body a gap under its top while its reply and the end's gap fit under it in pixels (`desktop/chat/scroll/mod.rs::under_sent`), then the chat follows its end, moved on by only what ran over; the grid makes the same switch in rows (`Hold::Followed` in `aura-ui-terminal/src/app/sent_top.rs`). The TERMINAL tab, its block gap 0, stays flush. Tests: `renderer/tests/chat_edge_gaps.rs`, `renderer/tests/sent_to_top.rs`, `app/tests/channel_scroll.rs`, `chat/scroll/tests.rs`, `shell/pointer/tests/native_edges.rs`, `shell/pointer/tests/native_sent.rs` |
| Fixed bottom margin | Landed: the gap at the chat's bottom is a margin that stays at every scroll position rather than part of what scrolls. The grid lays the chat out in the body less its last row (`renderer/chat_panel/text_area.rs::above_margin`), and the desktop places the blocks over `rims.bottom - gap` and cuts what it paints there (`chat/paint/ride.rs::open_area`); `Scroll::end_gap` is gone. Blank rows kept under a sent message stay while the user scrolls, only filling, so the chat scrolls back down as far as it went up (`aura-ui-terminal/src/app/sent_top.rs`). The input takes its rows before the to-do drawer, so it grows as far with the drawer open or maximized. Tests: `renderer/tests/chat_edge_gaps.rs`, `renderer/tests/sent_to_top.rs`, `renderer/tests/input_with_drawer.rs`, `app/sent_top/tests.rs`, `shell/pointer/tests/native_edges.rs`, `shell/pointer/tests/native_sent_scroll.rs` |
| Runway at the end | Landed: the bottom is full bleed again, the chat running down to the line over the input or the to-do drawer at every scroll position, and the fixed margin is gone (`text_area::above_margin`, the desktop's `floor` cut in `chat/paint/ride.rs::open_area`). The chat's end has a runway under it instead, part of what scrolls: half the body (`view::chat::RUNWAY_SHARE`), or as much as puts the user's latest message at the top (`aura-ui-terminal/src/app/runway.rs`). Sending scrolls to the end, so the runway brings the message to the top; the hold and its blank rows (`app/sent_top.rs`, `HostedChat::held`, `HostedChat::sent`) are gone. The desktop follows the end `Scroll::runway` over the bottom and lifts the blocks until the latest `BlockRole::User` block is a gap under the top (`chat/scroll/mod.rs::follow`). Tests: `app/runway/tests.rs`, `renderer/tests/chat_edge_gaps.rs`, `renderer/tests/sent_to_top.rs`, `chat/scroll/tests.rs`, `shell/pointer/tests/native_edges.rs`, `native_follow.rs`, `native_sent.rs`, `drawer_push.rs` |
| Input in every state | Landed: the input box and the TERMINAL tab's prompt drawn natively, with input methods, in a chat with no messages, one loading, an empty channel's welcome and an app with nothing to show (decision 26) |
| Message rows | Landed: Slack-style rows in both UIs, a placeholder avatar, the name and the time over each group of messages from one author, the body at the name's left edge (decision 27) |

## Checking wrapped workspace links in a disposable desktop

Run `aura-desktop --demo` from a temporary workspace with a private home and
virtual display. The demo uses its working directory as the sandbox. Place a
real PNG and MP4 in a nested `preview` folder, deep enough that each URI wraps.
For this check only, substitute these two replies in the demo history, using
absolute paths under that workspace:

```text
Review the first render (file:///…/preview/accent.png).
[Watch the preview](file:///…/preview/demo%20clip.mp4).
```

In separate runs, left-click once on the final line of each address, before
the closing parenthesis. Check that the native chat emits one `OpenLink` and
that the resulting file view has the exact fixture path and media format,
including the literal space in `demo clip.mp4`. The viewer should report the
fixture dimensions and the clip duration. This checks opening a media card,
not playback. Remove any temporary demo edits and fixtures after the check.

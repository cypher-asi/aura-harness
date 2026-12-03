---
name: Chat panel wgpu migration, phases 3 to 10
overview: Land the chat-panel migration in `repos/aura-harness/docs/desktop-native-chat.md` one phase per merge-queue change, in the doc's order (3, 1, 2, 4, 5, 6, 7, 8, 9, 10). RUS226's attachment UI carries over intact, and the approved upload follow-ups (rfd picker, chip upload state, hover on the remove button) are built in phase 9.
created_at: 2026-12-02T19:35:12Z
author: 8b0749235a4b28d7ac1d62d0d0fd993d87d1630aa11b9025d1755c5a609ac908
model: claude/claude-opus-5-5
machine: aura-rus233-8b07
todos:
- id: p3
  content: 'Phase 3: rich text layout (text/rich.rs, chat/layout.rs) plus doc decisions; ship'
  status: pending
- id: p1
  content: 'Phase 1: ChatDoc model and builder with Attachments from AttachmentView; ship'
  status: pending
- id: p2
  content: 'Phase 2: set_host_chat, chat_view, blank body, clip, actions; ship'
  status: pending
- id: p4
  content: 'Phase 4: native read-only chat paint behind AURA_DESKTOP_NATIVE_CHAT; ship'
  status: pending
- id: p5
  content: 'Phase 5: pixel scrolling, scrollbar, jumps, page keys; ship'
  status: pending
- id: p6
  content: 'Phase 6: pointer hits and real thumbnails off-thread; ship'
  status: pending
- id: p7
  content: 'Phase 7: selection and copy from the model; ship'
  status: pending
- id: p8
  content: 'Phase 8: streaming tail layout and motion retouch; ship'
  status: pending
- id: p9
  content: 'Phase 9: InputView, IME, rfd PickFiles, chip upload state, hover on remove; ship'
  status: pending
- id: p10
  content: 'Phase 10: native chat on by default with =0 off; ship'
  status: pending
- id: report
  content: Report landed phases, choices and what is left to COO2
  status: pending
---

# Chat panel wgpu migration, phases 3 to 10

Land the chat-panel migration in `repos/aura-harness/docs/desktop-native-chat.md` one phase per merge-queue change, in the doc's order (3, 1, 2, 4, 5, 6, 7, 8, 9, 10). RUS226's attachment UI carries over intact, and the approved upload follow-ups (rfd picker, chip upload state, hover on the remove button) are built in phase 9.

## Todos

- [ ] Phase 3: rich text layout (text/rich.rs, chat/layout.rs) plus doc decisions; ship
- [ ] Phase 1: ChatDoc model and builder with Attachments from AttachmentView; ship
- [ ] Phase 2: set_host_chat, chat_view, blank body, clip, actions; ship
- [ ] Phase 4: native read-only chat paint behind AURA_DESKTOP_NATIVE_CHAT; ship
- [ ] Phase 5: pixel scrolling, scrollbar, jumps, page keys; ship
- [ ] Phase 6: pointer hits and real thumbnails off-thread; ship
- [ ] Phase 7: selection and copy from the model; ship
- [ ] Phase 8: streaming tail layout and motion retouch; ship
- [ ] Phase 9: InputView, IME, rfd PickFiles, chip upload state, hover on remove; ship
- [ ] Phase 10: native chat on by default with =0 off; ship
- [ ] Report landed phases, choices and what is left to COO2

<!-- end of generated header: edit below -->

## Where things stand

The plan doc is `repos/aura-harness/docs/desktop-native-chat.md`. Its status is still "proposal". Nothing in it is built yet: there is no `desktop/chat/`, no `terminal/view/chat/` and no `set_host_chat`. The desktop draws the chat as grid cells from `aura_ui_terminal::render` (`shell/refresh.rs::render_front`), and prose is set again in Inter over the cells. RUS226's uploads work has landed on main. That covers the `+` cell, `request_attach`/`take_attach_request`, `ask_attach_path`, the ATTACHED strip, `[image N]`/`[file N]` chips, file chips under sent messages (`app/images/mod.rs::with_attachment_views`) and drops in `shell/pointer/mod.rs::path_dropped`. Today the desktop answers an attach request with the path prompt (`refresh.rs:46`). No icon module has landed yet. I will rebase before each phase and switch to it once it appears.

Paths below are relative to `repos/aura-harness/crates/`, with `desktop/` = `surface/aura-desktop/src/` and `terminal/` = `ui/aura-ui-terminal/src/`, as in the doc.

## Decisions recorded in the doc (first PR)

The first change rewrites the doc's status to "approved, being built" and turns section 6 into decisions taken. Where the doc proposes an option, I take it. Where it leaves the choice open, I take the safe default:

- `ChatDoc` lives in `aura-ui-terminal` beside `PaneView`, in `terminal/view/chat/`.
- Tool steps, diffs and shell output stay fixed-width (`Mono`).
- The input box face is proportional (Sans), like the prose. The doc makes no proposal here. I take Sans because the native input then matches the messages, and the terminal keeps monospace.
- Image thumbnails are in scope for phase 6.
- Copy is plain text, and a selection may span messages.
- The speed targets are the proposed ones: 60 fps, frame p99 of 8 ms or less on 2,000 messages, and a streamed chunk on screen within 16 ms.
- Cutover happens after phase 9 (input and IME), so the default never loses the input. `=0` stays for one release. The doc has no proposal here.
- Phase 11 is deferred, not built now. No proposal either.
- Attachments follow the doc's proposals. Clicking an image opens it in the app viewer. Clicking a file reveals it in the file manager and never runs it. A drop anywhere on the chat panel attaches. Chips show upload state.
- The picker is rfd with the xdg-portal backend, as the user approved.

Each later phase adds a line under a new "Progress" section in the doc, saying what landed.

## One change per phase

Each phase starts with `git_start_task` off the latest main. Each ends with fmt, `cargo clippy --workspace --all-targets -- -D warnings`, the crate tests and `scripts/check_file_size.sh`. It writes a `repos/aura-harness/changelog.d/<branch>.md` entry, then calls `git_ship`. The next phase starts only after the previous one has merged. Everything stays behind `AURA_DESKTOP_NATIVE_CHAT` (off by default) until phase 10.

### Phase 3: rich text layout

`desktop/text/mod.rs` is already 416 lines, so the new code goes in a child module, `desktop/text/rich.rs`. That module reaches `Measurer`'s `FontSystem` and the private `layout` helpers. It takes a list of spans, each `(text, Face, color, link)`, and wraps them to a pixel width with cosmic-text's `Buffer::set_rich_text`. It returns a `RichLayout`: lines with baseline, height and width, plus glyph runs that keep their byte range and span index for hits and selection. It also gives `x_at(byte)` and `byte_at(x, y)` helpers. `desktop/chat/layout.rs` (new `desktop/chat/mod.rs`) caches layouts by `(block id, revision, width, font size, theme key)` in the existing `Lru`. Layout works with a `Measurer` alone, so it can run off the window thread. The tests cover:

- widths, and wrap points at a narrow width;
- monotone glyph positions;
- byte and x round trips;
- a cache hit returning the same `Arc`;
- a layout made on a spawned thread.

### Phase 1: `ChatDoc` model and builder

This adds `terminal/view/chat/{mod,build,inline,attach,tests}.rs` with no ratatui types in the model. The model has these types:

- `ChatDoc` holds `Vec<ChatBlock>`.
- `ChatBlock { id, revision, role, elements }`.
- `Element` has the variants `Header`, `Paragraph`, `Heading`, `List`, `Quote`, `Rule`, `Code`, `Table`, `Attachments`, `Notice`, `Error`, `Meta` and `Mono`.
- `Span { text, style: SpanStyle, link: Option<usize> }`.

The builder reuses `parse_content_segments`, the block classification in `renderer/markdown.rs` and `parse_linked`, mapping the ratatui styles back to `SpanStyle`. Activity, diffs, shell runs and boot output become `Mono` lines from the existing renderers.

Following RUS226's notes, `Attachments` is built from `MessageData.attachments`, never from the `Message::files()` captions:

- `Message` (`ui/aura-ui-widgets/src/components/message/files.rs`) gains `with_attachments(Vec<AttachmentView>)` and `attachments()`. `with_attachment_views` and the send path in `app/keys/chat.rs` fill it next to the existing images and chips, so the terminal keeps drawing as before.
- `AttachmentView` gains `upload_id: Option<UploadId>` with `#[serde(default)]`, set from `AttachmentRef`.
- Each attachment is keyed by `(upload_id, name)`. An image has no pixel size in the model; the front end decodes it later.

The builder keeps elements per `(id, revision)`, and a streaming reply rebuilds only its open tail. The tests cover paragraphs, lists, tables, code, links, agent codes, headers, a message with images and files keeping their labels, and a streamed reply equal to one built whole.

### Phase 2: host switch and handover

New `app/host_chat.rs` adds:

- `App::set_host_chat(bool)` and `App::chat_view()`, which returns a `ChatView` with the doc, the body and input rects, an anchor of (block id, pixel offset), hover and open groups;
- `App::chat_clip()`, like `flow_canvas_clip`;
- `App::chat_action(ChatAction)`, covering open link, copy code, toggle group, open attachment and scroll requests. Links go through `chat_links`' web-and-mail rule. Attachments open by the doc's rule.

`renderer/chat_panel/*` leaves the body blank and skipped while the chat is hosted. The input, the ATTACHED strip, menus and modals still draw from the grid. App tests cover four cases:

- With the switch off, the existing snapshots are unchanged.
- With it on, the body is blank and menus stay over it.
- With it on, the doc is published.
- An unsafe link is refused.

### Phases 4 to 8: the desktop chat

- **4, read-only paint.** New `desktop/chat/{index,paint,attach}.rs` paints from `ChatDoc` into `Layers`:
  - a prefix-sum height index, so only the blocks on screen are laid out;
  - `Mono` through the grid brush, the header in the secondary color and the user band;
  - code boxes with rounded corners, a language label and a copy button;
  - file cards and sized image placeholders.

  It is wired in `paint/mod.rs` (`View`) and `shell/refresh.rs` when `AURA_DESKTOP_NATIVE_CHAT=1`. It adds CPU-raster snapshots, one of them with images and files, and a test that a 2,000-message chat paints only what is visible.
- **5, scrolling.** New `desktop/chat/scroll.rs` adds a pixel scroll anchored to a block, following the tail, `glide` easing, the scrollbar, lines below, HISTORY jumps with their flash and the page keys. The bench in `shell/bench/scroll.rs` runs with the switch on.
- **6, pointer and thumbnails.** New `desktop/chat/hits.rs` covers hover, links, copy buttons and group toggles with the fold animation, and clicks on an attachment. Thumbnails are decoded and scaled on a worker thread into a second texture, or an atlas region, with a fixed memory budget, keyed by `(upload_id, name)`. Pixel sizes are measured off the window thread.
- **7, selection.** New `desktop/chat/select.rs` handles drag, double and triple click, and selecting while scrolling. Copy uses the model's plain text through `Effect::Copy`.
- **8, streaming speed.** Only the open tail of a reply is laid out again. The spinner and the working line are retouched through `paint/motion.rs`. A bench measures chunk-to-frame time.

### Phase 9: native input, IME and the upload follow-ups

`terminal/app/input_view.rs` adds `App::input_view()`. It returns the text, cursor and selection, the `+` button with its hover, one chip per pending attachment and the stop button. Each chip carries its kind, label, name, size, thumbnail key, `UploadState` (Pending, Sent or Failed) and its remove hit. The chip state comes from the App's attachment state in `app/images/`, which gains an upload state per `PendingAttachment`, plus the existing results from the delivery step. All the rules stay in `app/images/` and `app/images/attach.rs`, and the desktop calls them:

- `attach_paths` for paths;
- `remove_attachment` for removal;
- the size and count limits.

New `desktop/chat/input.rs` draws the box. It shares `desktop/chat/attach.rs` with the messages, so a chip looks the same in both places. The ✕ remove areas highlight on hover. The terminal renderer in `terminal/renderer/input/*` also shows the state and the ✕ hover. The terminal keeps `ask_attach_path`.

The picker opens through `Effect::PickFiles { tab }`. `shell/window/mod.rs` handles it the way it handles `Effect::Edit`. It runs `rfd::FileDialog` on its own thread and sends the paths back as a user event that calls `attach_paths` on that tab. `rfd` is added to `aura-desktop` with default features off and `xdg-portal` plus `tokio` on (pulling ashpd and zbus, which the user accepted). After that come `cargo hakari generate && cargo hakari manage-deps`.

`refresh.rs` then asks for the picker instead of the path prompt. `path_dropped` keeps its rule: a file attaches, a folder starts a project. IME comes in through `Window::set_ime_allowed`, a preedit that is drawn but not typed, a commit typed once and `set_ime_cursor_area`. The tests cover:

- key and IME behavior;
- `+` emitting `PickFiles`, with the returned paths becoming chips;
- remove;
- the limits;
- the state shown on each chip;
- input snapshots with chips.

### Phase 10: cutover

`AURA_DESKTOP_NATIVE_CHAT` defaults to on, and `=0` turns it off. Snapshots are updated once. Removing `ProseRow`, `pack_prose` and the chat `Slide` waits one release and is left as follow-up.

## Carrying the attachment UI over

Before phase 9 ships, a checklist test file `desktop/chat/tests/attach_parity.rs` checks each item the COO listed:

- the + cell with its hover;
- `request_attach`/`take_attach_request`;
- the strip's thumbnails, chips and ✕ areas;
- the chip text tying the text to its attachments;
- file chips under sent messages;
- `ask_attach_path` in the terminal;
- drop routing.

## Risks and coordination

- The icon library lands in parallel. Every phase rebases onto main first, and draws the file, close and plus glyphs through its module once it exists.
- Phases 2 and 9 edit the input renderer. If another agent's queue entry touches `renderer/input/*` or `app/images/`, I settle the order with it before shipping.
- The budget may run out before phase 10. Each phase is complete on its own behind the switch, so stopping between phases leaves main consistent. The final report lists the phases that landed and the ones left.

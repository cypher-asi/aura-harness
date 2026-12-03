---
name: 'File attachments: + button in the chat input'
overview: Add a "+" button to the chat input in the terminal UI and the desktop app. Picked images and files show as removable chips, travel with the message to local and cloud agents (images as model image input, other files written to `.aura/uploads/` in the agent's workspace with their paths in the message), and are saved on the recorded prompt so the chat history and a reload still show them. It lands in three merge-queue steps.
created_at: 2026-12-02T07:00:34Z
author: f900d525a4a7b0ae90f7c3671835fa99d1bd97c2ed296fb4d04b12fb54e24cf9
model: claude/claude-opus-5-5
machine: aura-rus226-f900
todos:
- id: core-types
  content: Add the attachments module (types, sanitizing, limits, note) to aura-core-types and the attachments field to PromptPayload
  status: pending
- id: upload-store
  content: 'Add the uploads module to aura-exec-tools: staging store and workspace placement with .gitignore and confinement'
  status: pending
- id: wire
  content: Accept the file type and upload_id in MessageAttachment and regenerate the TS binding
  status: pending
- id: ui-events
  content: Rename ImageAttachment to Attachment, images to attachments, and add MessageData.attachments
  status: pending
- id: step1-tests-ship
  content: Step 1 tests, docs/attachments.md, changelog; fmt, clippy, size check; git_ship
  status: pending
- id: local-delivery
  content: Stage on arrival, copy to the workspace at turn start, image blocks plus note, record refs
  status: pending
- id: history-reload
  content: Add the note to the history rebuild, save refs in the queue file, show attachments on reload
  status: pending
- id: cloud-delivery
  content: Carry attachments in TurnAsk and the hub UserMessage; the node writes files and records refs
  status: pending
- id: step2-tests-ship
  content: Step 2 tests for local, cloud and node delivery and the record round-trip; checks; git_ship
  status: pending
- id: terminal-ui
  content: Pending attachments module, + button, Alt+A, /attach prompt, ATTACHED chips with remove, sent-message chips
  status: pending
- id: desktop-ui
  content: rfd picker effect and wake, prompt fallback, dropped files attach; hakari and deny
  status: pending
- id: step3-tests-ship
  content: Step 3 UI and desktop tests, help and docs, changelog; checks; git_ship
  status: pending
- id: handoff
  content: Send RUS225 what the panel migration must carry over; report to COO2
  status: pending
---

# File attachments: + button in the chat input

Add a "+" button to the chat input in the terminal UI and the desktop app. Picked images and files show as removable chips, travel with the message to local and cloud agents (images as model image input, other files written to `.aura/uploads/` in the agent's workspace with their paths in the message), and are saved on the recorded prompt so the chat history and a reload still show them. It lands in three merge-queue steps.

## Todos

- [ ] Add the attachments module (types, sanitizing, limits, note) to aura-core-types and the attachments field to PromptPayload
- [ ] Add the uploads module to aura-exec-tools: staging store and workspace placement with .gitignore and confinement
- [ ] Accept the file type and upload_id in MessageAttachment and regenerate the TS binding
- [ ] Rename ImageAttachment to Attachment, images to attachments, and add MessageData.attachments
- [ ] Step 1 tests, docs/attachments.md, changelog; fmt, clippy, size check; git_ship
- [ ] Stage on arrival, copy to the workspace at turn start, image blocks plus note, record refs
- [ ] Add the note to the history rebuild, save refs in the queue file, show attachments on reload
- [ ] Carry attachments in TurnAsk and the hub UserMessage; the node writes files and records refs
- [ ] Step 2 tests for local, cloud and node delivery and the record round-trip; checks; git_ship
- [ ] Pending attachments module, + button, Alt+A, /attach prompt, ATTACHED chips with remove, sent-message chips
- [ ] rfd picker effect and wake, prompt fallback, dropped files attach; hakari and deny
- [ ] Step 3 UI and desktop tests, help and docs, changelog; checks; git_ship
- [ ] Send RUS225 what the panel migration must carry over; report to COO2

<!-- end of generated header: edit below -->

## What exists today

Most of the pipeline is already in place, but it only handles pasted images. In `aura-ui-terminal/src/app/images/mod.rs` the input holds `PendingImage`s, each under an `[image N]` chip in the text. Deleting the chip drops the image. Thumbnails sit in an ATTACHED block above the input (`renderer/images.rs`). The limits are 3.75 MiB per image and 5 images per message. `UiEvent::UserMessage { images: Vec<ImageAttachment> }` carries them to `aura-app`. There, `deliver_with_images` puts them on `Prompt.images`, and `turns/messages.rs::model_message` sends them to the model as image blocks ahead of the text.

These gaps are what this task fills:
- Only images can be attached. There is no "+" button, no file picker, and no general files.
- Nothing about attachments is saved. `PromptPayload` (the `UserPrompt` record payload) keeps only the text, so a reload loses them, and the model history rebuilt from the record (`aura-agent/src/history.rs`) loses them too.
- Cloud agents drop images on purpose: `cloud/submit.rs::show_prompt` says "Images stay on this machine". `aura-engine-cloud/src/hub/turn.rs` sends `UserMessage { attachments: None }`, even though the node already turns `MessageAttachment`s (`image` and `text`) into model content in `aura-node/src/gateway/session/chat/attachments.rs`.
- In the desktop, a dropped path only creates a project (`drop_path` in the projects app). The desktop has no native dialog dependency.

The desktop draws the chat panel by rendering the terminal `App` into a grid. So the "+" button, the chips and the attach prompt go into `aura-ui-terminal` once and appear in both. Only the native picker and drag-and-drop are desktop code.

## Design decisions

**One attachment list.** I rename `ImageAttachment` to `Attachment` and add a `name` and a `kind` (`Image` or `File`). `UiEvent::UserMessage.images` and `PlanInChannel.images` become `attachments`, and `Prompt.images` becomes `Prompt.attachments`. There are no parallel image and file lists. Files get `[file N]` chips in the text, the same way images get `[image N]`. "What is sent is what the input shows" stays true, and the model is told which chip is which path.

**Where the bytes live.** When the app receives the message, it stages each attachment in an app-level upload store: `<data_dir>/uploads/<upload-id>/<name>`, where `data_dir` comes from `session/opening.rs`. Prompts, the queue file and the record carry only an `AttachmentRef`, never the bytes. When a local turn starts, the files are copied into the agent's workspace at `.aura/uploads/<upload-id>/<name>`. The first write there also creates `.aura/uploads/.gitignore` containing `*`, so `git_ship`'s `git add -A` never commits uploads. A cloud agent's node writes the same relative path in its own workspace. The local staged copy is what the chat reads for thumbnails on reload, for local and cloud agents alike.

**What gets saved.** `PromptPayload` gains `attachments: Vec<AttachmentRef>` with `#[serde(default, skip_serializing_if = "Vec::is_empty")]`, so old records still parse. An `AttachmentRef` holds `upload_id`, `name`, `media_type`, `kind` and `bytes`. Its workspace-relative path is derived from these and never stored as free text. `MessageData` gains `attachments: Vec<AttachmentView>` (with serde default), filled by the record loader from the payload.

**What the model gets.** Images go as image blocks (as they do today). The text ends with a note built by one shared function, so the local turn, the node and the history rebuild all say the same thing:

```text
Attached files (in your workspace):
- [file 1] report.pdf, 120 KB: .aura/uploads/1764590000000-3fa2c1/report.pdf
- [image 1] screenshot.png, 1.2 MiB: .aura/uploads/1764590000000-3fa2c1/screenshot.png (shown above)
```

**Limits.** These are the defaults. Each one fails with a clear message that names the file and the limit.
- At most 10 attachments per message, and at most 5 of them images (the provider limit, unchanged).
- At most 3.75 MiB per image (unchanged) and 10 MiB per file.
- At most 10 MiB in total per message. Base64 grows that to about 13.4 MiB, which stays under the 16 MiB WebSocket frame limit (tungstenite and axum default) on the hub-to-node turn socket. So cloud delivery works without changing the node's socket configuration, including on nodes that haven't been updated.
- These limits are not set by the user. I can raise them later if they turn out too tight.

**Sanitizing names.** `sanitize_file_name` in `aura-core-types` handles names in this order:
- It keeps only the last component, splitting on both `/` and `\`.
- It replaces control characters and `<>:"/\|?*` with `_`, then trims leading dots and spaces (so no hidden files, `.` or `..`) and trailing dots and spaces.
- It prefixes Windows reserved names (`CON`, `NUL`, `COM1` and the rest) with `_`.
- It caps the name at 100 bytes on a char boundary, keeping the extension. A name left empty becomes `file`.
- Within one message, a duplicate name becomes `name (2).ext`.

`UploadId` is a validated newtype, `<unix-ms>-<6 hex>`, matching `[0-9a-f-]{1,40}`. Every write goes through a safe join that accepts exactly one normal component, then checks that the canonical parent sits under the canonical uploads root. This reuses `aura-exec-tools/src/confine`, so a symlinked `.aura` or `uploads` folder can't redirect the write. The node runs the same checks again on everything it receives.

## Step 1: types, storage and wire format (first ship)

This step changes no behavior. It makes later steps small.

- `aura-core-types`: add a new `attachments` module with `AttachmentKind`, `AttachmentRef`, `UploadId`, `sanitize_file_name`, `dedupe_names`, the limit constants, `check_limits(&[(AttachmentKind, usize)]) -> Result<(), AttachmentLimitError>` (a thiserror type) and `attachments_note(&[AttachmentRef]) -> String`. Add the `attachments` field to `PromptPayload` and set it at the 11 struct-literal sites that don't use `..PromptPayload::new`.
- `aura-exec-tools`: add a new `uploads` module. `UploadStore { root }` provides `stage(&UploadId, name, &[u8]) -> Result<AttachmentRef, UploadError>`, `read(&AttachmentRef)` and `local_path(&AttachmentRef) -> Option<PathBuf>`. `place_in_workspace(workspace, &AttachmentRef, &[u8])` writes `.aura/uploads/...` and the `.gitignore`. File work runs through `tokio::fs` or `spawn_blocking` under a timeout, and errors carry the path.
- `aura-core-protocol` (`client.rs`): `MessageAttachment.type_` also accepts `"file"`, and the struct gains `upload_id: Option<String>`. Regenerate `bindings/MessageAttachment.ts`.
- `aura-ui`: add `events/views/attachments.rs` with `Attachment` (with a Debug impl that hides the data, as today) and `AttachmentView` (name, kind, media type, bytes, workspace path, and a serde-skipped `local_path` plus preview bytes). Make the `UiEvent` rename and add `MessageData.attachments`. Update the 44 `MessageData {` literal sites and the 13 files that use `ImageAttachment`, purely mechanically.
- Tests:
  - Sanitizing, as a table: `../../etc/passwd`, `..`, `C:\x\a.png`, control characters, `CON.txt`, long names, multibyte boundaries and duplicates.
  - Every limit edge: just under, at and over each limit.
  - `PromptPayload` round-trips with and without attachments, and a pre-change JSON payload still parses.
  - `UploadId` parsing.
  - In `tempfile`: staging round-trips, workspace placement writes the `.gitignore`, and a symlink escape is refused (unix).
- Docs: add `repos/aura-harness/docs/attachments.md` (format, limits, folders). Add a changelog entry.

## Step 2: delivery to local and cloud agents (second ship)

- **Staging on arrival.** In `aura-app/src/event_loop/handlers` and `delivery.rs`, a `UserMessage` with attachments is checked against the limits and staged in the `UploadStore`, which `LoopState` holds, under one new `UploadId` per message. `Prompt::typed(text, refs)`. If one attachment fails to stage, the message still goes and the chat gets a warning naming the file and the reason. A message with attachments waits for the next turn instead of steering into a running one, as images do now.
- **Local turn** (`turns/messages.rs::model_message`): read each ref from the store, call `place_in_workspace` on the agent's `kernel.agent_workspace()`, emit image blocks for the images, and append `attachments_note`. The prompt recorded through `gate/turn/label.rs` and `record_turn_prompt` carries the refs.
- **History rebuild:** `aura-agent/src/history.rs::push_model_message` appends `attachments_note` to the text of a `UserPrompt` that has refs, so a resumed conversation still knows where the files are. It doesn't re-inline the images.
- **Queue file:** `inbox/saved/queue_items.rs` saves the refs instead of base64. Images in an old queue file are staged on load, and anything that can't be staged gets the existing dropped note.
- **Chat reload:** `record_loader/summary.rs::history_message` fills `MessageData.attachments` from `prompt_payload()`. A step in `aura-app` (not in the pure loader) sets `local_path` where the staged file exists. In `spawn_blocking`, it also reads preview bytes for the newest images, capped at 16 images and 24 MiB per load.
- **Cloud:**
  - `TurnAsk` (`aura-engine-cloud/src/hub/request.rs`) gains `attachments: Vec<MessageAttachment>`. `cloud/submit.rs::run_prompt` fills it from the store as base64, with `type` set to `image` or `file` and `upload_id` set, and the "Images stay on this machine" notice goes.
  - `hub/turn.rs` sends them in `UserMessage.attachments`. I'll also check that the hub's resend-after-reconnect path (`TurnMark`) sends them again.
  - In the node (`chat/attachments.rs`, `chat/turn.rs`), a `file` or `image` attachment that has an `upload_id` is sanitized again, checked against the limits again, and written with `place_in_workspace` into the session's workspace. That needs the workspace before `build_user_message`, so `prepare_turn_context` moves to building the kernel first or reads the workspace from the session. The node then adds `attachments_note`. `record_user_prompt` records a `PromptPayload` with the refs, so the copied cloud session reloads with its chips. The external frontend's `text` path is unchanged.
- Tests:
  - Local delivery: a turn in a tempdir workspace gets image blocks plus the note, and the files land under `.aura/uploads` with a `.gitignore`.
  - Record round-trip: a prompt recorded with refs comes back with `MessageData.attachments` in `conversation_from`.
  - Queue: save and restore keep the refs, and an old queue file with base64 images still loads.
  - Cloud: a fake-node test in `aura-engine-cloud` checks that the inbound `UserMessage` JSON carries the attachments.
  - Node: `build_user_message` writes a `file` attachment, a hostile name stays inside the uploads folder, and an attachment over the limit is refused with an error.

## Step 3: the input UI in the terminal and the desktop (third ship)

- **Pending attachments:** `app/images/` becomes `app/attachments/`, with `mod.rs`, `paths.rs` (today's path parsing plus reading a file with a size check before the read), `chips.rs`, `prompt.rs` and `placements.rs`, and tests split by file to stay under 500 lines. `PendingImage` becomes `PendingAttachment { label, attachment, preview: Option<Arc<ImagePreview>> }`, under `[image N]` or `[file N]`. `attach_image` stays for paste, and `attach_path(&Path)` / `attach_paths(&[PathBuf])` are added. Media type comes from the file signature for images and from the extension (or `application/octet-stream`) for other files.
- **The "+" button:** for the chat prompt only, `renderer/input` draws `+` in place of the `→` in `CHAT_PROMPT`. The text column doesn't move, login and shell prompts are unchanged, and the button is muted until hovered. `InputDrawn` gains an `attach` rect next to `stop`, so `areas.rs`, `mouse.rs` and `hit_targets.rs` get `input_attach`, `HoverTarget::AttachButton` and `click_attach_button`. A click calls `request_attach()`, which sets a flag the frontend takes with `take_attach_request()`, the same way paste works.
- **Terminal choice:** clicking `+`, pressing **Alt+A**, or typing `/attach` opens an attach prompt on the input line: `Attach file: `. A new `AppState::AttachPath` handles it on the pattern of `WorkflowInput`, stashing and restoring the draft. The prompt takes a path with `~`, quotes, `file://` or `\ ` escapes. Enter attaches, Esc cancels. `/attach <path>` attaches straight away. Pasting a path still attaches images only, so pasting a path to a text file keeps typing it. The terminal loop (`terminal/mod.rs`) answers `take_attach_request()` by opening the prompt. Help gains `/attach` and Alt+A.
- **Chips by the input:** the ATTACHED block lists every attachment. Images keep their thumbnail with a `[image 1] · 1.2 MiB  ✕` caption. Files show a one-line chip, `[file 1] report.pdf · 120 KB  ✕`. Clicking ✕ removes the chip from the text and drops the attachment, which needs the hover target `PendingAttachmentRemove(label)`. Clicking a thumbnail still opens the preview.
- **Sent messages:** `aura-ui-widgets` message gains `with_files` in a new `message/files.rs` (`mod.rs` is at 489 lines). It draws a chip row under the text, and images keep their thumbnails. `cmd_show_message` and `cmd_load_conversation` build chips from `MessageData.attachments`, and thumbnails from the preview bytes when present.
- **Desktop:**
  - `Effect::PickFiles { tab }`. The handler opens `rfd::FileDialog` with multiple files allowed and the window as parent. It runs on the main thread on macOS, as AppKit requires, and on a thread elsewhere, so the window keeps drawing. The result comes back as `Wake::FilesPicked { tab, result }`, then `Shell::files_picked`, then `tui.attach_paths`. Cancel does nothing. When the dialog can't open (a Linux desktop without a portal), the shell falls back to the attach prompt and says why.
  - `refresh.rs::render_front` handles `take_attach_request()` next to `take_paste_request()`.
  - `path_dropped` in `shell/pointer/mod.rs` attaches a dropped file when the chat input is showing. A folder still goes to `drop_path`, and the projects files stay untouched.
  - Pasting an image already works through `paste_from_clipboard`.
- **New dependency:** `rfd` in `aura-desktop`, with `default-features = false` and `features = ["xdg-portal", "tokio"]`, so it needs no GTK system libraries. The native file picker can't reasonably be built on std. Then I run `cargo hakari generate && cargo hakari manage-deps` and check `cargo deny` licenses (rfd, ashpd and zbus are MIT).
- Tests:
  - App: `+` click and Alt+A set the request; the prompt attaches a path and restores the draft; ✕ removes the attachment; every limit shows its message; send emits `UserMessage` with the attachments; the sent message shows chips.
  - Renderer buffer tests for the `+` and the ATTACHED file chips.
  - Desktop snapshot tests: a dropped file attaches, a folder still creates a project, and `files_picked` attaches.

## Checks and shipping

For every step, from `repos/aura-harness`, I run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test` for the crates touched (with `--test it` where a crate uses it), `bash scripts/check_file_size.sh`, and `cargo hakari` after the dependency change. I work on this one branch and call `git_ship` after each step. GitHub checks are billing-locked, so I won't wait on them. Each step adds its own `repos/aura-harness/changelog.d/<branch>.md` entry.

## For the wgpu chat panel migration (RUS225)

I'll send RUS225 the list of what the wgpu panel has to carry over:
- The `+` button: its hit rect, its hover state and `request_attach` / `take_attach_request`.
- The ATTACHED block: thumbnails, file chips and the ✕ hit areas.
- The `[image N]` / `[file N]` chip rule tying the text to the attachments.
- The chip row and thumbnails on sent messages.
- The `AttachPath` input state.
- Routing of dropped files.
- The rfd fallback to the attach prompt.

## Open questions for the user (defaults chosen, nothing blocks)

- **Limits:** the defaults are 10 attachments, 10 MiB per file and 10 MiB per message. Larger totals would need bigger WebSocket frames on the node.
- **Retention:** staged uploads are never deleted for now. A cleanup policy can come later.
- **Channel posts:** a message posted to channel members carries its attachments to the coordinator as images do today. Channel post history doesn't show chips.

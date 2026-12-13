---
name: Large media preview and durable media store
overview: Make generated videos and other media preview and play in the Aura app at realistic sizes, without loading them into memory, then keep generated media in aura-api's Blob store so any device and cloud members can play it.
created_at: 2026-12-13T01:22:26Z
author: 3924a0bd9d677711cdda984956421c5b0494aa8d15985e09514eccc52ab69e70
model: claude/claude-opus-5-5
machine: aura-rus904-3924
todos:
- id: media-view
  content: 'Phase 1: FileBody::Media with detection, MP4 metadata, card rendering, system player action, truncated large text, tests'
  status: pending
  phase: Phase 1
- id: ship-1
  content: Ship phase 1 through the merge queue with changelog
  status: pending
  phase: Phase 1
- id: api-media
  content: 'Phase 2: aura-api chunked media routes with tests and README'
  status: pending
  phase: Phase 2
- id: ship-2
  content: Ship phase 2
  status: pending
  phase: Phase 2
- id: client-media
  content: 'Phase 3: MediaApi client, publish and aura-media links, cache playback'
  status: pending
  phase: Phase 3
- id: ship-3
  content: Ship phase 3 and report
  status: pending
  phase: Phase 3
---

# Large media preview and durable media store

Make generated videos and other media preview and play in the Aura app at realistic sizes, without loading them into memory, then keep generated media in aura-api's Blob store so any device and cloud members can play it.

## Todos

- [ ] Phase 1: FileBody::Media with detection, MP4 metadata, card rendering, system player action, truncated large text, tests
- [ ] Ship phase 1 through the merge queue with changelog
- [ ] Phase 2: aura-api chunked media routes with tests and README
- [ ] Ship phase 2
- [ ] Phase 3: MediaApi client, publish and aura-media links, cache playback
- [ ] Ship phase 3 and report

<!-- end of generated header: edit below -->

## Where the message comes from

`Too large to preview (N bytes)` is the file view over the chat (`crates/ui/aura-ui-terminal/src/app/file_view.rs`), which both the terminal and the desktop app draw. A file link clicked in a channel message opens a path in that view. The view is a text viewer: it reads the whole file into a `String` and highlights it, so it has a 1 MiB cap (`MAX_PREVIEW_BYTES`). A video was never something it could show. Under 1 MiB it said "Binary file", and over that it said "too large". The 8 MB #cypher clip went past the cap.

## Phase 1: media-aware file view (harness)

- `file_view.rs` becomes a module directory: `mod.rs`, `media.rs` (detection and metadata), `tests.rs`.
- A new `FileBody::Media(MediaFile)` covers video, audio, image and 3D model files. The kind is picked by extension (an allowlist) and confirmed by the file's magic bytes. Only the first 64 KiB is read. For MP4/MOV, the `moov` box is walked with bounded reads to get the duration and frame size. Media has no size cap.
- The view shows a card with the kind, format, frame size, duration and size, plus the action: Enter or `o` plays it in the system player, which streams it from the file on disk. Nothing is loaded into memory.
- Only an allowlisted media file whose bytes match its format goes to the system opener. On Windows, paths that `cmd` would interpret are refused, like the URL rule in `chat_links`.
- A text file over 1 MiB no longer hits a dead end. The view shows its first 1 MiB, cut on a line boundary, and says how much is left out.
- A media file on a cloud machine is not read as text. Its card says it is on that machine, and Phase 3 lets it play from aura-api.

## Phase 2: aura-api large media routes

Vercel Functions take and return at most 4.5 MB per request. That means a video can't go through one request either way, and Blob's multipart parts must be at least 5 MB. So media is kept as parts of at most 4 MiB, plus a manifest:

- `PUT /v1/media/{media_id}/{name}/parts/{n}` stores one part at `media/<owner>/<media_id>/<name>/<n>`.
- `PUT /v1/media/{media_id}/{name}` stores the manifest `{bytes, content_type, part_bytes, parts}`. It is refused unless the parts add up, and it is written last, so a half-finished upload is never listed as complete.
- `GET /v1/media/{media_id}/{name}` returns the manifest, and `GET .../parts/{n}` returns one part.
- Media content types only (video, audio, image, glTF), at most 256 MiB.
- A deploy of aura-api is needed. No new setting is needed, because `BLOB_READ_WRITE_TOKEN` is already there.

## Phase 3: harness client and playback from the store

- `aura-exec-tools::uploads::media`: `MediaApi` uploads a file part by part from disk and downloads it part by part into a cache file, with the same sign-in, timeouts and error rules as `UploadApi`.
- Generated media gets published: the app uploads a local member's media file, and the message references it as an `aura-media:<id>/<name>` link.
- Clicking that link downloads it into `<data dir>/media-cache/` and plays it in the system player.

## Decisions

- In-app playback means a preview card plus a one-key hand-off to the system player, not a decoder inside the app. Embedding a video decoder in the cell-grid renderer is a much larger change. It can come later.
- Text keeps a 1 MiB cap, because it is held in memory and highlighted. Media has none.
- Existing local media stays where it is.

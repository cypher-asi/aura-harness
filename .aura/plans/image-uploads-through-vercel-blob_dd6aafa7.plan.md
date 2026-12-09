---
name: Image uploads through Vercel Blob
overview: 'Make attaching images work end to end: the hub stores each upload in the project''s private Vercel Blob store using BLOB_READ_WRITE_TOKEN from .env/.env.local (never exported to agent shells), falls back to local-only storage when no token is configured instead of refusing every message, and fixes pasting images on Linux desktops without clipboard tools.'
created_at: 2026-12-09T01:11:34Z
author: bcfe89d1265efe77e539e1b212f0db1c3be041610b9d365e879cfffebfe79279
model: claude/claude-opus-5-5
machine: aura-rus733-bcfe
todos:
- id: config-token
  content: 'aura-config: hold BLOB_READ_WRITE_TOKEN from .env.local/.env (never exported), with tests'
  status: pending
- id: store-token
  content: 'aura-exec-tools: Blob backend from token file or env token, local-only without one, clearer PUT errors, tests'
  status: pending
- id: app-wire
  content: 'aura-app: store_in passes the env token; upload-to-model test through production store'
  status: pending
- id: paste
  content: 'aura-desktop: arboard image fallback for paste'
  status: pending
- id: docs
  content: docs/attachments.md, .env.example, changelog entry
  status: pending
- id: checks
  content: fmt, clippy, tests, hakari, file-size check; ship
  status: pending
---

# Image uploads through Vercel Blob

Make attaching images work end to end: the hub stores each upload in the project's private Vercel Blob store using BLOB_READ_WRITE_TOKEN from .env/.env.local (never exported to agent shells), falls back to local-only storage when no token is configured instead of refusing every message, and fixes pasting images on Linux desktops without clipboard tools.

## Todos

- [ ] aura-config: hold BLOB_READ_WRITE_TOKEN from .env.local/.env (never exported), with tests
- [ ] aura-exec-tools: Blob backend from token file or env token, local-only without one, clearer PUT errors, tests
- [ ] aura-app: store_in passes the env token; upload-to-model test through production store
- [ ] aura-desktop: arboard image fallback for paste
- [ ] docs/attachments.md, .env.example, changelog entry
- [ ] fmt, clippy, tests, hakari, file-size check; ship

<!-- end of generated header: edit below -->

## What is broken

- **Every message with an attachment fails to send.** `aura-app`'s `uploads::store_in` always builds `UploadStore::private`, which requires `<data dir>/private-blob.token`. No desktop has that file, so staging fails with `Message not sent: private Blob: cannot read <data dir>/private-blob.token ...`. Tests never saw it because they inject a local-only store (`test_uploads`).
- **The Blob key the user has is ignored.** The user keeps `BLOB_READ_WRITE_TOKEN` in `.env`/`.env.local`. The loader never reads `.env.local`, the Blob backend reads only the token file, and a token in `.env` is exported to the process environment, where every agent shell inherits it.
- **Pasting an image needs `wl-paste` or `xclip`.** arboard is built without image support, so on a desktop without those tools an image paste reads as "The clipboard is empty".
- **Drag and drop does nothing on Wayland.** winit 0.30 has no Wayland drag and drop (only X11, macOS, Windows). This is a platform limit outside this change; the report says so.

## Design

- `aura-config` gains a held secret: `BLOB_READ_WRITE_TOKEN`. The `.env` loader never exports it; `env_file::load` takes it out of the process environment if it was there; and it is looked for in `.env.local` then `.env`, from the working directory upward, then in `AURA_HOME`. `env_file::blob_token()` returns it (zeroized, never logged). The report records only the file path.
- `aura-exec-tools` `UploadStore::private(root)` gets `.with_token(..)`. The Blob backend resolves: the provisioned `private-blob.token` file first (unchanged strict checks), else the env token, else none. With none, uploads are stored locally only and a warning is logged once; the cell is not filled, so a token added later is picked up. A token that is present but invalid still fails loudly. With a token, every upload is PUT to the private Blob store as before and a failed PUT still fails the send; its error now names the HTTP status and Vercel's error code (never the body or token).
- The model gets the image read from the upload store: the local cache of the immutable Blob object, else Blob itself. Cloud nodes keep getting the bytes from the hub over the existing wire (`MessageAttachment.data` with `upload_id`); workers never hold the token. The Blob key is derived from the `AttachmentRef` (`uploads/<upload id>/<name>`), so records do not change.
- `aura-desktop` paste: when the clipboard tools give no image, arboard's `get_image` (feature `image-data`) is tried and its RGBA is encoded to PNG.

## Tests

- `aura-config`: the token is read from `.env.local`, wins over `.env`, and is never exported.
- `aura-exec-tools`: a hub store with no token stages and reads locally; an env token configures Blob and PUTs; a bad token file still fails; a PUT rejection names its status.
- `aura-app`: the upload-to-model path through the production `store_in` (no injected store): a staged image becomes an image block before the text, lands in the workspace, and goes on the node wire with its upload id.

## Decisions

- No token means local-only uploads, not a refused message, so the app works on a desktop that was never provisioned.
- The hub, not the worker, reads from Blob; cloud workers get bytes over the existing authenticated link rather than a Blob credential or public URL.
- Local cache first, Blob on a miss: the same immutable bytes, without a network round trip per turn.

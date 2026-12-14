# Attachments

A user message can carry files and images. Each shows as a chip,
`[image N]` or `[file N]`, in the text and in the ATTACHED strip above
the input, where its `✕` takes it off, and every copy of its chip with
it. Deleting a chip drops its attachment at once, so what is sent is
what the input shows, and typing the chip again brings nothing back.

In the input a chip is one object, drawn in the theme's accent: one
Backspace after it or Delete before it takes the whole chip and its
attachment, the arrow keys and word moves step over it, nothing is typed
or clicked into its middle, and deleting or cutting a selection takes
whole chips. Clicking an image's chip opens the image as clicking its
thumbnail does. Chips keep their numbers: taking `[image 1]` off leaves
`[image 2]` as it is, and the next image takes the number after the
highest one waiting. The input has no undo.

## Attaching

- Click the `+` at the far left of the chat input, press **Alt+A**, or
  type `/attach`: the input asks `Attach file:` for a path (quoted,
  `~/`, `file://` and `\ ` escapes work). Enter attaches it, Esc gives
  back what was typed. `/attach <path>` attaches at once.
  In the desktop app the `+`, Alt+A and a bare `/attach` open the
  system's file picker instead (the desktop portal on Linux); if it
  can't open, the input asks for a path.
- Paste an image (Ctrl+V), or paste the path of an image file. On Linux
  the image is read with `wl-paste` (Wayland) or `xclip` (X11); without
  either, the desktop app reads it itself.
- In the desktop app, drop a file on the window. A dropped folder still
  starts a project. winit, the window library, has no drag and drop on
  Wayland: there, use the `+` or paste, or start the app under XWayland
  (`env -u WAYLAND_DISPLAY aura-desktop`).

## What the agent gets

- **Images** (PNG, JPEG, GIF, WebP) go to the model as image input,
  ahead of the text.
- **Every attachment**, images included, is written to the agent's
  workspace at `.aura/uploads/<upload id>/<name>`, and the message ends
  with a note listing them:

  ```text
  Attached files (in your workspace):
  - [file 1] report.pdf, 120 KB: .aura/uploads/1764590000000-3fa2c1/report.pdf
  - [image 1] shot.png, 1.2 MiB: .aura/uploads/1764590000000-3fa2c1/shot.png (shown above)
  ```

  The same note is written by the local turn, by a cloud agent's node and
  by the conversation rebuilt from the record, from one function
  (`aura_core_types::attachments::attachments_note`).
- `.aura/uploads/` holds a `.gitignore` of `*`, so committing or shipping
  the workspace never commits uploads.

## Limits

| Limit | Value |
|---|---|
| Attachments per message | 10 |
| Images per message | 5 |
| One image | 3.75 MiB (5 MiB once base64-encoded, the most Anthropic takes) |
| One other file | 10 MiB |
| All attachments of a message | 10 MiB |

The total keeps a message, base64-encoded (about 13.4 MiB), under the
16 MiB WebSocket frame a cloud agent's node takes by default. Each limit
fails with a message naming the file and the limit
(`aura_core_types::attachments::check_limits`).

## Names and folders

Names are made safe by `sanitize_file_name`: only the last path component
is kept (split on `/` and `\`), control characters and `<>:"/\|?*`
become `_`, leading and trailing dots and blanks go (never `.`, `..` or a
hidden file), Windows device names (`CON`, `NUL`, `COM1`...) get a `_`
prefix, and the name is cut to 100 bytes keeping its extension. An empty
name becomes `file`. Repeats in one message become `name (2).ext`.

An upload id is `<unix-ms>-<6 hex>`; anything but 1 to 40 of `0-9a-f-`
is refused, also when read back from a record.

Writes go through `aura_exec_tools::uploads`:

- The app keeps its own copy of each upload in `<data dir>/uploads/<upload
  id>/<name>` (`UploadStore`): the original, byte for byte, which the
  image viewer reads.
- Each image also gets a thumbnail beside it,
  `<data dir>/uploads/<upload id>/.<name>.thumb.png`
  (`UploadStore::put_thumbnail`, made by `aura-app`'s
  `event_loop/uploads/thumbnail.rs`): a PNG at most 512 px a side,
  aspect and transparency kept, never enlarged. Its name starts with a
  dot, which no attachment's does, and it never goes to a workspace. A
  thumbnail that can't be made is logged and the message goes all the
  same.
- `place_in_workspace` writes the agent's copy. The `.aura` and `uploads`
  folders are made one at a time, each checked to resolve inside the
  workspace; the upload's folder must be a real folder right under the
  uploads folder; and the file is written to a temporary name and renamed
  into place, so a symlink at any step can't redirect the write.
- File work runs on the blocking pool under a 30 second timeout, and every
  error names its path.

## Durable copies: aura-api

The app keeps every upload in its data dir, and a durable copy at
**aura-api** (`repos/aura-api`, the backend Aura API), which keeps it in
the private Vercel Blob store. The Blob token (`BLOB_READ_WRITE_TOKEN`)
lives only on aura-api: the app holds no Blob token and calls aura-api
with the signed-in user's zID access token, which aura-api checks against
zauth itself (its keys, then its introspection).

| What | How |
|---|---|
| Where | `AURA_API_URL`, else `https://api.aura.ai`, the hosted aura-api (`docs/configuration.md`) |
| Upload | `PUT /v1/uploads/<upload id>/<name>`, `Authorization: Bearer <zID token>`, the raw bytes. An image goes as its type (`image/png`, `image/jpeg`, `image/gif` or `image/webp`), any other file as `application/octet-stream` |
| Read back | `GET /v1/uploads/<upload id>/<name>`, same header |
| Whose | aura-api keeps each user's uploads apart: one user can't read another's |
| Limits | aura-api's: an image at most 3.75 MiB, as the app's own; a file at most 4 MiB on Vercel, whose functions take no bigger body (the app's own is 10 MiB: a bigger file stays on this computer, and the message still goes) |
| Timeouts | 60 s a call, 10 s to connect, on the app; aura-api's own on its Blob call |

`aura-exec-tools::uploads` does it: `UploadApi` (the origin and a
`SignIn` that gives the bearer token at each call) on an `UploadStore`.
`stage_all` writes the local copy; `copy_to_api` sends each file;
`read` reads the local copy, else aura-api's; `ensure_durable` checks
the two match before an upload is forwarded, and gives aura-api its copy
when it has none.

What happens:

- **Not signed in with zID:** uploads stay on this computer, said once in
  the log. Attaching and sending work as before, for local and cloud
  agents.
- **Signed in:** each staged upload is sent to aura-api before the
  message goes. If that fails, the message still goes, from the local
  copy, and the chat warns `Attachments kept on this computer only: ...`
  with why: aura-api refused the sign-in (HTTP 401: sign out and in
  again), could not be reached at its URL, didn't answer in time, or
  refused the file (its status, code and message).
- **Forwarding:** a local copy that differs from aura-api's is never
  passed on. aura-api unreachable or no sign-in doesn't stop a forward
  whose local copy is there; it is logged.
- **The local copy is gone:** it is read from aura-api, signed in as the
  user who uploaded it.

The token is never logged or put in an error, nor are the bytes or a
response body: errors carry aura-api's status, code and message only.
Redirects are never followed. Cloud agents' machines get the bytes from
the hub over their link and never call aura-api for them. Thumbnails
stay local.

Earlier builds put uploads straight into Blob at `uploads/<upload
id>/<name>` with a token the app held; aura-api keeps them per user
instead, so it doesn't read those. Their local copies are sent to aura-api
when forwarded. The app no longer reads `BLOB_READ_WRITE_TOKEN` or
`<data dir>/private-blob.token`, and `aura provision-private-blob` is
gone. A `BLOB_READ_WRITE_TOKEN` left in a `.env` is still never put in
the environment agent shells inherit, and one the app is started with is
taken out of it.

## Generated media

Video, sound, images and 3D models an agent makes are usually far over an
attachment's limits: a generated clip is often 5 to 50 MB. They have a
store of their own at aura-api, `/v1/media` (`repos/aura-api` README,
Media), kept per user in the same private Blob store.

- **Publishing.** A local agent calls `publish_media` with a workspace
  path right after it makes a media file (MP4, MOV, WebM, MKV, MP3, M4A,
  WAV, Ogg, FLAC, PNG, JPEG, GIF, WebP or GLB, at most 256 MiB). The file
  goes up as parts of 4 MiB, because a Vercel Function takes no bigger
  request, and a manifest with its size, type and SHA-256 is written last.
  The tool answers with a Markdown link, `[clip.mp4](aura-media:<id>/
  <name>)`, for the agent to put in its reply or channel post. Only a
  file whose extension and first bytes agree is published
  (`aura_core_types::media`). It needs the zID sign-in.
- **Cloud members.** A cloud member's machine holds no zID token and no
  service key, so its `publish_media` is a hub tool: the call goes over
  its link to the hub that placed it (the desktop app, or the user's
  cloud hub), which reads the file off the machine 4 MiB at a time
  (aura-node's `GET /api/read-file-part`, workspace paths only), publishes
  it signed in as the user and keeps it in its own media cache, so it
  plays there at once.
- **Generating.** `generate_image`, `generate_video` and
  `generate_3d_model` call aura-gateway's streaming routes
  (`/v1/generate-image/stream`, `/v1/generate-video/stream`,
  `/v1/generate-3d/stream`) with the user's zID token, which the gateway
  takes as it does for models, download the result from the URL it gives
  and publish it, returning the link. A local member also gets the file in
  its workspace under `generated/`; a cloud member's call runs on the hub,
  and the file stays there. The providers are the gateway's own, chosen
  there:

  | Tool | Provider | Default |
  |---|---|---|
  | `generate_image` | OpenAI GPT Image, or Google Gemini for edits | `1024x1024` |
  | `generate_video` | Google Veo 3.1 Fast, or ByteDance Seedance by `model` | 8 s, 16:9, 720p, with sound |
  | `generate_3d_model` | Tripo, image to GLB (a workspace image or an https URL) | |

  Generation takes up to 20 minutes and may go quiet for 5
  (`aura-exec-tools::generation`). A failed publish leaves a local
  member's file in its workspace and says why.
- **Playing.** A click on an `aura-media:` link in the chat asks the app
  to fetch it (`UiEvent::FetchMedia`). The app downloads it part by
  part into `<data dir>/media-cache/<id>/<name>`, checks each part's
  size and the whole file's SHA-256, and moves it into place only when
  it is whole. Then the file view shows its card. Stored media never
  changes, so a second click opens the cached copy at once.
- **The file view** shows any media file, local or fetched, as a card:
  kind, format, frame size and duration from its header, and size. Enter,
  `o` or a click plays it in the system player, which reads it from
  disk. The file is never loaded into the app, so size doesn't matter.
  Text is still capped at 1 MiB in the view; a bigger text file shows
  its first 1 MiB.

`aura-exec-tools::uploads` does it: `UploadApi::publish_media` and
`fetch_media`, with the uploads' sign-in, timeouts and error rules;
`aura-exec-tools::generation::GenerationApi` generates; the tools are
`aura-app`'s `event_loop::uploads::media`.

## What is saved

The bytes are never in the record. The `UserPrompt` payload
(`PromptPayload.attachments`) keeps an `AttachmentRef` per attachment:
upload id, name, media type, kind, size and chip number. The workspace
path is derived from them. A chat reloaded from the record shows the
chips, with thumbnails while the app still has its copy.

## Viewing images

A click on an image, in a sent message or in the ATTACHED strip, opens
the image viewer (`docs/design-system.md`, Image viewer). What reads
which copy:

| Where | Reads |
|---|---|
| A message just sent, the ATTACHED strip | The bytes in memory, the original |
| A chat reloaded from the record, inline | The thumbnail; for an image stored before thumbnails were, the original (the newest 8 within 16 MiB, as before) |
| The image viewer | The original in the upload store, else the bytes in memory |

So an image sent before thumbnails existed still opens at full quality
while the app keeps its copy.

## Wire format

To a cloud agent's node, attachments travel in `UserMessage.attachments`
(`aura-core-protocol`, `MessageAttachment`): `type` is `image` or
`file`, `data` is base64, and `upload_id`, `name` and `label` say where
the node writes it and how the note names it. The node sanitizes names
and checks the limits again. A `text` attachment, or one without an
`upload_id`, is handled as before: inlined in the message.

## Assignments, forwarding, and recovery

To assign a file, include its exact `.aura/uploads/<id>/<name>` path in
`assign`'s brief. To forward specific files, use `send_to_agent` with
`attachments: [".aura/uploads/<id>/<name>"]`. A bare chip like `[file 1]`
is not a file reference. No file is shared just because it was in a previous
turn. Only a sender that received the file can select it. Attachment mail
waits for a full turn rather than injecting a path into a running turn.

Back up the hub data directory, including `uploads/.grants`, alongside its
inbox and queues. Do not mount that directory in agent sandboxes. aura-api
holds bytes, not a backup of recipient permissions. If an old
local upload has no recipient grant, reattach the original in the intended
chat. A trusted queued prompt carrying a legacy ref can still be delivered;
a later forward sends its original to aura-api when aura-api has none.
Do not infer ownership by scanning another checkout or reconstruct grants
from filenames. If both copies are gone, request a resend from the owner.

Use a dedicated **private hub data directory outside all agent workspaces**.
The default relative `./aura_data` is not suitable in a shared checkout.
An unrestricted command running as the hub OS user can read hub files;
use isolated nodes or OS-enforced sandboxing when agents are not trusted.

### Live check, once aura-api is deployed

`repos/aura-api/README.md` (Uploads) has the route-level check with
`curl`. For the app: sign in with zID (`AURA_API_URL` only for a deployment other than `https://api.aura.ai`) (`aura login`), attach an image and send it. No warning
means aura-api stored it; then remove that upload's folder from
`<data dir>/uploads/` and reload the chat or forward the file: it is read
back from aura-api.

### Live check: desktop upload 401s

On a signed-in desktop running this build, **before signing out**, send
one small, non-sensitive attachment to reproduce the failure. If the upload
`PUT` returns 401, confirm the message still goes with the local-only
warning. Keep the local copy. Look for the matching warning in the app log:

```sh
rg -F 'attachment upload session diagnostic' "${AURA_HOME:-$HOME/.aura}/logs/aura.log"
```

Only an upload `PUT` that returns 401 triggers this check. `UploadApi`
makes one `GET /v1/me` against the same aura-api origin with the same
client and exact `Authorization` header, without asking for a fresh token.
The check times out after two seconds. It never retries the upload or
changes the original unauthorized error.

For `upload_status=401`, compare `me_status` with `classification`:

| `me_status` | `classification` | What it tells you |
|---|---|---|
| 401 | `shared_session_rejection` | Both routes rejected the same session. Sign out and back in, then send a new attachment. |
| 2xx | `upload_specific` | The account route accepted the session. Investigate the upload route first. |
| Any other status or none | `inconclusive` | An unexpected response, timeout or transport failure leaves the cause open. |

Use `upload_request_id` and `me_request_id` to match the two requests
in aura-api logs when available. Each must be a single UUID from
`x-request-id`; missing, malformed, repeated or token-echoing values are
omitted. Share only the statuses, classification and filtered IDs, not
credentials, bodies, file details, transport errors or the full log.
A successful upload does not exercise this diagnostic, and a separate
`curl` or CLI sign-in cannot verify the rejected desktop session.

### Offline regression checks

The checkout test exercises recipient authorization and delivery of a ZIP
without changing channels or contacting aura-api; the others run the
upload store against a fake aura-api:

```sh
cargo test -p aura-app --lib synthetic_zip_opens_in_fresh_checkout -- --ignored
cargo test -p aura-exec-tools --lib uploads::api::tests
cargo test -p aura-app --test it uploads_api::
```

These tests do not verify a deployed aura-api.

## Hand off private render inputs between cloud members

Use `private_assets` when a renderer needs files that Git deliberately leaves
out of its checkout. Unlike a chat attachment, a staged bundle stays on the
owner's hub. It is not a public media link, a Git checkpoint, or a push to the
renderer. Only the addressed member can inspect or restore it; knowing the
bundle ID does not grant another member access.

**What can travel:** Select 1–128 distinct, exact workspace-relative file paths
(up to 12 KiB of UTF-8 path names combined and 32 GiB of file contents total).
Both Linux Git workspaces must ignore the selected paths and neither may track
them. List each regular file separately: directories and globs do not expand.
Use ASCII letters, digits, internal spaces, `_`, `-` and `.` in path components.
Hidden components, traversal, credential-like names, symlinks, hard-linked
files, nested repositories and mount crossings are refused. Do not send secrets.

The authenticated node endpoint requires direct connectivity (not provider
Exec), Linux `openat2`, `/proc`, `/usr/bin/git` and a filesystem supporting
`O_TMPFILE` and hard links. Use an ignored directory or extension rule that
also ignores hidden `.aura-<digest>.part<extension>` scratch files. Reserve
space for the bundle on the hub and one extra copy of the largest file on
the renderer during verification. The hub keeps bundles until operator cleanup;
there is no automatic expiry or replication to another hub.

### Manual renderer handoff

1. **Sender: stage the inputs.** Address another active, reachable cloud member
   of the same channel by its full hex agent ID. These example arguments use
   placeholders and fictitious files:

   ```json
   {"action":"stage","target":"<renderer-full-hex-id>","paths":["render-inputs/scene.blend","render-inputs/sky.exr"]}
   ```

   The hub stores the bytes under `private-assets-v1/<recipient>/<bundle_id>/`
   in its owner-local data directory. The ID is the SHA-256 of the manifest
   (sender, recipient and sorted file identities). The hub verifies the objects
   before publishing the complete manifest. `status: staged` and
   `delivered: false` mean the offer is ready, not that the renderer has files.
   Send the returned `bundle_id` to the renderer, not the file contents.

2. **Renderer: inspect the offer.** Compare the `sender`, `recipient` and
   `files` in `staged_manifest` with the inputs expected for the job.

   ```json
   {"action":"inspect","bundle_id":"<returned-bundle-id>"}
   ```

   `destination_verified: false` is expected: inspect describes the hub copy
   without reading or writing the renderer's workspace.

3. **Renderer: restore on the machine that will render.**

   ```json
   {"action":"restore","bundle_id":"<returned-bundle-id>"}
   ```

   Wait for `status: restored` and `destination_verified: true`. The returned
   `files` are measured at the final paths: check each `path`, byte `size` and
   `sha256` against the expected manifest before starting the render. Matching
   existing files are reverified; different content is never overwritten.
   Resolve a conflict explicitly rather than deleting an existing input blindly.

4. **After an interruption or move, restore again.** Retry the same call after
   interruption (including `stage` on the sender); partial progress is reusable,
   not a receipt. Some files may already be installed after a failed restore.
   Moving the renderer does not trigger delivery. The same member must call
   `restore` with the same ID on its new machine and verify the fresh result
   before rendering there. A receipt from the old machine does not count. If a
   different member takes over, the sender must stage a bundle for that member.

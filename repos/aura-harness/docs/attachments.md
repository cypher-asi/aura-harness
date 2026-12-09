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
- Paste an image (Ctrl+V), or paste the path of an image file.
- In the desktop app, drop a file on the window. A dropped folder still
  starts a project. The desktop asks for a path like the terminal does;
  a native file picker is not wired in yet.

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

## Private storage on the hub

Provision a **private** Vercel Blob store. On the hub, mount its read-write
credential as a secret file at `<data dir>/private-blob.token`, or provision a
restricted local file there. It must be a regular file, not a symlink, containing
only `vercel_blob_rw_<store-id>_<secret>` (a trailing newline is fine). Use
mode `0400` or `0600` on Unix, or restrict access to the hub account with ACLs.
Keep the data directory outside all agent workspaces and inaccessible to agent
shells. Do not put `BLOB_READ_WRITE_TOKEN` in the `aura-app` environment:
agent shells inherit it, and the hub does not read the token from it. Cloud
workers must not mount the secret file or the hub data directory. Use the same
private store on replacement hubs.

**New and upgraded hubs:** upgrading the binary does not provision this
credential or migrate it from an agent, vault, or environment variable. On
Unix, if it is not already mounted, run this once as the hub account. Use
an existing, protected directory: the session's `--dir`, then `AURA_DATA_DIR`,
then `./aura_data` relative to the hub launch directory (not the worker's).

```sh
aura provision-private-blob --data-dir /absolute/hub/data < /run/secrets/private-blob
```

The input must come from the operator's secret manager or restricted file,
not a command-line value. The installer validates the token format and
publishes a restricted regular file without replacing an existing entry.
On Windows provision the file using a hub-account-only ACL instead. No
agent or node update is needed. A send that failed before provisioning did
not enter the queue; retry after fixing the hub credential.

New hub uploads require both a local original and an immutable Blob at
`uploads/<upload id>/<name>`. Missing credentials or a failed PUT fails
staging; a local copy alone does not count as success. Existing local
originals remain readable without credentials. On a local miss the hub
reads from the token's private store, never from a URL supplied by a
message. `ensure_durable` can copy a legacy local original into that
store without replacing an existing object. Thumbnails stay local.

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
inbox and queues. Do not mount that directory in agent sandboxes. A private
Blob store holds bytes, not a backup of recipient permissions. If an old
local upload has no recipient grant, reattach the original in the intended
chat. A trusted queued prompt carrying a legacy ref can still be delivered;
a later forward promotes its original without overwriting an existing Blob.
Do not infer ownership by scanning another checkout or reconstruct grants
from filenames. If both copies are gone, request a resend from the owner.

Use a dedicated **private hub data directory outside all agent workspaces**.
The default relative `./aura_data` is not suitable in a shared checkout.
An unrestricted command running as the hub OS user can read hub files;
use isolated nodes or OS-enforced sandboxing when agents are not trusted.

### Operator check: live private Blob round trip

A token in `.env.local` is not a deployed hub credential. The Rust process
loader looks for `.env` (not `.env.local`); the attachment backend reads
neither dotenv nor process environment values for its token. Use the already
provisioned secret file described above. No token belongs in the command.

From `repos/aura-harness` at the deployed revision, as the hub account with
access to the approved private store, run:

```sh
AURA_BLOB_SMOKE_DATA_DIR=/absolute/hub/data cargo test --locked -p aura-exec-tools --lib uploads::blob::live::private_round_trip -- --ignored --exact --nocapture
```

Expect **one passed test**, not zero. It stages a new uniquely named binary
fixture through the private upload store with a temporary local cache. It
requires an anonymous GET to be denied, removes its local copy, and compares
an authenticated download byte for byte. It then deletes only the object for
which the immutable PUT returned a valid receipt and checks authenticated
GET returns not found. It never uses a channel, grant, or existing upload.
If interrupted or if a PUT or deletion result is ambiguous, inspect only
the printed unique fixture name in the operator console; do not bulk-delete
or retry cleanup against another key.

### Offline regression checks

The checkout test exercises recipient authorization and delivery of a ZIP
without changing channels or contacting Blob:

```sh
cargo test -p aura-app --lib synthetic_zip_opens_in_fresh_checkout -- --ignored
cargo test -p aura-exec-tools --lib uploads::blob::tests
```

These tests do not verify deployed credentials or private-store access.

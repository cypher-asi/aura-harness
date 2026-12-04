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

### Attachments: types, upload store and wire format

##### Added

- The groundwork for attaching files and images to a message
  (`docs/attachments.md`): safe file names, the size and count limits
  (10 attachments, 5 images, 3.75 MiB per image, 10 MiB per file and per
  message), an upload store that writes `.aura/uploads/<id>/<name>` in an
  agent's workspace with a `.gitignore` and refuses symlinks that lead
  out, recorded prompts that keep what was attached, and a `file` type
  and `upload_id` on the node's `MessageAttachment`. Nothing in the UI
  changes yet.

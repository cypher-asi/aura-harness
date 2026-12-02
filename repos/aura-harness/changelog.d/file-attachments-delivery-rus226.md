### Attachments reach local and cloud agents

##### Added

- A message's attachments are kept in the app's upload store
  (`<data dir>/uploads`) when it is sent, and written to the agent's
  workspace at `.aura/uploads/<id>/<name>` when its turn starts, local or
  cloud. Images still go to the model as image input; the message ends
  with a note listing every attachment and its path. The recorded prompt
  keeps what was attached, so a reloaded chat and a resumed conversation
  still know about them (`docs/attachments.md`).

##### Changed

- Images pasted for a cloud agent now reach it; they used to stay on
  this machine. Queued messages keep their attachments across a restart
  without saving their bytes in the queue file.

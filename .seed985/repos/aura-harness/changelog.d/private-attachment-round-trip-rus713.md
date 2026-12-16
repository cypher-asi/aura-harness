### Private binary attachment delivery and storage checks

Private attachment uploads now send the Blob store identifier and validate the returned pathname. Forwarding same-named files from different uploads preserves their granted workspace paths, and truncated local originals fail instead of being delivered. Operators can check private access, byte equality and deletion with a disposable binary fixture; see `docs/attachments.md`.

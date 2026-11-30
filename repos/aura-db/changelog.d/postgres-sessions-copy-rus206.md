### Blobs, and keyed rows for sessions

##### Added

- Migration `0004_blobs.sql`: `blobs`, the stores' large values in
  chunks, keyed `(org_id, writer_id, kind, hash, chunk)`, partitioned by
  org with row-level security, and `put_blob_chunk`, `blob_chunk_ids`,
  `blob_chunk_body` and `delete_blobs` to use it.
- `Table::Sessions` (20, `sessions`) and `Table::ChatNotes` (21,
  `chat_notes`).

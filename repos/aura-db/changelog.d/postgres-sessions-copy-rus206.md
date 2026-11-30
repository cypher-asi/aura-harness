### Blobs

##### Added

- Migration `0004_blobs.sql`: `blobs`, the stores' large values in
  chunks, keyed `(org_id, writer_id, kind, hash, chunk)`, partitioned by
  org with row-level security, and `put_blob_chunk`, `blob_chunk_ids`,
  `blob_chunk_body` and `delete_blobs` to use it. The sessions store
  (`Table::Sessions` 20, `Table::ChatNotes` 21) is the first to use it.

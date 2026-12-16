### Private attachment storage on upgraded hubs

##### Fixed

- Hub operators can provision the missing private Blob credential with `aura provision-private-blob` on Unix. Failed credential lookups are retried; a failed attachment send no longer suggests reattaching as the remedy. See `docs/attachments.md` for the one-time setup.

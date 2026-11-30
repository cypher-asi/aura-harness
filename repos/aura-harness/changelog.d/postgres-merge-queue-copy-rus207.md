### The merge queue's copy in Postgres (Phase 5, merge queue)

##### Added

- Each repo's merge queue (`merge-queue.json`) and its full history
  (`merge-history.jsonl`, up to the mark the queue file commits) are
  copied to Postgres, sealed, in every mode that syncs, for the repos of
  the registry's project and agent folders. `aura db verify` reports them
  as the `merge-queue` store, and primary starts only when they verify
  too. The queue keeps running from its files under its file locks; the
  copy takes no lock and changes nothing there. The default stays `off`.

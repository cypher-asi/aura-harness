### Managed cloud status and work recovery

##### Fixed

- Cloud status no longer labels a member unreachable when Git inspection is unavailable. Managed inspection, checkpoint and restore now use authenticated node operations. Older nodes report unsupported operations rather than a clean workspace or a successful save.

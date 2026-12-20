### Managed cloud recovery

##### Fixed

- Archiving a managed member keeps its machine for recovery if copying home fails. Moving home checks task branches as well as the pinned branch and releases the cloud writer when the copy is refused before teardown.

### Managed plan recovery tests

##### Added

- Disposable tests distinguish a refused Boxd switch from a listener failure after the switch. They verify that a stale acknowledgement cannot activate a grant and that selection recovers on the same allocation using the committed revision.

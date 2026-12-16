### A new aura build no longer rebuilds every cloud snapshot

##### Changed

- The cloud base snapshot is keyed on aura's version and node protocol,
  not on the bytes of the hub's cloud build. A rebuilt cloud binary used
  to rebuild the base, then every project snapshot on it, on the next
  start (tens of minutes). Now a new machine made from an older snapshot
  gets the hub's build installed before its node is first claimed, so
  its first turn runs the current aura without waiting for an update.
  A new node protocol, or a new aura version, still rebuilds the base.

### Notes sync: textcat's error contract and retry policy

##### Added

- `aura-store-notes::sync::api`: textcat's cloud `/api/v1` error contract
  as far as it is known. `CloudError::from_response` reads the
  `{code, message}` body and classifies by status: 401 signed out, 404 on
  a library route the library gone, 404 from download-urls a missing
  object, 502/503/504 offline, anything else refused. It also holds the
  contract's limits (200 items, 1000 entries per changes page, 26214400
  bytes per object, 10 s / 300 s timeouts, 6 transfers).
- `aura-store-notes::sync::schedule::next_pass`: textcat's retry policy.
  No request is retried on its own; the whole pass reruns after 250 ms
  for a conflict, missing object or failed transfer, after max(30 s, the
  poll interval) offline, after the poll interval for a refusal, and not
  at all after a sign-out (until sign-in) or a deleted library (that
  root).

##### Changed

- A sync pass ends at once when signed out, offline or its library is
  gone, instead of failing every remaining path; failed paths are typed
  (`Failure::Cloud` or `Failure::Local`), a file over the cloud's object
  limit fails without a request, and a pass cut short after saving a
  conflict copy reuses that copy instead of adding a second.

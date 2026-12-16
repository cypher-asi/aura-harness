### The public-guest IP limit keys on the socket peer

##### Fixed

- A guest could dodge the per-IP limit by sending its own
  `X-Forwarded-For`: the gateway took the header's left-most entry,
  which the client writes. The client IP is now the socket peer address
  (the server runs with connect info), and `X-Forwarded-For` is read
  only when `TRUSTED_PROXY_HOPS` is set, from the right, skipping that
  many proxy entries. `X-Real-IP` is no longer read.

##### Changed

- Deploys behind proxies must set `TRUSTED_PROXY_HOPS`, or every guest
  shares the proxy's address and one limit (on Vercel the bridge takes
  the address Vercel's edge sets instead).

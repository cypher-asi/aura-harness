### Clearer cloud machine errors

##### Changed

- `/cloud machines` and `/cloud destroy-machine` say at once that they
  asked aura-api, which can take up to 2 minutes, and that the answer
  comes in the chat; a request that can't reach the session says nothing
  was asked instead of doing nothing. Each request and how it ended is
  logged.
- `/cloud destroy-machine` on a machine the account doesn't list now says
  it is already gone, or exists without a reservation that only Aura
  support can clear, instead of "account machine not found".
- A cloud start whose readiness check can't reach the node says when the
  node's name resolved to a private or local address (a DNS block or
  captive filter on the network), when the name didn't resolve, or when
  the connection was refused, instead of a generic connectivity error.

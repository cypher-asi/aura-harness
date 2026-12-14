### Distinguish fleet outages from access denials

##### Fixed

- Temporary Boxd inventory failures return 503 so clients can retry the read. The server logs enrollment and inventory failures without exposing account details or provider responses to clients.

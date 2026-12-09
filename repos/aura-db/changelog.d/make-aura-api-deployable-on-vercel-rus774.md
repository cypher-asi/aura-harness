### A lazy pool for serverless hosts

##### Added

- `connect_lazy`: the pool `connect` makes, without the proving
  connection, so a serverless function's cold start costs no database
  round trip. Its connections are checked before each use, so one left
  idle while the function was frozen is replaced.

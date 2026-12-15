### Integration keys go to Postgres as the sealed file

##### Changed

- The integrations' copy in Postgres takes `integrations/secrets.sealed`
  as one row of its sealed bytes, as stored, instead of opening it into a
  row per integration. No plaintext key reaches the sync's buffers or
  `aura db verify`'s comparisons, a damaged copy still fails verify, and
  a credentials file that isn't sealed fails the pass. Rows copied the
  old way are deleted by the next pass.

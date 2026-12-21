### The changelog check follows the checkout under test

##### Fixed

- When two checkouts share a Cargo build cache, the harness checks the
  current checkout's release notes instead of the ones beside the sources
  that first built the test binary.

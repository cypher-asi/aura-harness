### The registry allocation budget no longer fails beside other tests

##### Fixed

- `registry_changes_allocate_little_with_200_agents` runs only when
  asked for, alone (`--features dhat-heap --lib -- --ignored
  registry_changes --test-threads 1`). dhat counts the bytes of every
  test running beside it, so `cargo test --all-features` failed it at
  random, measuring up to 100 KiB against its 64 KiB budget, where a
  registry change allocates 38 KiB on its own.

### Main's clippy gate passes again

##### Fixed

- `cargo clippy --workspace --all-targets -- -D warnings` is clean
  again: the hub's `take_mail` checks that mail stays with one user in
  a function of its own (`one_user`), under the 50-line limit, and the
  desktop's frame diff uses `as_chunks` instead of `chunks_exact`.

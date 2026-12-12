### Queue check tests cover the wasm32 lint

##### Fixed

- The queue_check tests run `.aura/queue-check.sh` with a stub `rustup`
  as well as the stub `cargo`, so they no longer depend on whether this
  machine has the wasm32 target. The toolchain-pin case expects the web
  client's wasm32 lint after the harness's build, and new cases cover
  when that lint runs, a missing target being added, and rustup failing
  to add it (exit 127).

# Development

## Everyday commands

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# After adding, removing or changing a dependency (CI fails until you do)
cargo hakari generate && cargo hakari manage-deps

# Invariant grep gate
bash scripts/check_invariants.sh

# No .rs file over 500 lines
bash scripts/check_file_size.sh

# Layer rule (no crate may depend on a higher layer)
cargo test -p aura --test it layer_boundary::

# Crates that build without RocksDB / LLVM
cargo check -p aura-core-types -p aura-core-modes -p aura-core-protocol -p aura-config -p aura-model

# Desktop app screens, rendered offscreen and saved as PNGs
AURA_DESKTOP_SNAPSHOTS=target/snapshots cargo test -p aura-desktop snapshot

# Desktop timings: boot, frames while streaming and typing, a swarm's second,
# a 2,000-message conversation and a long reply streaming after it, and a
# full TRACE scrolled and growing, its list drawn from its view and from the grid
cargo test --release -p aura-desktop -- --ignored --nocapture timings

# The same conversation and reply in the terminal UI alone
cargo test --release -p aura-ui-terminal -- --ignored --nocapture timings
# (its members_timings: a channel's MEMBERS with 24 and 48 members at work)

# Many agents at once: turns through the kernel and record store, and the
# terminal UI applying and drawing their streams
cargo test --release -p aura-agent --test many_agents_load -- --ignored --nocapture
cargo test --release -p aura-ui-terminal --test it ui_load:: -- --ignored --nocapture
```

`cargo clippy` runs every check `cargo check` does, so run one, not both. CI also builds with `--all-features`, which adds the TypeScript bindings export and runs aura-app's tests on mimalloc (`load-mimalloc` wins over `dhat-heap`, whose allocator lock hangs the terminal tests); you need it locally only when you change the wire types (see [Where to change things](#where-to-change-things)).

### Keeping builds fast

Cargo keeps one build of a crate per set of features, flags and dependencies, and rebuilds a crate and everything above it when any of those changes. So:

- Every crate depends on [`workspace-hack`](../workspace-hack/Cargo.toml), which [cargo-hakari](https://docs.rs/cargo-hakari) fills with every feature any crate turns on in a dependency. `cargo build`, `cargo test`, `cargo clippy` and `-p` runs then build each dependency one way and reuse each other's work. Install it with `cargo install cargo-hakari --locked`, and after a dependency change run `cargo hakari generate && cargo hakari manage-deps`.
- The crates the web client builds for `wasm32-unknown-unknown` (`aura-ui`, `aura-ui-wire` and the `aura-core-*` crates under them) depend on `workspace-hack` only off wasm32, under `[target.'cfg(not(target_arch = "wasm32"))'.dependencies]`, since much of what it unifies (tokio's full runtime, rustls, zstd) doesn't build there; their `use workspace_hack as _;` carries the same `cfg`. They name every feature they use themselves (`aura-ui` asks serde for `rc`), and native-only code in them, like the TERMINAL tab's live shell from `aura-exec-pty`, sits behind that `cfg`. The merge queue's build check lints them for wasm32: `cargo clippy --target wasm32-unknown-unknown -p aura-ui -p aura-ui-wire -- -D warnings`.
- Don't put test helpers behind a cargo feature. A feature only tests turn on is a second build of the crate and of every crate above it, and the build flips between them each time you go from `cargo test` to `cargo run`. Compile the helpers in and mark them `#[doc(hidden)]`, as `aura_store_db::FaultAt` is.
- Don't pass `--all-features` or set `RUSTFLAGS` for one command; either rebuilds the workspace, and again when you go back. Flags you always want belong in `~/.cargo/config.toml`.
- A crate's integration tests are modules of one binary, `tests/it/main.rs`, since every test binary links the crate and all of its dependencies again. Add a test file there as a module rather than directly under `tests/`, and run one file's tests with `cargo test -p <crate> --test it <file>::`. A crate with a single test file keeps it directly under `tests/` until a second one arrives. A test that swaps the global allocator to measure memory, like aura-ui-terminal's `tests/ui_memory.rs`, keeps a binary of its own, since every test in a binary allocates from the same heap.
- Every crate's `[lib]` sets `doctest = false`, so `cargo test` doesn't run rustdoc over crates with no examples to test. Only `aura-context-skills` and `aura-ui-terminal` keep doctests on; to give another crate an example that runs, delete its `doctest = false`. The binaries and the libraries without unit tests set `test = false`, so no empty test binary is linked for them.
- Each checkout builds into its own `target/`, so worktrees building at the same time don't wait on one lock or overwrite each other's builds, and a new checkout compiles every dependency once. To share compiled dependencies between checkouts, run `scripts/setup-sccache.sh` once per machine: it installs [sccache](https://github.com/mozilla/sccache), runs it as a user service and makes it cargo's compiler wrapper in `~/.cargo/config.toml`. Cursor's sandboxed terminal builds into a folder of its own under `/tmp` instead; allowlisting `cargo` in Cursor makes agent builds use the checkout's `target/`.
- `cargo build` and `cargo run` also build the desktop app, which the root package's default `desktop` feature brings in. When you don't need the window, `cargo run --no-default-features` leaves it out and `aura` runs the terminal UI: an edit to `aura-app` then rebuilds one crate fewer and links a smaller binary. Going back and forth between the two doesn't rebuild the crates they share.

`aura-store-db` keeps its runtime optimization but disables incremental
compilation in the dev profile (inherited by tests). Rust 1.90 produced
inconsistent cached object files for this crate: references to hidden LLVM
symbols no longer matched their definitions, and `cargo run` failed with
`rust-lld: error: undefined hidden symbol`. This is a compiler artifact
failure, consistent with [Rust's incremental linking issue](https://github.com/rust-lang/rust/issues/81280).
The profile change makes Cargo rebuild the affected crate automatically;
no full `cargo clean` is needed. Edits to the store rebuild that whole crate,
while other crates still compile incrementally. Avoid setting
`CARGO_INCREMENTAL=1` or `build.incremental = true` globally, since those
[override the per-crate setting](https://doc.rust-lang.org/cargo/reference/profiles.html#incremental).

### Profiling under load

The two load tests take their sizes from the environment:

- `AURA_LOAD_AGENTS` is the list of agent counts to run, for example `1,8,32,64`.
- `AURA_LOAD_STEPS` and `AURA_LOAD_RESULT_BYTES` set the tool steps in each agent's turn and the size of each result.
- `AURA_LOAD_FRAMES` sets the frames the UI is streamed for.

`many_agents_load` prints wall time, turn p50 and p99, iterations per second, CPU time and resident memory for each count. `ui_load` prints the time to apply a frame's commands, the time to draw it, and how many of 100 idle ticks still redrew. Compare a change against a run of the same command before it, on the same machine.

To see where the time goes, build the test once and run its binary under a sampling profiler:

```sh
cargo test --release -p aura-agent --test many_agents_load --no-run
perf record -g --call-graph dwarf -- target/release/deps/many_agents_load-<hash> --ignored --nocapture
perf report
# or, with cargo-flamegraph installed:
cargo flamegraph --test many_agents_load -p aura-agent -- --ignored --nocapture
```

`RUST_LOG=aura=debug` shows the kernel's and the loop's spans in the same run.

The desktop snapshot tests run the terminal UI in the window's shell, without a window, and draw whole screens (conversation, a working agent, the slash menu, dialogs) with the CPU rasterizer, so they run without a display or GPU. With `AURA_DESKTOP_SNAPSHOTS` set, each screen is saved as a PNG next to a `.txt` dump of its cells; without it they only check that something was drawn. With `AURA_DESKTOP_GPU=1`, on a machine with a graphics adapter, each screen is also drawn by the GPU and compared with the CPU's picture.

The side-panel screens (`shell/snapshot/panels.rs`: MEMBERS hovered and with a member's process shown over the chat, TRACE scrolled and under a notice, a narrow window; `shell/snapshot/panel_lists.rs`: CHANNELS hovered, with a channel dragged and scrolled, AGENTS and INTEGRATIONS under a menu, ARCHIVE's days and an agent's tree opened, KERNEL hovered, with a record shown over the chat and scrolled, FILES with a file shown and a folder opened, PROCESSES scrolled, and the lists with nothing in them; `shell/snapshot/panel_docs.rs`: POLICIES scrolled, HOST scrolled to its buttons and with one under the pointer, and a channel's INFO under the channel's menu; `shell/snapshot/panel_items.rs`: a channel's MEMBERS and HISTORY, MEMORY, WORKFLOWS and BENCH, each under the pointer; `shell/snapshot/panel_projects.rs`: PROJECTS, an agent under the pointer and a project's "+" under it; `shell/snapshot/panel_rest.rs`: INBOX under the pointer, REPO, TASKS and QUEUE) are each painted from their views, then again from a grid blanked under the panels, which must not change a pixel: the view is the picture. With `AURA_DESKTOP_SNAPSHOTS` set, each screen is still saved as a PNG next to a dump of its cells.

## CI gates

[`.github/workflows/`](../.github/workflows) runs, on every PR:

- `cargo fmt --check`, `cargo clippy` with warnings denied, and `cargo test --workspace --all-features`.
- `cargo check` on the MSRV (1.91), the whole workspace, and `aura` again without its `desktop` feature.
- `cargo deny check bans licenses sources`. Advisories are checked by `security.yml` instead, on pushes to main and weekly, so a new RustSec entry doesn't fail every PR.
- `cargo machete --skip workspace-hack` (cargo-machete 0.10 or newer) for unused dependencies.
- `cargo hakari generate --diff` and `cargo hakari manage-deps --dry-run`, which fail while `workspace-hack` is out of date.
- [`scripts/check_invariants.sh`](../scripts/check_invariants.sh), the invariant grep gate.
- [`scripts/check_file_size.sh`](../scripts/check_file_size.sh), the 500-line file limit.

Each invariant's enforcement (grep band or Rust test) is listed in [invariants.md](invariants.md#enforcement-map).

## Size limits

- No `.rs` file is over 500 lines, tests included; only the benchmark files under `evals/` are exempt. Split a long file into a module directory: `foo/mod.rs` plus one file per concern, with its tests in `tests.rs` or `tests/`, re-exporting what callers use so their paths stay the same.
- No function is over 50 lines. The workspace lints set `clippy::too_many_lines` for every crate and target, with the threshold in [`clippy.toml`](../clippy.toml), and CI denies the warning. Split a long function into named steps, and pass a struct rather than allowing `clippy::too_many_arguments`.

## Where to change things

- Adding a crate: put it in `crates/<layer>/`, name it `aura-<layer>-<part>`, add a `//! Layer: <layer>` tag to its `lib.rs`, give its `Cargo.toml` a `[lib]` with `doctest = false` (unless its docs carry examples that should run), and add it to `[workspace].members` in [`Cargo.toml`](../Cargo.toml) with the rest of its layer, then run `cargo hakari manage-deps` to give it its `workspace-hack` line. A crate whose only workspace dependency is `workspace-hack` also needs `use workspace_hack as _;` in its `lib.rs`: nothing else makes rustc resolve that crate, so cargo's `unused_dependencies` lint warns about it (see `aura-core-modes`). Path dependencies within a layer are `../aura-…`; across layers they are `../../<layer>/aura-…`. Only surface crates, which are named after what you run, need an entry in `KNOWN_CRATES` in [`tests/it/layer_boundary.rs`](../tests/it/layer_boundary.rs). See [architecture.md](architecture.md#naming).
- Adding a tool: classify it in the mode gate table ([`mode_gate.rs`](../crates/agent/aura-agent-kernel/src/policy/check/mode_gate.rs)); [`mode_gate_catalog.rs`](../crates/engine/aura-engine/tests/mode_gate_catalog.rs) fails until you do.
- Changing the wire types: update [`aura-core-protocol`](../crates/core/aura-core-protocol), regenerate the TypeScript bindings with `cargo test -p aura-core-protocol --features typescript export_typescript_bindings`, and land the matching change in `aura-os`.
- Release notes: add one file per change in [`changelog.d/`](../changelog.d/README.md), named after your branch's last segment (`changelog.d/fix-scroll-rus12.md`), with the entry as it would read under `## [Unreleased]`. Don't edit [`CHANGELOG.md`](../CHANGELOG.md) directly: every parallel branch's entry used to collide at its top, and `git_ship` now refuses such a push. Keep each entry in one place: `aura changelog --check` fails when a fragment's entry is also under `[Unreleased]` in `CHANGELOG.md` (a direct merge or a hand-resolved conflict can put one back), and so does `tests/it/changelog_fragments.rs`, which the merge queue's tests run. At release time, `aura changelog` previews the entries and `aura changelog --write` puts them into `CHANGELOG.md` and deletes the fragments; both refuse a duplicate.

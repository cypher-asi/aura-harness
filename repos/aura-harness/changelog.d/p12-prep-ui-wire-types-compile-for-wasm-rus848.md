### UI and wire types build for wasm32

##### Changed

- `aura-ui` and `aura-ui-wire` build for `wasm32-unknown-unknown`, the
  groundwork for the web client (P12). `aura-exec-pty` and the TERMINAL
  tab's live shell (`TerminalUpdate::Attach`) are native only, and these
  crates and the `aura-core-*` crates under them depend on
  `workspace-hack` only off wasm32. The desktop and terminal apps are
  unchanged.
- The merge queue's build check lints both crates for
  `wasm32-unknown-unknown` whenever it checks either, so native-only code
  can't creep back in.

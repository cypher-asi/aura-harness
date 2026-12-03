---
name: Split aura-desktop shell/mod.rs under 500 lines
overview: Move the power-menu exit code and the alert raising out of `shell/mod.rs` into two new sibling files so it drops from 513 lines to about 475, with no behaviour change.
created_at: 2026-12-02T21:31:21Z
author: 33d6eef50479ec5420a5342a222576244474a5995e7d5ef090530f122645ef47
model: claude/claude-opus-5-5
machine: aura-rus243-33d6
todos:
- id: power
  content: Move power_exit and note_power_exit into shell/power.rs
  status: pending
- id: alerts
  content: Move raise_alerts into shell/alerts.rs
  status: pending
- id: mods
  content: Declare mod alerts and mod power in shell/mod.rs
  status: pending
- id: checks
  content: Run fmt check, clippy -D warnings, aura-desktop tests, file-size check
  status: pending
- id: ship
  content: Add changelog fragment and git_ship
  status: pending
---

# Split aura-desktop shell/mod.rs under 500 lines

Move the power-menu exit code and the alert raising out of `shell/mod.rs` into two new sibling files so it drops from 513 lines to about 475, with no behaviour change.

## Todos

- [ ] Move power_exit and note_power_exit into shell/power.rs
- [ ] Move raise_alerts into shell/alerts.rs
- [ ] Declare mod alerts and mod power in shell/mod.rs
- [ ] Run fmt check, clippy -D warnings, aura-desktop tests, file-size check
- [ ] Add changelog fragment and git_ship

<!-- end of generated header: edit below -->

## Why main fails

`repos/aura-harness/crates/surface/aura-desktop/src/shell/mod.rs` is 513 lines after the power-menu merge, and `bash repos/aura-harness/scripts/check_file_size.sh` rejects anything over 500. `shell/` is already a module directory, so the fix is to move two self-contained concerns into new sibling files next to `pacing.rs`, `signals.rs` and the rest. The diff only moves code. RUS237 is editing tab-icon drawing elsewhere in the desktop, so nothing outside `shell/mod.rs` and the two new files changes.

## What moves

- **`shell/power.rs`** gets `Shell::power_exit` (still `pub const fn`) and `Shell::note_power_exit`, which becomes `pub(super) fn` so `take_effects` in `mod.rs` can still call it. It opens with a short `//!` doc saying how a tab's power menu ends the window, and imports `super::{Effect, Shell}` and `aura_ui_terminal::PowerExit`.
- **`shell/alerts.rs`** gets `Shell::raise_alerts`, as `pub(super) fn`, because both `commands` in `mod.rs` and `advance` in `pacing.rs` call it. It imports `super::{Effect, Shell}`.
- `mod.rs` gains `mod alerts;` and `mod power;` in the existing alphabetical list. `PowerExit` stays imported there because the `power_exit` field still uses it. The `power_exit` field, `take_effects` and the doc comments stay as they are.

That takes about 40 lines out and adds 2, leaving `mod.rs` near 475 lines and room for the next small change. Method bodies and doc comments are copied word for word.

## Checks

Run these from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-desktop`
- `bash scripts/check_file_size.sh`

Then add `changelog.d/split-aura-desktop-shell-mod-rs-under-50-rus243.md` with one line saying the move changes no behaviour, and call `git_ship`.

## About the merge queue

`.aura/merge-queue.toml` runs `bash .aura/queue-check.sh build|test`. That script only runs cargo build and test for the crates a change touches, and never calls `check_file_size.sh`. The file-size gate runs in GitHub Actions (`.github/workflows/invariants.yml`), not in the queue. So queued branches won't be held by it, but main stays red in CI until this lands.

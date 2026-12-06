---
name: 'Agents tab: runner rows show name and code only'
overview: 'Finish the runner-row cleanup on the still-queued branch: with "Ready on" gone, also drop the lone cloud mark, so an idle or starting runner row is just dot, name and code. Trouble stays visible in red.'
created_at: 2026-12-05T20:32:16Z
author: c0325ec12a73a143191aded2898d061b4685c82ec7f0374de92697d0f4ebb3d1
model: claude/claude-opus-5-5
machine: aura-rus478-c032
todos:
- id: roster-cloud
  content: Drop the cloud mark when a programmed instance row has nothing to say (roster.rs)
  status: pending
- id: roster-test
  content: 'Add a roster test: idle cloud runner row shows name, code and dot only'
  status: pending
- id: gates
  content: Run fmt, clippy, tests for touched crates and the file-size check
  status: pending
- id: ship2
  content: Update the changelog fragment and git_ship
  status: pending
---

# Agents tab: runner rows show name and code only

Finish the runner-row cleanup on the still-queued branch: with "Ready on" gone, also drop the lone cloud mark, so an idle or starting runner row is just dot, name and code. Trouble stays visible in red.

## Todos

- [ ] Drop the cloud mark when a programmed instance row has nothing to say (roster.rs)
- [ ] Add a roster test: idle cloud runner row shows name, code and dot only
- [ ] Run fmt, clippy, tests for touched crates and the file-size check
- [ ] Update the changelog fragment and git_ship

<!-- end of generated header: edit below -->

## Where things stand

Branch `aura/agents-tab-drop-routine-runner-text-rus478` (in the merge queue, not merged yet) already empties a runner instance's `title` while its cloud runner is idle or starting, so `Ready on <machine>` and `Starting its cloud runner` are gone from AGENTS. But `instance_item` in `crates/ui/aura-ui-terminal/src/renderer/agents/roster.rs` still prefixes a cloud instance's detail with the cloud mark, so such a row shows `☁` alone. COO2's assignment asks for name and code only, dot kept. This is the same task, so it continues on the same branch and ships again (git_ship moves it to a fresh branch if the first one merged meanwhile).

## The change

- In `instance_item`, build the detail from what the instance says (error, else title). When that is empty, the row has no detail at all: no cloud mark. When there is something to say, keep the cloud mark before it as today.
- The desktop app draws the same `roster_list`, so the desktop gets the same rows; no desktop-specific code changes. MEMBERS rows and other members' placement marks use other code paths and are untouched.

## Decisions

- **Bad states stay visible, compactly.** A stuck runner (unreachable, can't start, in trouble, silent run) keeps its red dot, its name in red and its reason as the row's detail after the cloud mark, because that is the one thing the user must act on. A stopped runner keeps its hollow dot. Full detail stays in the instance panel (State, Where, Now, Error, RECENT).
- **Real work stays on the row.** Merges under test, holds and queued counts, `Landing on ...`, sleep and `On this computer` are still said; only the routine up/starting text and its lone cloud are dropped.

## Tests

- In `renderer/tests/programmed_agents.rs`, add a test with an idle cloud runner whose title is empty: its row holds its name and `MRU1` but no `☁` and no `Ready on`, and keeps its dot. The existing test keeps asserting a stuck runner shows its cloud and reason.
- Gates from `repos/aura-harness`: `cargo fmt --all -- --check`, `cargo clippy -p aura-ui-terminal -p aura-app -p aura-ui --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal`, `cargo test -p aura-app --lib programmed::`, `cargo test -p aura-desktop programmed`, `bash scripts/check_file_size.sh`.
- Extend the existing changelog fragment to mention the cloud mark, then `git_ship`.

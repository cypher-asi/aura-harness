---
name: Absolute member worktree paths and repair of misplaced worktrees
overview: Make the data directory and every member worktree path absolute before git runs or a folder is stored, anchor relative folders already in the registry, and teach the worktree repair to move a member's worktree back from where an older build's git put it.
created_at: 2026-12-03T19:54:37Z
author: 62dcb8504959580dcf510c5ba5a6b664ea6e7fa257f456f4764fe1685d705903
machine: local
todos:
- id: checkout
  content: Make the workspace root its own git checkout on aura/fix-member-worktree-paths-rus298 from origin/main
  status: completed
- id: abs-data-dir
  content: Make session and headless data_dir absolute
  status: completed
- id: abs-worktree
  content: Add absolute_in and resolve the worktree path in provision_member_worktree(_from)
  status: completed
- id: anchor
  content: Add anchor_relative_folders and call it after AgentRegistry::open
  status: completed
- id: move-back
  content: Move a misplaced member worktree back in add_worktree via git worktree list/move; update module docs
  status: completed
- id: tests
  content: Add member, member_repo and opening tests for relative data dir and misplaced repair
  status: completed
- id: checks
  content: Run fmt, clippy -D warnings and the aura-app tests; add changelog entry
  status: completed
- id: ship
  content: Ship via git_ship from the own checkout, else push and gh pr create; report
  status: completed
---

# Absolute member worktree paths and repair of misplaced worktrees

Make the data directory and every member worktree path absolute before git runs or a folder is stored, anchor relative folders already in the registry, and teach the worktree repair to move a member's worktree back from where an older build's git put it.

## Todos

- [x] Make the workspace root its own git checkout on aura/fix-member-worktree-paths-rus298 from origin/main
- [x] Make session and headless data_dir absolute
- [x] Add absolute_in and resolve the worktree path in provision_member_worktree(_from)
- [x] Add anchor_relative_folders and call it after AgentRegistry::open
- [x] Move a misplaced member worktree back in add_worktree via git worktree list/move; update module docs
- [x] Add member, member_repo and opening tests for relative data dir and misplaced repair
- [x] Run fmt, clippy -D warnings and the aura-app tests; add changelog entry
- [x] Ship via git_ship from the own checkout, else push and gh pr create; report

<!-- end of generated header: edit below -->

## What goes wrong today

`session::opening::data_dir` defaults to the relative `./aura_data`, and `open_workspace` hands it to `AgentRegistry::open` as is. `isolation::member::member_worktree_path` joins `worktrees/<hex>` onto it, and `add_worktree` passes that relative path to `git worktree add` with `current_dir(top)`. Git therefore makes the worktree under the repo top (`/home/n3o/code/aura-harness/aura_data/worktrees/<hex>`), while the app stores the relative folder and resolves it from its own working directory (`repos/aura-harness`). That folder has no `.git`, so every tool and `git_ship` walks up into the user's shared checkout on main.

My own checkout shows it: `git rev-parse --show-toplevel` from my workspace root prints `/home/n3o/code/aura-harness` on `main`, and my real worktree sits at `/home/n3o/code/aura-harness/aura_data/worktrees/62dcb850…`, outside my sandbox (writes there are denied).

The #429 repair (`event_loop/agents/worktrees.rs`, `session_folder` and `restore`, through `provision_member_worktree`) cannot fix such a member: once data paths are absolute, a stored relative folder is not recognised as a member worktree at all, and even when it is, `git worktree add <right path> <branch>` fails because the branch is still checked out in the misplaced worktree, which `worktree prune` keeps since its folder exists.

## Fix 1: absolute paths at the boundary

- In `crates/surface/aura-app/src/session/opening.rs`, `data_dir` returns an absolute path (`std::path::absolute`, falling back to the path as given), so `./aura_data` becomes `<launch dir>/aura_data`. Everything built from it (registry, worktrees, store) is absolute.
- In `crates/surface/aura-app/src/headless/mod.rs`, `data_dir` joins `AURA_DATA_DIR` onto the workspace root, so a relative env value is anchored too.
- In `isolation/member.rs`, add `absolute_in(base, path)`: the path when absolute, else `base.join(path)` with `.` components dropped. `provision_member_worktree` resolves `worktree` against the process's working directory before any git command, through an inner `provision_member_worktree_from(app_dir, …)` that tests call with an explicit app directory (tests must not change the process cwd). `member_folder` therefore always returns, and join stores, an absolute folder.

## Fix 2: anchor folders already stored relative

Members created by older builds have `folder = ./aura_data/worktrees/<hex>/…` in the registry. Add `anchor_relative_folders(registry, root)` in `session/opening.rs`: for every agent whose own `folder` is relative, `set_folder` it to `absolute_in(root, folder)`, which is exactly where the app's tools were already resolving it. Errors are logged, not fatal. Call it in `open_workspace` right after `AgentRegistry::open` (and in headless after its registry opens). After this, `is_member_worktree` and `member_worktree_root` compare absolute paths against the absolute data dir, so `session_folder` and `restore` see these members' folders lack a `.git` and run the repair.

## Fix 3: repair moves a misplaced worktree back

In `add_worktree` (member.rs), after `clear_stray` (which already moves the wrong folder's files aside to `<hex>.stray-<secs>`, deleting nothing) and `worktree prune`, look up which registered worktree has the member's branch checked out, by parsing `git worktree list --porcelain`.

- When one exists at another path, is a linked worktree (its `.git` is a file) and has the same folder name (the agent hex), it is this member's worktree made in the wrong place: `git worktree move <found> <worktree>`, log a warning, then `check_own_top`. Uncommitted work and the branch move with it.
- When the branch is checked out somewhere that is not such a worktree (for example the user's main checkout), fail with a clear `IsolationError::Git` naming that path, and touch nothing.
- Otherwise add the worktree as today.

Update the module docs' invariant section to describe absolute paths and the move. A known gap stays: archiving a misplaced member that never opened a session finds no `.git` at its folder and leaves the old worktree; restoring or opening it moves it back.

## Tests

- `isolation/member/tests.rs`: a relative data dir (`aura_data`) with the app directory a subfolder of the repo top makes the worktree under the subfolder, returns an absolute folder with its own `.git` whose `--show-toplevel` is itself, and creates nothing under `<top>/aura_data` (fails without fix 1).
- `isolation/member/tests.rs`: a member worktree git made under `<top>/aura_data/worktrees/<hex>`, with a commit and an uncommitted file, plus a stray folder at the right path, is moved to the right path by `provision_member_worktree`; the old path is gone, the uncommitted file is kept, the stray files sit in `<hex>.stray-*`, and the branch is registered once (fails without fix 3).
- `isolation/member/tests.rs`: a branch checked out in the main worktree makes provisioning fail without moving anything.
- `event_loop/channels/tests/member_repo.rs`: a channel member whose worktree was moved elsewhere (simulating the old build) and whose stored folder is an empty folder gets it back from `session_folder`, on its branch, as its own top.
- `session/opening/tests.rs`: `anchor_relative_folders` turns a relative stored folder into `root.join(…)` and leaves absolute ones alone; `data_dir`'s helper returns an absolute path for `./aura_data`.

## How I build and ship without the shared checkout

My tool root is not a git checkout, so `git_start_task` and `git_ship` would act on the user's shared checkout on main. I will not call them while that is so. Instead I make my workspace root a checkout of its own: `git init`, borrow objects through `.git/objects/info/alternates` pointing at `/home/n3o/code/aura-harness/.git/objects` (avoids a 4.5 GB fetch), add `origin` as `https://github.com/cypher-asi/aura-harness`, fetch `main`, and check out `aura/fix-member-worktree-paths-rus298` from `origin/main` (56b3db28), keeping the existing `.aura/plans` file. I confirm `git rev-parse --show-toplevel` is my workspace root before any commit.

Checks, from `repos/aura-harness`: `cargo fmt --all --check`, `cargo clippy -p aura-app --all-targets -- -D warnings`, `cargo test -p aura-app isolation::member`, `cargo test -p aura-app member_repo`, `cargo test -p aura-app session::opening`. Changelog entry: `repos/aura-harness/changelog.d/fix-member-worktree-paths-rus298.md`.

Shipping: once the root is its own checkout, try `git_ship`; if it fails or reports acting anywhere but my clone, `git push origin aura/fix-member-worktree-paths-rus298` (gh credential helper) and `gh pr create --base main`. The report says which way it shipped.

## Decisions

- Worktrees live under the absolute data dir (`<launch dir>/aura_data/worktrees`), the folder the app already expected; misplaced ones are moved there rather than the registry being repointed at them, so archive and restore keep working on one location.
- Relative stored folders are anchored to the launch directory, matching how the app resolved them before.
- Recovery uses `git worktree move` so uncommitted work survives; anything not clearly the member's own worktree is left alone with an error.

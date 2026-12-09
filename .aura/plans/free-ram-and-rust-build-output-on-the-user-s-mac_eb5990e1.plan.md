---
name: Free RAM and Rust build output on the user's machine
overview: Free about 9 GB of RAM by clearing stale cargo target folders from /tmp (a RAM-backed tmpfs) and about 215 GB of disk by deleting incremental caches and idle worktree build output, without touching the hub, running builds, source or git data.
created_at: 2026-12-09T06:05:00Z
author: 81f1a8a1958d9a3d9cca61dc25355ac74ecae355d5693df73b74e13901abfaad
machine: local
todos:
- id: baseline
  content: Record free -h, df -h / /tmp and top-10 RSS processes; confirm no cargo/rustc running
  status: completed
- id: tmp-targets
  content: Delete stale cargo target dirs in /tmp (zid-*, p5-native, vercel-smoke target, zid-review/target, rus293-landing/target) and old /tmp/.tmp* dirs
  status: completed
- id: checkout-incremental
  content: 'Delete incremental caches in user checkout (BLOCKED: agent sandbox has no write access to the checkout; commands handed to user)'
  status: cancelled
- id: worktree-targets
  content: 'cargo clean idle worktrees (BLOCKED: other worktrees are read-only to this agent''s sandbox; commands handed to user)'
  status: cancelled
- id: aura-eval-targets
  content: 'Remove ~/.aura eval target dirs (BLOCKED: ~/.aura is read-only to this agent''s sandbox; commands handed to user)'
  status: cancelled
- id: after-report
  content: Record after numbers and report RAM/disk freed, what was removed, and what was left alone
  status: completed
---

# Free RAM and Rust build output on the user's machine

Free about 9 GB of RAM by clearing stale cargo target folders from /tmp (a RAM-backed tmpfs) and about 215 GB of disk by deleting incremental caches and idle worktree build output, without touching the hub, running builds, source or git data.

## Todos

- [x] Record free -h, df -h / /tmp and top-10 RSS processes; confirm no cargo/rustc running
- [x] Delete stale cargo target dirs in /tmp (zid-*, p5-native, vercel-smoke target, zid-review/target, rus293-landing/target) and old /tmp/.tmp* dirs
- [-] Delete incremental caches in user checkout (BLOCKED: agent sandbox has no write access to the checkout; commands handed to user)
- [-] cargo clean idle worktrees (BLOCKED: other worktrees are read-only to this agent's sandbox; commands handed to user)
- [-] Remove ~/.aura eval target dirs (BLOCKED: ~/.aura is read-only to this agent's sandbox; commands handed to user)
- [x] Record after numbers and report RAM/disk freed, what was removed, and what was left alone

<!-- end of generated header: edit below -->

## What the machine looks like now

RAM is 30 GiB with 26 GiB used, 4.5 GiB available and no swap. The largest single process is the Aura hub (`repos/aura-harness/target/debug/aura`, PID 1978049, about 1.5 GB), followed by Brave renderers. No cargo, rustc, rust-analyzer, linker or test binary is running right now, so there are no runaway build processes to stop.

The real memory hog is `/tmp`. It is a tmpfs, so its files live in RAM: it holds 11 GB, which shows up as the 11 GiB "shared" in `free`. About 9 GB of that is stale cargo target folders from zid work: `/tmp/zid-target` 4.8G, `zid-target-min` 1.9G, `zid-review/target` 1.3G, `zid-probe-target` 363M, `vercel-smoke.W352xQ/target` (most of 364M), `zid-msrv-target` 207M, `p5-native` 153M and `zid-target-asm` 125M. Clearing these is the memory win.

Disk is 910G used on `/`. The Rust build output breaks down like this:

| Location | Size | What it is |
|---|---|---|
| `repos/aura-harness/target/debug/incremental` | 120G | incremental cache |
| `repos/aura-harness/target/cloud/cloud-dev/incremental` | 38G | incremental cache |
| `aura_data/worktrees/4b9c4426…/target` | 53G | worktree build, idle for over 2 hours |
| `repos/aura-gateway/target` | 4.9G | user checkout build |
| `aura_data/worktrees/a0d8a333…/target` and `ba4f087a…/target` | 4.2G | touched in the last 2 hours, may be live |
| `aura_data/worktrees/4300f096…/target` | 545M | idle worktree build |
| `~/.aura/evals/work/*/target` and `~/.aura/compare/*/*.tmp/target` | 1.9G | old eval scratch builds |
| `~/.cargo/registry` | 3.0G | download cache, small enough to keep |

## How the cleanup runs

There are no repo changes, so nothing gets committed or shipped. Every step is a delete of build output or temp files. Each delete first re-checks that no cargo or rustc process is running (`pgrep -x cargo`, `pgrep -x rustc`). Deletes inside a cargo target folder also take cargo's own build lock with `flock -n <target>/<profile>/.cargo-lock` (cargo locks that file with flock while it builds), so a build that starts mid-cleanup can't race us. If the lock is held, that folder is skipped and listed.

- **Baseline.** Record `free -h`, `df -h / /tmp` and the top 10 processes by RSS.
- **/tmp (RAM).** Remove the stale target folders listed above with `rm -rf`. Each one is checked first: it must hold a `CACHEDIR.TAG` or be a `target` dir, and nothing in it may have been modified in the last 10 minutes. In the source checkouts `/tmp/zid-review` (which has uncommitted files) and `/tmp/rus293-landing`, only `target/` is removed. Also remove the 451 empty `/tmp/.tmp*` tempfile leftovers older than a day; they're tiny, but they're Rust test litter.
- **User checkout (disk).** Delete only `target/debug/incremental` and `target/cloud/cloud-dev/incremental` under `repos/aura-harness`, and `target/debug/incremental` under `repos/aura-gateway`. The binaries, deps and build-script output stay, so the running hub, `zid-server` and the user's `target/debug/aura` launch keep working. The next build only recompiles the workspace crates, not every dependency. A full `cargo clean` here was rejected: it would delete the hub binary on disk and force a 30-plus-minute rebuild of every dependency.
- **Agent worktrees (disk).** Run `cargo clean` in worktrees `4b9c4426…` and `4300f096…`, falling back to `rm -rf target` under the lock if cargo can't load the workspace. Both have been idle for over 2 hours. Worktrees `a0d8a333…` and `ba4f087a…` are only cleaned if their targets still show no writes in the last hour when we get there. Otherwise they're left alone and listed.
- **Aura eval scratch (disk).** Remove `target` folders under `~/.aura/evals/work/*/` and `~/.aura/compare/*/*.tmp/` that haven't been modified in the last hour. Only the `target` folders go; the eval checkouts and `.git` dirs stay.
- **After.** Record the same `free`, `df` and top-RSS numbers and report the differences.

## What stays untouched

- The hub (PID 1978049), its launcher (1966700) and its child `zid-server` (2875736) all stay. So does the stopped `target/debug/aura` job (PID 3774665, state T, 14 MB) in the user's terminal, which is theirs to resume or end. Brave, 1Password, ChatGPT and Signal are user apps.
- `/tmp/cursor-sandbox-cache` (1.1G of RAM) and `/tmp/nativepg.7xX2pT` (a test Postgres data dir) are not Rust output, so they stay and get listed.
- `~/.aura/compare` is about 46G of eval checkouts, `.git` objects and fixtures. That's source and git data, so only its `target` dirs go. It's listed as a large candidate for the user to delete themselves.
- `~/.rustup` (7.1G of toolchains), `~/.cargo/registry` (3G) and other projects' `target/` folders outside aura-harness (zauth, zero-os, machina-2 and others) are out of scope. They're listed with sizes.
- No git command touches any checkout or worktree. Nothing runs with sudo, and swap, sysctl and the page cache are left alone.

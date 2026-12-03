---
name: Agent workspaces of their own, one merge queue per repo
overview: Make every local member's workspace a real git worktree (and repair one that lost its .git), have the commit tools refuse the user's own checkout and the queue target, and key the hub's merge queues by the repo's origin so a separate clone shares its repo's one queue and cloud runner. The landing lease already allows takeover of an expired lease; add regression tests and stop an unreadable lease record from wedging it.
created_at: 2026-12-03T17:19:12Z
author: d0ec66205b259c60e9429d314ca6b2dd5d02990e4ffdeb3cc4bf4a4e94e0f869
model: claude/claude-opus-5-5
machine: aura-rus292-d0ec
todos:
- id: start
  content: git_start_task; fetch the two RUS271 branches and confirm neither carries the clone-queue fix
  status: pending
- id: member-repair
  content: 'isolation/member.rs: move strays aside, prune, add, verify top; member_worktree_root, shared_checkouts; Result from member_folder'
  status: pending
- id: session-folder
  content: agents/worktrees.rs session_folder + restore on missing .git; use it in open_registered and open_instance (after join); no create_dir_all for member worktrees
  status: pending
- id: join-fail
  content: 'channels/join.rs: add_agent_placed fails when no worktree can be made; join path warns'
  status: pending
- id: git-guard
  content: 'aura-exec-tools: CheckoutGuard, NotOwnCheckout/SharedCheckout errors, checks in the five git tools, ToolConfig field'
  status: pending
- id: guard-wire
  content: 'harness/kernel.rs: set checkout_guard for channel agents from project repo tops'
  status: pending
- id: origin-key
  content: 'aura-exec-merge-queue forge/origin.rs: origin_key and origin_key_of with tests'
  status: pending
- id: queue-share
  content: 'factory/repos.rs + service.rs + coordinators/reports: queue_repo, origin-aware lookup, alias, channels_on/coordinators_on by origin'
  status: pending
- id: lease
  content: 'lease.rs: unreadable record expires at commit time + ttl; move unit tests to lease/tests.rs'
  status: pending
- id: tests
  content: 'Add tests: member repair, session_folder, spawn worktree, git guard, channel_queue_clone, lease takeover'
  status: pending
- id: docs
  content: Update software-factory.md (Decisions), merge-queue-runner.md, invariants.md/check_invariants comment; changelog fragment
  status: pending
- id: verify-ship
  content: cargo fmt, clippy, tests for the three crates, file size and invariants scripts; git_ship; report to COO2
  status: pending
---

# Agent workspaces of their own, one merge queue per repo

Make every local member's workspace a real git worktree (and repair one that lost its .git), have the commit tools refuse the user's own checkout and the queue target, and key the hub's merge queues by the repo's origin so a separate clone shares its repo's one queue and cloud runner. The landing lease already allows takeover of an expired lease; add regression tests and stop an unreadable lease record from wedging it.

## Todos

- [ ] git_start_task; fetch the two RUS271 branches and confirm neither carries the clone-queue fix
- [ ] isolation/member.rs: move strays aside, prune, add, verify top; member_worktree_root, shared_checkouts; Result from member_folder
- [ ] agents/worktrees.rs session_folder + restore on missing .git; use it in open_registered and open_instance (after join); no create_dir_all for member worktrees
- [ ] channels/join.rs: add_agent_placed fails when no worktree can be made; join path warns
- [ ] aura-exec-tools: CheckoutGuard, NotOwnCheckout/SharedCheckout errors, checks in the five git tools, ToolConfig field
- [ ] harness/kernel.rs: set checkout_guard for channel agents from project repo tops
- [ ] aura-exec-merge-queue forge/origin.rs: origin_key and origin_key_of with tests
- [ ] factory/repos.rs + service.rs + coordinators/reports: queue_repo, origin-aware lookup, alias, channels_on/coordinators_on by origin
- [ ] lease.rs: unreadable record expires at commit time + ttl; move unit tests to lease/tests.rs
- [ ] Add tests: member repair, session_folder, spawn worktree, git guard, channel_queue_clone, lease takeover
- [ ] Update software-factory.md (Decisions), merge-queue-runner.md, invariants.md/check_invariants comment; changelog fragment
- [ ] cargo fmt, clippy, tests for the three crates, file size and invariants scripts; git_ship; report to COO2

<!-- end of generated header: edit below -->

## What I found

Nothing to build on: origin's 45 branches have none for clone queue sharing, and the stranded edits only exist in the user's checkout. The two RUS271 branches (`aura/live-queue-tab-rus271`, `aura/queue-tab-shows-runner-test-2-rus271`) are about the QUEUE tab. Step one of the build fetches both and diffs them against main, just in case. If either touches `factory/repos.rs` or `factory/service.rs` with this fix, I build on it. Otherwise I start fresh. The stranded edits in the user's checkout are made obsolete by this branch and can be discarded.

### Why member workspaces end up without a `.git`

Member worktrees live at `<data dir>/worktrees/<agent hex>` (`isolation/member.rs`). The user runs the app with `aura_data` inside the checkout, so git in a folder without `.git` there walks up to `/home/n3o/code/aura-harness/.git` on `main`. Four paths lead there:

- **The app re-creates the folder empty.** Archiving a member removes its worktree (`agents/worktrees.rs::release`). Later, two things re-create the folder empty: `send_sandbox_root` in `agents/activate.rs` (just viewing the archived agent calls `create_dir_all`), and `Sandbox::new` (which creates a missing root).
- **Restore never repairs it.** `restore` only adds a worktree back when the folder is missing (`!worktree.exists()`). Once the empty folder exists, the worktree never comes back, and work sent to the archived member (`bring_back_for_work`) runs there.
- **A failed remove leaves a partial folder.** `git worktree remove` can fail midway and leave a folder without `.git`. That folder is never repaired either, and `provision_member_worktree` can't add a worktree into a non-empty folder.
- **A spawned member's first session uses the coordinator's folder.** In `subagents/spawn.rs::open_instance`, the session folder is read before `join_or_warn` gives the new member its worktree. So that session (often its whole life until restart) runs in the coordinator's folder, which is the user's checkout. That fits other agents' uncommitted work piling up there.

The git tools already set `GIT_CEILING_DIRECTORIES` (`git_tool/executor.rs`), so `git_ship` in a folder without `.git` fails with a vague "not a git repository". Nothing stops them working in the user's checkout itself, though. And `run_command git ...` in such a folder reaches the user's checkout freely.

### Why a clone opened a second queue

`QueueService` (`factory/service.rs`) keys queues by the repo's common git dir. A separate full clone has its own, so a push from it opened a second queue. That queue got a second `RunnerHook` with a different lease owner (`hub_owner` hashes the common dir), and it started the runner again with a fresh token every two minutes. That is the 401 storm.

### The lease

`RemoteLease::next_epoch` (`aura-exec-merge-queue/src/lease.rs`) already takes over a lease from another owner once it has expired, plus the 2-minute skew. This holds for the runner and for a hub whose gate is open, and `tests/it/lease.rs` covers it. The one case that wedges it for good is a lease ref whose commit message isn't a `LeaseRecord`. `read()` then returns `Corrupt`, so `claim()` returns `Unknown` forever and nobody can ever take it.

## Fix 1: every member workspace is a real worktree

The changes are in `crates/surface/aura-app`.

- **`isolation/member.rs`, `provision_member_worktree`:** when the worktree has no `.git`, deal with what is there first.
  - An empty folder is removed. One with files is renamed aside to `<worktrees>/<hex>.stray-<unix secs>`, so nothing is deleted, with a warning logged.
  - Then run `git worktree prune` in the repo top, so a stale registration of that path and its branch is dropped, and add the worktree.
  - After adding, check that `git rev-parse --show-toplevel` in the worktree equals the worktree itself, and return `IsolationError::Git` if it doesn't.
  - Move `worktree_root` here from `agents/worktrees.rs` as `member_worktree_root`.
  - Add `shared_checkouts(folders)`, which maps project folders to their repo tops (nearest ancestor holding `.git`).
  - Update the module doc: the list of git commands and the repair.
- **`agents/worktrees.rs`, new `pub(crate) fn session_folder(hub, agent) -> Result<Option<PathBuf>, String>`:**
  - It returns `registry.project_folder(agent)`.
  - When that folder is a member worktree whose `.git` is missing, it provisions it again first. It uses the owner's branch (`member_branch` of the agent the worktree hex names, else this agent) and the owner's project folder.
  - It reads the registry, drops the lock, then runs git. The fast path is a single `exists()` check.
  - It fails with a clear message instead of handing back a folder without `.git`.
  - It is re-exported from `agents/mod.rs`.
- **`restore`:** re-add when `worktree.join(".git")` is missing, not only when the folder is.
- **`agents/activate.rs`:** `open_registered` uses `session_folder`. `send_sandbox_root` no longer creates a missing member worktree folder.
- **`subagents/spawn.rs::open_instance`:** read the folder through `session_folder` after `join_or_warn`, so a new member's first session runs in its own worktree.
- **`channels/join.rs`:** `member_folder` returns `Result<Option<PathBuf>, IsolationError>`.
  - `add_agent_placed` (manage_members) fails with "could not give the new member a worktree of its own", rather than quietly sharing the user's checkout.
  - The spawn join path keeps warning and sharing the folder, because the guard below makes that safe.

## Fix 1b: the commit tools refuse the user's checkout and the target

The changes are in `crates/exec/aura-exec-tools/src/git_tool`.

- **New `checkout.rs`** with `pub struct CheckoutGuard { pub shared: Vec<PathBuf> }` and two checks:
  - `check_workspace` always refuses a workspace without its own `.git`, with new error `GitToolError::NotOwnCheckout`. Under a guard, it also refuses a workspace that is one of `shared` (canonical paths compared), with new error `GitToolError::SharedCheckout`. Both messages say nothing was committed, pushed or branched, and what to do.
  - `check_commit_branch` applies under a guard: it refuses a commit while HEAD is on a protected branch or the queue target (existing `ProtectedBranch`, via `check_not_protected` and `check_not_queue_target`).
- **The five tools** (`git_commit`, `git_push`, `git_commit_push`, `git_ship`, `git_start_task`) call `check_workspace` first, and the committing ones also call `check_commit_branch`. The `*_impl` functions stay as they are, so the dev loop and the node are unaffected.
- **`lib.rs`:** `ToolConfig` gets `checkout_guard: Option<CheckoutGuard>`, default `None`. `mod.rs` gets the two error variants and their `ToolError` mapping.
- **`harness/kernel.rs`** (aura-app): `tool_config_for` sets the guard for every channel agent, coordinators included (`hub.channel_members`). `shared` is the repo tops of every registered project folder.

## Fix 2: a clone shares its repo's one queue and runner

- **`aura-exec-merge-queue`, new `forge/origin.rs`:** `origin_key_of(url, top)` gives a repo's identity across clones.
  - A GitHub remote becomes `github.com/<owner>/<name>`, lowercased.
  - Another host becomes host plus path, without `.git` or a trailing `/`.
  - A local path becomes its canonical path.
  - `origin_key(top)` reads `origin` through the crate's git. Both are re-exported from `forge`.
- **`factory/repos.rs`:**
  - New `pub(crate) async fn queue_repo(hub, folder)` returns the folder's own repo when that repo is a channel project's repo. Otherwise it returns the channel project's repo with the same origin key, and otherwise the folder's own repo.
  - `channels_on` and `coordinators_on` (and `coordinated_channels_on`) take the queue's origin key too, and match a channel on the same common dir or the same origin.
- **`factory/service.rs`:**
  - `RepoQueue` keeps its `origin` key.
  - `queue_for` looks for an open queue with the same origin before opening one. On a match it logs "A clone shares its repo's merge queue" and stores the clone's common dir as an alias for the same queue.
  - `take` resolves the repo through `queue_repo`.
  - `show` and `service/coordinators.rs::repo_queue_of` find an open queue by common dir or origin.
  - `publish` and the coordinator and report callers pass the origin.
  - Long functions get split to stay under 50 lines.

## Fix 3: the lease can't be wedged

- **`lease.rs`:** when a lease commit's message doesn't parse, `read()` treats it as an `unreadable` owner at epoch 0, expiring at the commit's committer time (`%ct`) plus the ttl, and logs a warning. Any queue may then take it over after the skew, as with any expired lease. The unit tests move to `lease/tests.rs` to keep the file under 500 lines.

## Tests

- **`isolation/member/tests.rs`:**
  - An empty worktree folder left after archiving is made a worktree again on its branch.
  - A worktree whose `.git` vanished, with a file in it, is moved aside (file kept) and made again, and git there no longer resolves to the project repo.
  - `shared_checkouts` maps folders to repo tops.
- **`channels/tests/member_repo.rs`:**
  - `session_folder` repairs a member's emptied worktree.
  - A coordinator's `task` spawn runs its first session in its own worktree, not the project folder. This fails without the `open_instance` fix.
- **New `git_tool/tests/checkout.rs`:**
  - Every commit tool refuses a folder without `.git` inside an outer repo, and leaves the outer repo untouched.
  - A guarded ship, commit and start_task in a shared checkout are refused, and nothing is committed or pushed.
  - A guarded `git_commit` on `main` is refused; unguarded it still works.
- **`forge/origin.rs`:** table-driven key normalization covering GitHub https, ssh and scp forms, case, `.git`, other hosts and local paths.
- **New `event_loop/tests/channel_queue_clone.rs`:** two channels whose projects are separate clones of one bare origin.
  - Channel B's QUEUE tab gets channel A's queue and entries.
  - `queue_repo` maps clone B to A's repo.
  - No queue file appears in B's git dir.
- **`tests/it/lease.rs`:**
  - A lease its owner left without releasing is held up to expiry plus skew, then taken over (epoch + 1) by another runner and by a hub whose gate is open.
  - An unreadable lease ref is held until its commit is ttl plus skew old, then taken.

Commands: `cargo test -p aura-exec-tools`, `cargo test -p aura-exec-merge-queue`, `cargo test -p aura-app`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt`, `bash scripts/check_file_size.sh`, `bash scripts/check_invariants.sh` (all from `repos/aura-harness`).

## Docs and changelog

- **`docs/software-factory.md`:** "One queue per repo" becomes keyed by origin, with clones sharing. §7 Local channels covers the repair, the spawn order and the guard. Add a Decisions list:
  - Strays are moved aside, never deleted.
  - Channel agents, coordinators included, never commit in the user's checkout.
  - The spawn join path still shares the folder when no worktree can be made, protected by the guard.
  - Clones are matched by origin.
- **`repos/aura-harness/docs/merge-queue-runner.md` §5:** the takeover rule was verified, and unreadable records now expire.
- **`docs/invariants.md` and the `scripts/check_invariants.sh` comment:** `member.rs` now also runs `worktree prune`.
- **Changelog:** one fragment in `repos/aura-harness/changelog.d/<last part of the branch git_start_task makes>.md`.

## What could go wrong

- **Strictness for agents of older channels.** Coordinators and members of older channels that still work in the project folder can no longer commit there. That is the point, and the error tells them to work from their own checkout.
- **Blocking git on the event loop.** The repair runs git synchronously when a session opens. That only happens for a broken worktree; the normal path is one `exists()` call.
- **A clone whose origin points at the user's checkout** (not GitHub) gets a different key and keeps its own queue. This is the old behaviour, and it doesn't involve a runner.

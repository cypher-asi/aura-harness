# Merge queue runner and batching

> Where this goes next (one owner, cloud supervision, several runners as
> a tree): [merge-queue-roadmap.md](merge-queue-roadmap.md). Why entries
> fail and what to fix first: [merge-queue-reliability.md](merge-queue-reliability.md).

The merge queue ([software-factory.md §4](../../../docs/software-factory.md#4-the-merge-queue))
landed one entry at a time from inside the hub app on the user's machine.
This document designs two changes and measures what they buy:

1. **A queue runner**: an always-on aura node on one boxd machine per
   repo that owns the queue (entries, landing, the queue file, a warm
   cargo cache and its own GitHub access). The hub becomes its client.
   It is the default for a repo on GitHub once a boxd key is set.
2. **Batching**: several waiting entries tested as one combined merge,
   landed together at exactly the tested commit, and split by bisection
   when the combination fails. A repo turns it on in its config; by
   default each entry is tested and landed on its own.

Neither changes the queue's guarantees. Above all, **the target only ever
moves to a commit every check passed on**, and no entry is lost or landed
twice.

Status:

- Built: batching (`batch` in `.aura/merge-queue.toml`, default 1: one
  entry at a time; this repo sets `batch = 4` since 2026-12-03, §7), the landing lease (`aura_exec_merge_queue::lease`), the runner
  (`aura_exec_merge_queue::runner::QueueRunner`, served by a cloud node
  at `/v1/queue/*`, called through `NodeClient` as a `RunnerApi`), the
  hub's side of it (`runner::RunnerLink`: journal, mirror, fallback,
  hand-back) and the runner machine (`aura_engine_cloud::queue_runner`:
  provisioning, idle policy, cost), all tested against git on a bare
  origin and the fake fleet provider.
- The hub's wiring (`aura-app` `event_loop/factory/runner.rs`): for a
  repo on GitHub with a boxd key set, unless `AURA_QUEUE_RUNNER=0`, the
  hub starts the runner through its cloud hub as soon as that is up
  (`CloudHub::start_queue_runner`: base snapshot, boxd's bot check off,
  resize, its node started when it doesn't answer, the hub's build, a
  claim by machine name, the clone), routes pushes through
  `RunnerLink`, and mirrors the runner's queue with its finishes and
  holds (`MergeQueue::mirror`). The user's machine builds, tests and
  lands nothing while the runner is on: the hub's gate starts shut, and
  its link has no fallback (`RunnerLink::without_fallback`), so a runner
  that is starting, can't be reached or can't start keeps merges waiting
  (§4). The PR scan runs on the lease holder (`QueueRunner::scan_github`
  on the runner; the hub's scan is gated). Off, or for a repo without
  GitHub or a boxd key, the hub runs the queue exactly as before.
- A runner made, or woken from sleep, whose node runs another aura build
  than the hub's cloud build gets the hub's before it starts, so it lands
  with the merge queue the user runs. One found running may be landing,
  so it keeps its build until no run is under way there: the app's
  supervisor recycles it onto the hub's build at once when it is idle,
  and drains a busy one first (`POST /v1/queue/drain`, the app's
  `runner/update.rs`): it finishes the entry under test and starts no
  other, and once it says it is drained the next poll recycles it. Each
  ask holds it for 2 minutes (10 while its machine goes to sleep), so a
  hub that goes away leaves a runner that goes on by itself. Each hub
  build is tried once, so a hub restarted on a newer build upgrades the
  runner at once; a build the runner still isn't on after its upgrade is
  tried again every 6 hours. A node from before the drain call keeps its
  build until it is idle. Just before its machine goes to sleep, the app
  reads and mirrors the runner's queue once more
  (`RunnerLink::mirror_last`), so the end of the run it just finished
  reaches the hub and the agents rather than going down with the
  machine. While that read or the hub's save fails, or a run is under
  way there, the upgrade waits for a later poll (not counted as tried).
  A drained runner that still shows an entry running couldn't save that
  run's end (a full disk, 2026-12-08's q1457); no wait brings it, so it
  is upgraded all the same and recovers the run after its restart.
- Whether a runner is on the hub's build is unknown until the hub knows
  its own: while the cloud build is being rebuilt, or the runner's build
  adopted (§3, "Cloud build cache"), the file there is the one being
  replaced, so no runner is called up to date against it. The hub logs
  `outdated=unknown`, and the app asks again within a minute, however
  idle the runner, until the hub's build is known.
- The runner is a programmed agent's instance (`docs/programmed-agents.md`):
  `merge-runner` in AGENTS, an instance per repo (`MRU1`) with its state,
  machine, start and log. The HOST tab's MERGE QUEUE RUNNER row, named by
  that code (state, size, the build its node runs and whether that is
  this app's, cost per hour and today's estimated spend; §3, "Reading a
  runner from outside"), and **Stop** on the instance (or
  `/cloud stop-runner` for every repo): local eligibility opens immediately and
  the choice survives restart. Release, queue import and hibernation are attempted
  with a timeout in the background. The hub still waits for the remote lease;
  see [cloud outages](cloud-outages.md). The QUEUE tab says
  under the repo where merges land, or why they wait.

## 1. Where the time goes today

From `git log --first-parent origin/main` for 2026-11-28, read with
`bash scripts/queue-speed.sh "2026-11-28T00:00:00-05:00"`. *Gap* is the
time since the queue's previous landing; *wait* is the time from the
branch's last commit (`git_ship` merges main into the branch right before
it pushes, so this is close to when it was queued) to its landing.

| Measure | Value |
|---|---|
| Landings (q37 to q111) | 41 |
| Entry ids that never landed | 34 of 75 (failed, expired, or updated by a later push) |
| Gap, median / mean | 7.0 min / 27.9 min |
| Wait, median / mean / longest | 1.9 min / 4.2 min / 24.4 min (q98) |
| Busy burst q100 to q109 (9 entries) | 24 min, 2.0 to 3.1 min each; waits grew to 8.2 min |
| Longest stop | 9.7 h (q58 06:21 to q74 16:03), ids q59 to q73 never landed |

The queue's own `merge-history.jsonl` (exact `enqueued_at`, `started_at`,
`finished_at` per entry, and every failure) lives in the repo's common
git dir on the user's machine, which this measurement couldn't read.
`scripts/queue-speed.sh` gives upper bounds from git alone; the history
file would split each landing into fetch, merge, checks and push.

Three things stand out:

- **Service time.** Back to back, a landing takes 2 to 3 minutes with a
  warm cache and up to about 25 minutes cold or after a root-crate change.
  Almost everything depends on the root crate, so per-crate test selection
  can't shrink it much (RUS207's finding). Only running fewer test runs
  can.
- **Queueing.** In a burst, each entry waits for every entry ahead of it:
  q104 to q108 each waited 4 to 8 minutes behind the others. Ten waiting
  entries at 2.5 to 25 minutes each take 25 minutes to 4 hours.
- **Availability.** Nothing lands while the app is closed. The longest
  stop was 9.7 hours, and the entries queued then never landed.

## 2. Design overview

```mermaid
flowchart LR
  subgraph Hub["Hub app (user's machine)"]
    O[observe pushes] --> J[local journal<br/>merge-queue.json]
    J --> C[runner client]
    C --> T[Queue tab, agent notices]
    J -. once stopped .-> LP[local Processor]
  end
  subgraph Runner["Queue runner (boxd machine)"]
    API["/api/queue/*"] --> Q[MergeQueue + Processor]
    Q --> W[worktree + warm CARGO_TARGET_DIR]
  end
  subgraph GitHub
    M[refs/heads/main]
    L[refs/aura-queue/lease]
    PR[PRs]
  end
  C <-->|HTTPS, node token| API
  Q -->|atomic push: main + lease| M
  Q --> L
  Q --> PR
  LP -->|atomic push: main + lease| M
```

The runner is the same `MergeQueue` and `Processor` the hub runs today,
hosted in an aura node with a few queue routes. The hub keeps observing
pushes, keeps a local copy of every entry it was given, forwards it to
the runner, and shows the runner's state. Exactly one of them lands at a
time: whoever holds the **lease** on the repo's remote.

## 3. The runner

**Machine.** One boxd machine per repo, created by the existing fleet code
from the project snapshot (a finished build and a running node). It is
labelled `aura.role=queue-runner` so the agent idle sweep and orphan sweep
leave it alone; its own idle policy is in §8.

**Repo and cache.** The runner works from a clone in its persistent disk
(`/var/lib/aura/queue/<owner>/<repo>`), with the queue's work folder next
to it. The checks run with a fixed `CARGO_TARGET_DIR` on that disk, so
every entry and batch builds incrementally on the last one. Today's
worktree already keeps `target/` between entries (`git clean -fd` keeps
ignored files); the runner makes it explicit and keeps it across restarts,
hibernation and snapshot updates (`runner::CACHE_DIR` under the work
folder). A cache that fails to build in a confusing way can be deleted
from the machine; the next run builds cold. Each check makes room in its
own cache before it compiles (`make_room` in `.aura/queue-check.sh`): on
a disk at least 85% full (`AURA_QUEUE_CACHE_FULL`) it deletes the cache's
`incremental` folders, then the whole cache if the disk is still that
full, and says so in a `queue-check: note:`. The pre-ship slots' caches
(`<check_cache>-preship-<k>`) get the same, so the queue's and the
pre-ship's caches together can't fill the disk between the hub's own
cleanups.

**Tools.** Each time the hub makes or wakes the runner's machine it
installs, into `~/.cargo/bin`, the check tools that aren't there
(`hub/queue_runner/tools.rs`): cargo-nextest (0.9), and cargo-machete,
cargo-deny and cargo-hakari's prebuilt releases through cargo-binstall.
`.aura/queue-check.sh` runs the tests with nextest when `cargo nextest`
answers, in parallel across test binaries, else with `cargo test`, one
test binary at a time; on a manifest change its dependency policy runs
the other three. The base snapshot has none, and a runner's machine
outlives snapshots, and the hub only installs when it makes or wakes the
machine, so the policy installs any it lacks itself, the same prebuilt
way, in seconds. A failed install is logged: the tests then run with
`cargo test`, and a policy tool the script can't install either skips
the policy with a warning (GitHub CI's jobs still check it) rather than
holding the queue.

**GitHub access.** The runner uses an installation token of its own
from Aura's one GitHub App (minted by aura-api for the user's hub, or by
a self-hosted App's key), kept as a boxd host-bound secret,
`AURA_GHQ_<install>_<repo>`
([`aura-engine-cloud` `repos`](../crates/engine/aura-engine-cloud/src/repos.rs),
`RepoSync::lander`). The machine only ever sees a `bxds_` placeholder,
which boxd swaps for the token on requests to `github.com` and
`api.github.com`. Git and the forge client read the placeholder from
the node's git and `gh` files; nothing logs it. Its token has
`contents`, `pull_requests`, `workflows` and `statuses` write, so it can
land a change to `.github/workflows/` and post the `aura/merge-queue`
status a protected target requires ("The queue's status on a protected
target", §4); the agents' token
(`AURA_GH_<install>_<repo>`) has no `workflows` since I8
(`docs/cloud-isolation.md`), so a workflow change comes from a person's
branch (`scripts/install-ci-workflows.sh`) and the queue lands it. The
machine lists the agents' secret too, only so a runner on a build from
before the split (which refuses `AURA_GHQ_` names) is claimed with it
until its upgrade.

**Checks in the jail.** The checks run whatever the entry's branch
brings, and the node's home holds that placeholder, so on a runner they
don't run as the node (`aura_exec_merge_queue::jail`, I8 in
`docs/cloud-isolation.md`). Each build, test and pre-ship check, and
each rerun the queue makes of one, runs as the `aura-build` user (the
cloud build's, below) in transient systemd units under
`/var/lib/aura-build/checks/<repo>/`:

1. The node pushes the commit to check, and the base and tip commits
   the queue's variables name, into the jail's `source/`, a bare copy of
   the repository it owns (made once with `git clone --bare --local`,
   which hardlinks the objects).
2. *Prepare*, with network and nothing of the tree's run: the build
   user's clone of that tree (one per node tree: the worktree, each
   worker's and each pre-ship slot's) fetches and checks the commit out,
   the toolchains its `rust-toolchain.toml` files name are installed
   with their components and targets, and each Cargo workspace's crates
   are fetched, from `/` so no cargo config of the tree's applies.
3. *Check*: the command, in that clone, with `PrivateNetwork` (a
   loopback of its own: no GitHub, no boxd metadata, no node API) and
   `CARGO_NET_OFFLINE`, `ProtectHome` (the node's home, git credentials,
   `gh` login, data and caches don't exist for it), `ProtectProc`, no
   container socket, `NoNewPrivileges` and an environment from nothing
   but the queue's own variables. Only the jail's `work/` is writable:
   its `CARGO_HOME`, `HOME`, clones and build caches (one per cache the
   queue names in `CARGO_TARGET_DIR`).

The output goes to the check's log as before, so the time and silence
limits, notes and failure tails are unchanged; a check cut off has its
unit stopped. The script learns it is jailed from `AURA_QUEUE_OFFLINE=1`
(with `AURA_QUEUE_INSTALL=0` and `AURA_QUEUE_CONTAINER=none`): it
installs nothing, skips the website's `npm ci` and the live Postgres
suites with a note (CI's workflows run them), and finds the check tools
(cargo-nextest, -machete, -deny, -hakari) the node had, copied into the
jail's `bin/`. A jail that can't run a check (no `sudo`, a push or
prepare step that fails) is a check that couldn't start: the queue
holds as for any runner trouble, and nothing falls back to running the
check unconfined. The settle step's rerun "on a clean build cache"
clears the jail's cache through the prepare step, and the hub's cleanup
of a full disk clears the jail's caches too, with `sudo`. On a boxd
machine that isn't a runner, `cargo test -p aura-exec-merge-queue --lib
-- --ignored the_systemd_check_jail` checks the sandbox (a check trying
the placeholder file, the node's home and process, `sudo`, DNS, GitHub
by name and address and the Docker socket, all refused) and runs this
repository's `.aura/queue-check.sh` in it (`AURA_JAIL_CHECK_DIR`,
`AURA_JAIL_CHECK`). `AURA_QUEUE_JAIL=0` on the hub (§9) is the switch
off. On 2026-12-11 this repository's own `build` and `test` checks, run
for a change to the toolchain pin (every project's fmt, clippy, policy,
build and tests: 14,131 harness tests under nextest), passed in the jail
on a 4-vCPU boxd machine; only `RestrictSUIDSGID`, which answers
`openat2` with `ENOSYS`, had to go from the build jail's settings.

Choices made building it (I8 in `docs/cloud-isolation.md`):

- **Its own clone, not the node's worktree.** A writable bind of the
  worktree would let a check plant a git hook the node then runs.
- **No network at all while a check runs**, rather than a block of
  GitHub's addresses: they move, and boxd's egress is a transparent
  proxy. The cost: the website's `npm ci` and the live Postgres suites
  (aura-db's) no longer run in the queue; CI's
  workflows still do. A Postgres the node starts itself and hands the
  jail over a socket would bring them back.
- **No unconfined fallback.** A jail that can't run holds the queue; the
  upgrade probation (§3) rolls back a build whose jail fails three runs
  in a row, and `AURA_QUEUE_JAIL=0` is the user's switch off.
- **One GitHub App, fenced by a status.** The runner's token and the
  agents' come from the same App, so GitHub sees one bot and a bypass
  list can't tell them apart. Only the runner's token has Commit
  statuses write, and a protected target requires the `aura/merge-queue`
  status from that App with no bypass actor, so an agent's push to it is
  refused ("The queue's status on a protected target", §4).
- **Per-owner secret names are left out**: every owner's agents get the
  same token, so separate names would change no one's reach.

**API** (node routes, node token required, every call with a timeout):

| Route | What it does |
|---|---|
| `POST /v1/queue/start` | Host the runner a `RunnerSpec` names (the machine's clone, work folder, remote, lease owner); idempotent. The node keeps the spec (`merge-queue-runner.json` in its data folder) and starts the runner from it on its own when it starts again |
| `POST /v1/queue/entries` | Queue a `MergeRequest`, under the hub's entry id when it sends one (`EnqueueRequest`); idempotent on branch and head |
| `POST /v1/queue/files` | Record an entry's changed files (overlap warnings) |
| `GET /v1/queue/page?finished=N` | The `RunnerPage`: the entries, why it holds, the lease owner |
| `POST /v1/queue/handoff` | Take in the entries the hub ran while it held the lease |
| `POST /v1/queue/release` | Stop landing, release the lease and drop the kept spec, so the runner doesn't start again at the next boot |
| `WS /v1/queue/live` | The runner's live feed: each run's steps and check output as they happen, one JSON `LiveEvent` per frame (§4, "Live feed and progress") |
| `POST /v1/queue/restart` | Replace the runner with a fresh one of the same spec, as a new process would start it: the old one is stopped (aborted after 30 s when it won't stop), the new one keeps the lease (same owner, same epoch) and recovers the run the old one left running. `409` when none runs |
| `POST /v1/queue/preship` | Run a ship's pre-ship check (`PreshipRequest`: branch, head, base, the scratch ref holding head, `limit_secs`) in the runner's own pre-ship worktree; answers the `PreshipJob` (`id`, `state`) at once (§7, "Pre-ship check") |
| `GET /v1/queue/preship/{id}` | A pre-ship job: `waiting`, `running`, `passed`, `failed` (with the output), `unfinished` (with why) or `no_check`. `404` once the runner doesn't know the id (restarted, or done over an hour ago) |
| `POST /v1/queue/drain` | `{"hold_secs": N}`: finish the run under way and start no other for `N` seconds (at most 30 minutes), renewed by each ask; `0` ends the drain. Answers whether it is drained now; the page says `drained: true` while it is. The lease is still renewed while drained. `409` when none runs |

A runner's start (and the start half of a restart) ends within 60 s
(`runner::START_LIMIT`, `QueueError::TimedOut`): the node holds the lock
every queue route takes while it starts one, so a start stuck on a disk
or a git that stopped answering would hang them all. The hub waits up to
90 s for `start`, 2 minutes for `restart`, and 60 minutes for a whole
start or recycle of the runner (`hub::queue_runner::START_TIMEOUT`: a
base snapshot build and a cold clone), since the app awaits it in the
loop that polls and supervises the runner.

On a runner machine the node is the systemd unit `aura-node.service`
(`queue_runner/boot.rs`), installed and enabled by the hub before the
machine's resize. Every boot (a reboot, a wake from hibernation) and
every crash of the node starts it again, and it starts the runner from
the spec it kept, with no hub: the queue resumes on its own. The unit
restarts the node only after a failure, not after a clean stop; the
hub's node stop and start go through `systemctl` when the unit is
there, and through the background start on a machine without systemd.

The node is also the machine's watchdog on its runner
(`handlers/cloud/queue_watchdog`): under systemd it pings the unit's
watchdog every 20 s, and once a lease renewal (or claim) has waited
6 minutes it stops the runner, keeping its spec and lease but charging
the running entry one attempt (`QueueRunner::stop_for_trouble`), and exits
with 75 so systemd starts it again and the runner resumes, well before
the lease expires. A node wedged as a whole stops pinging and systemd
kills it after 2 minutes.

There is no separate event stream: the hub's mirror (§4) sees every
entry finish in the page and its notices come from its own queue, as
today.

### Reading a runner from outside

The node's `GET /health` needs no token and says which build it runs
and when it started, so whether a runner is on main's build, and
whether it restarted or rebooted, can be told without the hub's
credentials:

```sh
curl -s https://aura-queue-8ca31cee.boxd.sh/health \
  | jq '{git_sha, build, started_at, uptime_secs, machine_booted_at}'
git fetch -q origin main && git rev-parse --short=12 origin/main
```

| Field | What it says |
|---|---|
| `git_sha` | The commit the node's binary was built from (12 hex digits): stamped by `aura-app`'s `build.rs` and handed to the node when `aura run --ui none` starts it (`scripts/build-cloud-binary.sh` passes it into its container build). The container images' `AURA_HARNESS_GIT_SHA` otherwise; `null` when neither says |
| `build` | The blake3 digest of the node's executable, the one the hub compares with its cloud build to call a runner outdated; `null` until the node read it (cloud nodes read it at start) |
| `started_at`, `uptime_secs` | When this node process started (RFC 3339, UTC) and the seconds since |
| `machine_booted_at` | When the machine booted (Linux `btime`, RFC 3339, UTC); `null` when it can't be read |

- **Behind main?** The runner is on main's build when `git_sha` is
  `origin/main`'s commit; otherwise `git merge-base --is-ancestor
  <git_sha> origin/main` says it is an older build of main, and
  `git log --oneline <git_sha>..origin/main` what it lacks. A `null`
  `git_sha` is a build from before this field: older than 2026-12-04.
- **Restarted or rebooted?** A `started_at` within a minute or so of
  `machine_booted_at` is a boot (a reboot, or a start of a stopped
  machine); a `started_at` well after it is the node restarted on a
  machine that kept running (the watchdog, a crash, a hub's restart)
  or that woke from hibernation: a wake restores the machine's memory
  and keeps its boot time, so a recycle reads as a node restart
  (RUS362, `merge-queue-roadmap.md` §5 item 4). Both times later than
  a check began mean the check's reboot happened.

None of these is secret: a public commit, a digest and two times. The
app reads the same `/health` each time it links the hub's queue to a
runner (a start or a recycle), logs it, and the HOST tab's MERGE QUEUE
RUNNER row shows the build: `build 0cc721d3a1e4`, or `build
0cc721d3a1e4, not this app's 2e0123be9d98` while the runner is on
another build than the hub's (the supervisor upgrades it, as Status at
the top says); `build unknown` from a node that doesn't say.

### Upgrade probation

An upgrade has no way back of its own: on 2026-12-08 zpay's runner took
a build whose land step waited on GitHub suites that never report, and
stalled 30 minutes on every entry, where the build before had landed
q42 in 10 seconds. The app's supervisor now holds a new build to
account (`runner/probation.rs`).

- A runner is on probation from the poll that first finds its node on a
  new build that is the hub's (an upgrade between entries, or a wake
  that installed it), remembering the build it ran before, until a run
  that started since lands. Probation and the build before are saved
  with the supervisor's ladder.
- Only the runner's runs that started on probation count (the hub's
  record, with the runner's mirrored in), oldest first. A run in
  trouble counts one: held because the runner can't run the checks, cut
  off for stalling, at its time limit or for trouble on its machine, or
  failed the same way (its reason with numbers and commits left out) as
  a run of another branch. Trouble the runner's runs before probation
  had too, back to their last landing, is the build before's as well and
  starts the count again, as an entry's own failure does. Runs put back,
  held for another reason or cut off by a restart don't count.
- Three runs in a row in trouble, landing nothing, reject the build: the
  supervisor logs a warning naming the rejected build and the build
  before, writes `queue_runner_build_rejected` to the swarm journal, and
  the runner's QUEUE tab line and MEMBERS row say so until the hub's
  build changes. It asks the rollback (`runner/rollback.rs`,
  `BuildRollback::roll_back`) to put the build before back on the
  machine, and once that is done links the runner again. It doesn't
  offer the rejected build to that runner again (no upgrade between
  entries, not even after 6 hours) until the hub's cloud build is
  another.
- Every install of a build on a machine (an upgrade, or the hub's build
  before a claim) keeps the one it replaces as
  `/usr/local/bin/aura.previous`, unless the two are the same bytes. The
  cloud hub's rollback (`HubRollback`, `CloudHub::roll_back_queue_runner`)
  checks that `aura.previous` is there, isn't the build installed and
  starts (`--help`), then stops the node, installs it over
  `/usr/local/bin/aura` and starts the node again. Without one, the
  runner keeps the rejected build, and the QUEUE tab line says why.
- The hub never installs a rejected build on a runner again, put back
  or not: a recycle or wake whose node runs another build keeps its own
  until the hub's build is rebuilt. The hub forgets rejections when the
  app restarts; the app tells it the one saved with the ladder again
  when it starts polling the runner.

### Cloud build cache

A new cloud machine whose snapshot has an older aura than the hub's
cloud build gets the hub's before its first claim. Uploaded from the
user's computer, that is about 57 MiB at the user's few MB/s: about 18
of a 26-second boot. The runner keeps a cache of aura builds instead,
inside boxd's network, and new machines fetch theirs from it
(`aura_engine_cloud::build_cache`).

- **Publishing.** While it hosts a runner, the node ticks a publisher
  every 30 s (`build_cache/publish.rs`, `aura-node`
  `handlers/cloud/builds.rs`). When the tip of the target in the
  runner's clone is new and its `.aura/merge-queue.toml` names
  `cloud_build` (the folder whose `scripts/build-cloud-binary.sh`
  builds aura; this repo sets `repos/aura-harness`, other repos never
  build aura), it builds that commit, with `nice -n 19`, half the CPUs
  and a 45-minute limit. Only the newest tip is built: a burst of
  landings is one build. A tip is tried once.
- **Isolation.** The build runs code from the tree it builds, so it
  runs apart from the node (`build_cache/jail.rs`). The node makes the
  commit in a source clone of its own under `/var/lib/aura-build`
  (fetched by path from the runner's clone, so the queue's refs and
  worktrees are never touched; its git runs no repository hook). Then
  two transient systemd units run as the `aura-build` user, with no
  sudo, `NoNewPrivileges`, the node's home hidden (`ProtectHome`), a
  read-only system with only the build's own folder writable, no docker
  socket, and an environment built from nothing: the first installs
  the toolchain (one install at a time on the machine: the rustup home
  is shared) and runs `cargo fetch --locked` with network but
  nothing of the tree's; the second builds with no network at all. The
  build never sees the runner's GitHub token, its cache or its keys.
  On a boxd machine, `cargo test -p aura-engine-cloud --lib -- --ignored
  the_systemd_jail` checks the sandbox and builds this checkout's aura
  in it, from cold, as a provider builds a tip (`AURA_JAIL_BUILD_COMMIT`
  picks another commit). On a 4-vCPU machine (two build jobs, `nice 19`)
  main's cold build took 24 minutes; delete the `aura-build` user and
  `/var/lib/aura-build` afterwards on a machine that isn't a runner or
  provider.
- **Where and how it is keyed.** On the runner's disk, next to its
  clone: `/home/boxd/aura-queue/<repo tag>/builds`. Each build is kept
  gzipped as `<build>.gz`, keyed by its build id (the first 16 hex of
  its blake3 hash, the id the hub and nodes already compare), and
  `index.json` names each build's commit, folder, sha256, sizes and
  times, and the commit being built. The node attests every record with
  `builds/attest-key` (mode 0600, out of the build's reach), and only an
  attested record counts as built or is adopted.
- **Adoption.** A build made on the runner is never byte-identical to
  one made on the user's computer, and a machine may only run the hub's
  build. So when the hub's cloud build is stale (older than the hub)
  and its source tree is clean at a commit the runner built, the hub
  downloads that build through boxd and installs it as its cloud build
  (`snapshots/adopt.rs`), after checking its digest is its id and its
  sha256 is the index's. It waits up to 10 minutes when the runner is
  building that very commit. A dirty tree, a branch, a commit not built,
  or a runner asleep or off builds here as before.
- **Fetching.** With an adopted build, the hub keeps a sidecar next to
  it (`<build>.cache.json`: id, commit, sha256, runner, capability). A
  new machine then runs one command (`build_cache/fetch.rs`): curl
  `GET /v1/builds/<build>/packed` from the runner's domain (3 s to
  connect, 60 s in all), unpack it where an upload would leave it, and
  check its sha256 against the one the hub computed from its own copy.
  The install, restart and claim after it are the upload's. Anything
  else (no sidecar, another build, the runner asleep, a 404, a failed
  download, a hash mismatch) is shown on the boot and the build is
  uploaded as before (`fleet/build_fetch.rs`): a boot never fails or
  runs another build because of the cache. The boot fact `build source`
  says `runner cache` or `upload`.
- **Authentication.** Publishing only writes the runner's own disk, so
  no publishing credential exists. The hub reads the cache with its
  boxd key. A machine gets only the build's capability, the cache key's
  keyed blake3 hash of the build id, which opens
  `GET /v1/builds/<build>/packed` for that build alone and no other
  route; it reaches the machine on the fetch command's stdin and is
  never written to its disk. The key (`builds/key`, mode 0600) never
  leaves the runner except through boxd to the hub.
- **Pruning.** After each publish, the least recently used builds
  beyond 40, or beyond 3 GiB packed, are deleted; the newest stays.
  Serving a build marks it used.
- **Pushed builds** (`docs/aura-in-the-cloud.md` P1). When the hub's build wasn't adopted
  from the cache, the hub pushes it **once** into an awake runner of this
  install instead of uploading it to each machine (`fleet/build_push.rs`):
  the packed build, then a manifest (id, sha256, packed size), into the
  cache's `incoming/` folder through boxd's file calls. The runner's node
  takes it in on the first `GET /v1/builds/<build>/packed`
  (`build_cache/intake.rs`), once its size is the manifest's, its blake3
  is its id and its sha256 the manifest's, so the node stays the cache's
  only writer and no route or credential exists for pushing. It is
  indexed with `origin: pushed` and no commit, so adoption never takes it.
  The index is version 2 (`version`, `origin`); version 1 still reads.
  A push never wakes a runner and never goes to the machine being given
  the build; a runner whose node doesn't make `incoming/` (an older
  build) gets no push; a build its index already holds isn't sent again;
  and a pushed build machines then can't fetch isn't pushed again. Each
  of those is a miss: the machine gets the upload, and the boot fact
  `build source` says `runner cache (pushed)` or `upload`.

## 4. The hub as a client

With the runner on, the hub:

1. **Journals every push first.** An observed push goes into the hub's
   local `merge-queue.json` as today (status `queued`), and only then to
   the runner. An entry the runner hasn't acknowledged is sent again on
   the next poll. Enqueue is idempotent, so resending never makes a
   second entry. The runner doesn't depend on it: every 30 s while it
   holds the lease it lists the remote's `aura/*` branches and queues
   each new head itself (`QueueRunner::intake_once`,
   `merge-queue-roadmap.md` §2.1), so the hub's send only makes a push
   reach it sooner.
2. **Mirrors the runner.** It polls `page` and mirrors what it reads
   into its local copy (`QueueState::mirror`): the runner's state wins,
   so the entry it tests shows as testing, with its start time, marked
   `tested_by` the runner's lease owner. The hub never recovers such a
   run as its own; it puts it back to wait only once it lands itself.
   One exception: a run whose head the target holds, which the runner
   still reports as running on the next poll, the hub finishes as merged
   itself (`MergeQueue::settle_landed_runs`), recorded with the commit
   that brought the head onto the target and announced like any finish.
   A runner that pushed its landing and then stopped before saving it
   would otherwise leave the run testing on the hub for good, and every
   entry behind it waiting (q824 on 2026-12-03). The check costs one
   `ls-remote` per poll while a run is under test, and a fetch only when
   the target moved.
   A finish on the hub otherwise stays, but for the runner's word on two
   things: a failed run of its own that it queued again, and a landing.
   A push the runner reports merged shows merged on the hub, and is
   announced as merged, whatever failure or cancel the hub's copy holds
   for that head (`landed_there` in `state/mirror.rs`): it is on the
   target. On 2026-12-08 q1444 landed on main while the hub still showed
   it `failed, cancelled by coordinator`.
   A branch left waiting twice keeps its newest push; the older entry
   fails as superseded by it. The Queue tab, the agent notices and the
   overlap warnings read that copy, so they behave the same whether the
   runner or the hub lands, and each open entry says what it waits for
   (`waits`): `being built and tested on the cloud runner`, `next, after
   q15 finishes testing`, `waits behind q16 and 2 more`.
3. **Takes the runner's names.** Only the runner hands out entry ids
   (`merge-queue-roadmap.md` §2.2). It starts past every id main's
   first-parent history names (merge subjects and `Aura-Queue-Entry:`
   trailers, `runner/seed.rs`), so a runner on a fresh disk never gives
   one twice, and every merge commit it makes names its entry in that
   trailer. A push the hub sends takes the id the runner answers with
   (`RunnerLink::forward`), so the agent hears the runner's number; one
   queued while the runner was away waits under a provisional hub id,
   and every mirror gives each entry the runner's (`QueueState::take_name`;
   a waiting hub entry holding that id moves to a new one). So `q808` is
   `q808` in the tab, in `queue_status`, in the runner's answers and on
   main. Two exceptions remain, and in both the entry keeps the hub's
   own number for good, so the two queues can number it one apart (the
   runner's q1456 was the hub's q1457 on 2026-12-08). A hub entry that
   finished under its provisional id before a mirror named it (cancelled
   while the runner was away, say) is history and is never renamed
   (`Naming::Fixed`); and a runner id that a running or finished hub
   entry already holds isn't taken (`Naming::Clash`, logged as `A
   mirrored entry keeps the hub's id`). The mirror and the hub's changes
   by hand then find the entry by its branch and head, not its id.
   Nothing is renumbered after the fact.
4. **Doesn't land.** While the runner owns the queue the hub runs no
   processor on it at all ([aura-in-the-cloud.md](aura-in-the-cloud.md)
   P8): its queue is a view of the runner's. The processor starts the
   first time the user lands merges here, and its lease is gated
   (`RemoteLease::with_takeover_gate`), shut from the moment the queue
   opens. The link has no fallback: a runner that misses polls, however
   many, or can't start keeps merges waiting, its HOST row says
   `unreachable: merges wait` or `can't start: merges wait`, and the hub
   starts it again every 2 minutes. Only the user's stop opens the gate.
   A lease left by an earlier run of the hub, before a restart, isn't
   taken back while the gate is shut: a gated lease renews only one it
   holds itself, in this process. It lets go of it instead, dated expired
   (`lease/stale.rs`), so the runner takes it on its next poll rather
   than waiting out the ttl and the skew (§12). The fallback that took
   the lease after three missed polls (`FALLBACK_MISSES`) is gone (P8).
5. **Supervises the runner** (`factory/runner/supervisor.rs`). After each
   poll the app decides what the queue needs from facts the runner can't
   misreport: the hub's own entries (when a run last started or ended,
   how long entries wait), whether the node answered, and the landing
   lease read from GitHub (once a minute, only while work waits). The
   lease is the heartbeat: a runner that stopped renewing it stopped
   working, whatever its polls say. Trouble is one of: the runner's lease
   ran out; the node hasn't answered for 3 minutes; entries waited 5
   minutes with nothing running; a run hasn't moved for 3 h 15 min (past
   the runner's own 3-hour limit). A held queue, or one with nothing to
   do, is never in trouble, and a node the hub can't reach is not while
   the runner's lease is live: a runner that renews it lands, and the hub
   links it again instead. In trouble, the app **recycles** the runner's
   machine (`CloudHub::recycle_queue_runner`): it hibernates it, waits
   until boxd says it sleeps, and starts it again as a woken runner,
   which installs the hub's cloud build before the node starts. So
   recovery never asks the stuck node for anything, and an old build is
   replaced on the way. Each recycle gets 5 minutes to get going; after
   two, the runner's machine is **replaced**: destroyed and made again
   from the base snapshot under the same name
   (`CloudHub::replace_queue_runner`), so the fresh runner is the same
   lease owner and takes its lease back at once. A replacement needs the
   lease read from GitHub to show the runner stopped (expired or gone),
   and comes at most once an hour; without that proof merges wait, and
   the ladder starts over an hour after its last recycle. The queue is
   never handed back to this computer (P8). Any start or end of a run
   starts the ladder over. A recycle whose machine never went to
   sleep keeps the old link, so the hub goes on reading a runner that
   goes on landing. While no runner is linked, the hub still settles
   the mirrored runs the target holds. The ladder (recycles, when, the
   last replacement) is saved next to the queue
   (`merge-queue.runner.json`), with wall-clock times, so quitting or
   restarting the app doesn't reset it; a ladder of a build from before
   P8 that says the queue was handed back is read with that ignored, and
   the queue goes back to the runner.
   A runner on another build than the hub's is recycled onto it once per
   hub build (and the ladder keeps which), again every 6 hours only when
   that build didn't take. While the app recycles, the QUEUE line and the
   runner's member row say what it found and what it does, and the IN
   FLIGHT rows say what each waiting merge waits for.
6. **Keeps changes by hand for a runner it can't reach.** A change to an
   entry (cancel, requeue, prioritize, unpark) goes to the runner
   first, found by its branch and head, and then to the hub's copy. A
   runner that can't be reached (its machine asleep, or no runner linked
   while it is recycled or the app starts) used to refuse the change, or,
   with no link, see it made on the hub's copy alone. A hub-only cancel
   was then never undone by the mirror, and the runner, waking with the
   entry still queued, ran it (q1444 and q1448 on 2026-12-08). Now the
   change is made on the hub's copy and kept in its queue file
   (`unsent` in `merge-queue.json`, `state/unsent.rs`), so a restart of
   the app keeps it too. The next poll the runner answers sends each
   kept change, oldest first, before that poll's mirror
   (`runner/link/unsent.rs`), and reads the runner's page again so the
   mirror sees what it made of them. A cancel the runner refuses because
   it already ran the entry, or started it, is undone on the hub, so the
   hub shows what the runner did; a landing shows as merged. A hand-back
   of the hub's whole queue carries every kept change, so the kept ones
   are dropped then. While the hub holds the lease, a change is the hub's
   alone, as before. A runner that wakes and starts an entry in the
   moment before the hub's first poll still runs it: the hub then shows
   that run, not the cancel.

### Live feed and progress

The QUEUE tab follows each run as it happens, the way an agent's chat
shows its work, and shows a bar for every merge in flight.

This design (PR #424, RUS271) was chosen by the channel's coordinator
over a parallel one (`aura/live-progress-in-the-merge-queue-view-2-rus276`,
RUS276), which was cancelled in the queue: it builds on the fix that
makes the tab show the runner's entry under test with one id per entry
(PR #423), and it covers the live feed from the runner, the IN FLIGHT
bars and the estimates from recent runs.

Design choices, each one the user can revisit:

- **Four steps.** A run is `merge` (fetch the branch, merge it with the
  target), `build`, `test` and `land` (push the tested merge to the
  target, through its PR). The integrator says when each starts
  (`Feed::stage`), and the run's end ends the last one, passed or failed
  (`Feed::end`). A run that starts over because the target moved starts
  its steps over. Each step's start and end are saved on the entry when
  it finishes (`MergeEntry::stages`), so history keeps them.
- **The check script narrates; nothing else changes.** While a check
  runs, its log is followed as it grows (`live::LogTail`, a read every
  250 ms from where the last stopped). `queue-check: <scope>: ...` and
  `queue-check: note: ...` lines become feed lines (Postgres starting,
  aura-db's live tests, what each project builds and tests), with cargo
  commands said plainly; cargo's `Compiling x` becomes the status;
  nextest's `Starting N tests` and its `PASS`/`FAIL` lines become the
  test count, and each failure a red line. A plain `cargo test` (no
  cargo-nextest on the machine) is read too (`live/log_tail/libtest.rs`):
  its `Running …` and `Doc-tests …` lines name the binary under test and
  each `test … ok` counts, as the status `testing aura_ui_terminal: 812
  tests run` (libtest prints no total up front, so the bar's test count
  stays empty); a `FAILED` test, a test running past 60 s and a failed
  `test result:` are lines. Before, such a run said nothing for its whole
  test step and read as stuck while it worked (r110, 2026-12-06). The
  status and count go out at most once a second.
- **Pushed, not polled.** The runner's node serves its feed on
  `WS /v1/queue/live` (what it sent so far first, then each event; a
  ping every 20 s). The hub follows it (`RunnerLink::follow_live`) while
  its queue has entries waiting or running, so an idle runner can still
  hibernate, and opens it again after 2 s, doubling to 60 s, when it
  drops. Each event goes into the hub's own feed under the hub's id (the runner's, once a mirror named it) for
  the entry. A step that begins or a run that ends wakes the hub's poll
  at once (`RunnerLink::poll_now`), so the tab's states follow within a
  moment; the 15 s poll stays as the fallback, and the runner's page
  carries a running entry's steps so far, so the bars stay right without
  the socket. Without a runner, the hub's own processor reports into the
  same feed: everything downstream reads one source.
- **What reaches the tab.** Lines, the status and the test count go to
  every channel on the repo as `ChannelCommand::MergeLive`, between whole
  queues; a step or an end sends the whole queue again. The queue view
  carries each waiting and running entry live (`MergeLiveView`): its
  steps with their usual times, its last 200 feed lines (each under the
  step it came in), its place in line and when it should start. The feed
  is memory only (the last 300 step and line events, and each entry's
  latest status and count); a tab opened mid-run gets that backlog.
- **The estimate.** A step's usual time is the median of the times it
  took in the newest 10 landed entries that recorded it
  (`estimate::expected`), so one cold build or one docs-only change
  barely moves it. A running bar weighs each step by its usual time: a
  step done counts whole, the step under way counts its time so far
  against its usual time, never past 95% of it, and the test step counts
  its tests run of all when nextest reports them (`progress_at`). Time
  left is what the step under way has left plus the usual time of the
  steps after it; once a step runs past its usual time the tab says
  `longer than usual` instead of guessing. A waiting entry starts when
  the runs under test have finished, then one usual run per free entry
  ahead of it (`estimate::starts_at`); none is guessed while the queue
  holds, nor for a parked entry. Without a landed entry that recorded a
  step, the bar counts steps alike and only the time so far is shown.
- **The tab.** `IN FLIGHT`, pinned under the list in at most a third of
  the panel, has two rows per merge, in the app's info style: its dot,
  title and `4 min · ~6 min left`, then a bar labeled with the step under
  way and, in the test step, `812/2115 tests`. A waiting merge shows
  `#2 in line` (or why it waits) and an empty bar with `starts in ~14
  min`. The running merge's last row in the list says what it does now.
  Its detail opens with `LIVE`: each step with its dot, how long it took
  and what it does, the feed's lines under the step they came in, and
  the test count and status last. While a merge runs, the tab redraws
  every second, so the time and the bar move.

### Seeing a run live

Who is under test, where, and whether the run still talks, without
opening anything; and the run's whole output when that isn't enough.

- **The MERGE RUNNER row.** Its title names the merge under test, its
  owner, PR and step, with how long the step ran of its usual time:
  `q830 · RUS271 #424 · test 4 of ~12 min · since 19:23 · 2 queued`
  (`batch of 3 · test 4 of ~12 min · since …` for a batch; `test 14
  min, usual 12` once it runs long); otherwise where merges land, or
  why they're held, and what waits. The test count joins the step
  (`340/900 tests`) as of the queue's last publish, not every test, so
  the channel list isn't sent again for each one.
- **Where and when last heard.** Each entry says where it is tested
  (`tested_on`: the runner's machine, or `this computer`). A running
  entry's live view keeps when its run last said anything (`heard`, the
  newest feed event), and the queue view when the cloud runner last
  answered a poll (`runner_heard`). A detail shows `Where`, `Heard` and,
  for a cloud run, `Runner  seen 4 min ago`.
- **Quiet, then what it does.** A run that has said nothing for 3
  minutes reads `quiet 4 min` in IN FLIGHT and `Quiet 4 min` in its
  detail, and the runner's heartbeat says what it does meanwhile ("Heartbeat
  and run state" below): `quiet 17 min, working` while its check uses
  CPU, `idle 6 min, likely hung` once its processes sat still for 5
  minutes, `no heartbeat for 3 min` or `its check's processes are gone`
  when it is dead. Idle past 5 minutes and dead read as stuck: red, the
  dot drawn failed, and the MERGE RUNNER row turns red with `q830: idle 6
  min, likely hung`. Working never does, however long it is silent.
  Without a heartbeat (a runner from before it beat, a step that runs
  no check, or a feed that doesn't reach the hub) silence says only
  that nothing was heard: past 10 minutes the run reads stuck once its
  step has also run half again its usual time
  (`MergeLiveView::on_time_at`; at once when no usual time is known),
  `no word for 21 min` and on the row `q830: no word from the run for
  21 min; test is past its usual 12 min`. Before, a 12-minute test
  read stuck at 10 minutes whenever the feed was dark (2026-12-11). A
  queue with a merge under test is published again every 30 s while
  nothing changes, so a run that went silent still turns stuck on
  screen.
- **A recycled runner's feed.** The hub follows the feed of the link
  it polls: a recycle, replacement or move links the runner anew, and
  the feed is followed on the new link within 15 s, even while merges
  keep the queue busy (`RunnerHook::follow_while_busy`). A feed that
  can't be opened is logged as a warning once per streak. Before, the
  old link's dark feed was followed until the queue went idle, and a
  busy evening's runs all read silent (2026-12-11).
- **Each run's whole log.** The queue's own feed writes each run's
  output to `<work>/logs/<entry>-<attempt>.log` as it goes
  (`live::RunLogs`, the newest 30 kept): a header naming every entry of
  the run, each step as it starts, the integrator's own lines
  (`Feed::say`), the check's raw output as the log tail reads it, and
  how the run ended. The runner's node serves them on
  `POST /v1/queue/log` (`{id, attempt?, from, entry?: [branch, head]}`,
  at most 1 MB a read, cut on a whole line; `404` with `no such run log`
  when it has none). A runner whose id for the entry differs finds it by
  branch and head.
- **The merge runner's panel.** Clicking the MERGE RUNNER row opens a
  panel over the chat, as a member's row opens its chat
  (`DetailView::MergeRunner`), headed `MERGE RUNNER  MRU1 · PROGRAMMED ·
  #zode`. It shows where merges land, what runs now, what waits and when
  the runner was last heard; `RECENT`, the newest 12 queueings, starts
  and ends, read off the entries; then each run (the newest 3 finished,
  then those running) with its steps or how it ended, and its output
  under `OUTPUT` with where the full log is. A finished run shows its
  last 40 lines, a running one up to the newest 5,000; lines left out
  are counted. While the panel is open the UI tells the hub
  (`UiEvent::WatchMergeRunner`), which reads each shown run's log every
  second, from the queue's own logs or the runner's, and sends what is
  new (`ChannelCommand::MergeRunnerOutput`); closing it, opening another
  channel or leaving channels stops that. The panel keeps its bottom on
  screen as output comes; scrolling up stops it (`N more below, End
  follows`), End starts it again. Esc or the close button closes it. It
  has no input: the runner has no chat, and keys scroll the panel.
- **A merge in full, live.** A click on a QUEUE row opens the merge
  over the chat (`DetailView::MergeEntry`) with its run's output under
  `OUTPUT`, fed by the same watch. The first part each watch sends is
  marked `restart` (`RunOutput::restart`): it is the log from its start
  (or its last 1 MB) again, so the UI replaces what it held rather than
  adding the log a second time on every reopen. The UI holds a run's
  newest 20,000 lines (`RUN_LINES`), split and cleaned (the last `\r`
  segment, no escape sequences, tabs as spaces) once, as they arrive.
  The panel counts each line's wrapped rows once, keeps the counts
  between frames (`app/apps/channels/output_rows.rs`, keyed by run,
  generation and width) and lays out only the rows on screen
  (`renderer/detail/source/run.rs`), so a frame costs the same on a run
  of fifty lines or fifty thousand (`docs/performance.md`, "Merge queue
  live run view"). It opens at its top and follows the output once
  scrolled to its bottom. The merge runner's panel still shows a
  running run's newest 5,000 lines and a finished one's last 40.
- **QUEUE rows name their entry.** Each row's state line starts with
  the entry's id (`q858 · queued 1 minute ago`), which `waits behind
  q830` refers to. A landed row ends `landed as 5c896bb4`, the commit
  it became on the target; another finished row without a PR ends
  `pushed c192cbfc`, the branch head it was pushed at. The detail says
  `Pushed` and `Landed`.
- **What the coordinator reads.** `queue_status` gives each entry's
  `tested_on`, and under `testing.live` one object per run under test:
  `step` and `step_said`, `status`, `percent`, `elapsed_minutes` and
  `minutes_left` against the usual step times (`over_usual` once a step
  ran past its usual time), `tests` (`done`, `total`), the newest 5
  feed lines (`last_lines`, each cut to 200 characters, a failed one
  marked `failed`), `heard_at`, `quiet_minutes` once it has been quiet
  3 minutes, `state` (`talking`, `quiet`, `working`, `idle`, `dead`) and
  `state_said` (its label), `stuck` as the state says, `heartbeat_at`,
  `check` (the heartbeat's facts of the check running, below), and for
  a cloud run `runner_heard_at`.
- **Heartbeat and run state.** Output silence alone can't tell a busy
  run from a hung or dead one: q1381 read `quiet 17 minutes, stuck, 97%,
  compiling aura` in its test step, then landed (PR #843). So the run's
  feed beats (`live/pulse.rs`): from `Feed::begin` to `Feed::end`, every
  15 s, a `pulse` event for each entry of the run, which the feed keeps
  as each entry's latest (like the status), not as history. While a
  check runs (`followed_check` hands it a `CheckWatch`, which
  `run_check_on`'s process group and the log follower's counts fill in),
  the pulse carries the check: its `command`; what it `running` now (its
  first cargo command, else its newest process that isn't a shell);
  whether its group is `alive`, its `processes`, the CPU seconds they
  used (`cpu_secs`, those of children they waited for included); how
  long it has gone without moving (`idle_secs`: under 2% of a CPU, no
  crate compiled, no test finished); `compiled` and `tests_finished` from
  its log; and `tests_running`, the longest first with their seconds:
  each nextest test process (`deps/<crate>-<hash> --exact <test>`), each
  libtest binary, and each test libtest said runs over 60 s. Processes
  are read from `/proc` on Linux; elsewhere `alive` is unknown and only
  the log's counts move it. The hub mirrors the pulses like every other
  event, and the tab takes them (`LiveUpdate::Pulse`) without counting
  them as the run speaking. From the latest pulse, a quiet run is
  `working` (its check moves), `idle` (alive, but still for 3 minutes;
  stuck after 5), or `dead`: its check's processes are all gone, or the
  heartbeat is late by three beats (at least 60 s), which is also what a
  hub whose live socket to the runner dropped sees. A pulse without a
  check, or no pulse at all, leaves silence to decide (`quiet`). An
  example of a run's `testing.live` entry in its test step:

  ```json
  {"id": "q1381", "step": "test", "percent": 97,
   "status": "compiling aura", "quiet_minutes": 17,
   "state": "working", "state_said": "quiet 17 min, working",
   "stuck": false, "heartbeat_at": "2026-12-09T10:41:05+00:00",
   "check": {"command": "bash .aura/queue-check.sh test",
     "running": "cargo nextest run --no-tests=pass -p aura-app",
     "alive": true, "processes": 6, "cpu_seconds": 2480,
     "idle_seconds": 0, "crates_compiled": 412, "tests_finished": 0,
     "tests_running": []}}
  ```
- **A line when a run starts.** As each attempt starts testing, the
  channel's coordinator gets a line in its chat at once, which starts no
  turn: `Merge queue: q830 started testing: #424 RUS271
  aura/live-queue-tab-rus271 on aura-queue-8ca3 (waited 15 h 25 min)`,
  or `(attempt 2)` for a later attempt. Each `(entry, attempt)` is told
  once, and the first look at a repo's queue tells nothing, so a
  restart doesn't replay old starts. Landed, failed and parked lines
  still gather for 120 s into one notice.
- **A merge in full.** Clicking an entry on QUEUE opens it over the
  chat, as a member's row opens that member's chat
  (`DetailView::MergeEntry`), headed `MERGE Q830 LEXER` with its state
  and a close button; QUEUE keeps its list beside it. It shows every
  fact, the run as it happens and, last, the run's `OUTPUT` with where
  the full log is: the hub sends that run's log while the panel is open
  (`WatchMergeRunner` with its `entry`), as it does for the runner
  panel's runs. Its links (branch, PR, agent, the actions) work as on
  QUEUE. A merge under test is marked by the spinner on QUEUE, in IN
  FLIGHT and in the to-do drawer, in place of its dot.
- **Merges in the to-do drawer.** In a channel the drawer lists its
  merges as rows of their own, owned by MQ, never in an agent's
  `todo_write` list: `Land #424 lexer (q830)` over `MQ · test 812/2115 ·
  4m` (or `#2 in line · ~14 min`, `parked: …`, `landed 9f8e7d6`, and in
  red `failed: …` or `no word for 12 min`). A channel's chat shows the
  merges pushed from it, a member's chat those the member pushed. Each
  follows the todo shipped with its branch; one that ended in the last
  24 hours moves under the history. A click opens the merge runner's
  panel with that run's heading on top (at its bottom when the panel no
  longer shows the run), until scrolled. The todo itself is done on the
  push (see [software-factory.md](../../../docs/software-factory.md)).

### Why nothing runs

An entry that says `next in line` for long, with no hold and no broken
target, used to say nothing more (q1448, 2026-12-10), and a land step
waiting on GitHub read as silent until the processor cut it off at 30
minutes (r302). Now the queue says why.

- **The processor's last look for work.** Each turn of the processor's
  loop notes what it found (`processor/claims.rs`, `ClaimNote`): the
  queue's lock held by another process or not to be taken, the landing
  lease held by another owner (until when) or unreadable, the lease free
  but not this queue's to take (`standby`), the GitHub login refused, a
  drain, a step under way, nothing to start, or a failed step; with when
  it looked and since when it finds the same. It is memory only. The
  runner sends its note on its page (`RunnerPage::claims`); a hub that
  follows a runner shows the runner's, and its own again once it lands
  itself (a hand-back, a fallback, a stop).
- **What the entry next in line says.** While nothing runs, `waits`
  explains the head of the line from that note: `next in line, but the
  landing lease is held by hub:… until 10:20 UTC (since 10:02 UTC)`, `…
  but the queue's GitHub login is refused`, `… but the queue's processor
  last looked for work 12 min ago` (a loop that stopped turning; it turns
  every 15 s while it waits), `… but the queue's processor started a step
  7 min ago and hasn't started it`, or `… but the queue's processor found
  nothing to start at 10:05 UTC: it may not have this entry` (a look made
  a minute or more after the entry was queued). A fresh look about to
  start it leaves `next in line`. Entries behind it say what they wait
  behind, as before.
- **Whether a runner is alive.** Only the hub knows whether its runner
  answers, so the app adds that (`factory/stall.rs`): a runner that is
  unreachable, can't start or is still starting comes first, since its
  note is as old as its last answer (`next in line, but no runner is
  alive: aura-queue-8ca3 is unreachable: merges wait, last answered at
  10:12 UTC (connection refused)`); a runner that answers but sent no
  note (a build from before it) and has started nothing for 5 minutes
  reads `… but aura-queue-8ca3 answers but has started nothing for 6
  min`. `queue_status` gives `runner` (`machine`, `state`, `alive`,
  `hub_lands`, `heard_at`, `last_error`, `trouble`) and `processor`
  (`state`, `blocks`, `looked_at`, `since`).
- **What the land step waits on.** The integrator names each wait
  (`Feed::wait_on`): `GitHub check cargo test on PR #889`, GitHub
  preparing the test merge or checks registering, a read of the target
  on the remote, a read of the PR, the landing push, the branch's
  deletion. It becomes the run's status at once and rides on every
  heartbeat with when it began (`Pulse::waiting`). A quiet step with a
  wait and no check reads `waiting` (`quiet 12 min, waiting 11 min on
  GitHub check cargo test on PR #889`), never stuck; `queue_status`
  gives `waiting_on` (`what`, `since`, `minutes`). GitHub's check runs
  name the job rather than its suite when both are pending.
- **A check that never finishes.** The land step waits only for the
  checks the target requires (see "Which GitHub checks gate landing"
  below). One of them pending past
  `QueueConfig::github_check_limit` (20 minutes, under the 30-minute cut
  off) fails the entry naming it: `GitHub check cargo test on PR #889 was
  still pending after 20 min, past the queue's limit; nothing landed`.
  The limit is a backstop for required checks, and for every check when
  the required ones could not be read.
- **A line in the channel.** The service looks again every 30 s while
  entries wait or run, and the channel's coordinator gets a line in its
  chat, starting no turn, once per spell: `Merge queue: q1448 has been
  next in line for 6 min and no run started: <why>` once the line has
  been idle 5 minutes (the supervisor recycles a runner at the same
  time), and `Merge queue: q1447's land step went quiet: quiet 5 min,
  waiting 5 min on GitHub check cargo test on PR #889` once a run's step
  said nothing for 5 minutes, each per attempt and step.

### Which GitHub checks gate landing

The queue builds and tests each merge itself, then pushes exactly that
tested merge commit to the target. GitHub's CI runs on the PR's head and
GitHub's own test merge, never on the commit that lands, so waiting for
it adds no test of what lands: it is a policy choice. The queue takes
that policy from GitHub (decided 2026-12-08, after GitHub's `cargo test`
hung on three aura-app terminal tests and held every landing, PR #889
among them):

- **Required checks only.** Before it reads any check, the land step
  reads which checks the target requires (`Forge::required_checks`,
  `forge/gh/required.rs`): the required status checks of its branch
  protection, from the branch's own record (`branches/<target>`, which
  plain read access sees; the `protection` endpoint needs admin), and
  every active `required_status_checks` rule that applies to it
  (`rules/branches/<target>`, repository and organization rulesets
  alike). It then counts only the check runs and commit statuses so
  named, on the PR's head or its test merge, and no check suite
  (`CheckGate::Required`). The queue's own `aura/merge-queue` status
  never counts: it sets it itself, after this wait. The run's log says
  which checks it waits for.
- **A required check not reported yet** is pending under its name
  (`lint (required, not reported yet)`), so the land step waits for it
  and the 20-minute limit above fails it if it never comes, as GitHub
  would keep a merge button blocked.
- **A required check that fails on the target too** is not the entry's
  fault. When one fails on the PR, the land step reads the same check
  on the target's tip (`Forge::commit_check`, `forge/gh/checks/tip.rs`:
  the tip's latest check runs and its statuses so named, whatever PR
  they ran for). Failed there as well, the target is red on its own: the
  entry is held as a broken target (`HoldKind::TargetBroken`, naming the
  check, with the target's tip and its commits since the queue last
  landed as suspects), parked at that tip uncharged, and runs again once
  the target moves (or after 2 hours), as when the diagnosis finds a
  test failing on the plain target. Other entries still run, so the fix
  lands. A tip that passed the check, hasn't finished it, has none so
  named or can't be read fails the entry as before, as does any check
  failing under the every-check fallback below. Before, every entry
  failed on a red `main` and each author was told to fix it on their
  branch.
- **None required: no wait.** The land step reads no check and lands
  the tested merge at once (the run's log says `main requires no GitHub
  check; landing waits for none`).
- **A failed read** (no access, GitHub unreachable, an answer it can't
  parse) never reads as "none required": the land step waits for every
  check suite, check run and status GitHub reports (`CheckGate::All`),
  as before, with the 20-minute limit, and its status says so: `waiting
  on GitHub check cargo test on PR #889 (every check: main's required
  checks could not be read)`. A suite still unfinished with no check
  run 2 minutes after GitHub opened it is left out: GitHub opens one on
  every commit for every installed app, and an app that runs no check
  (render, cursor and vercel on 2026-12-08) leaves it queued forever,
  which held every landing in three repos until its step was cut off.

To make a check gate landing, mark it required on the target: on GitHub,
Settings, Branches (branch protection, "Require status checks to pass")
or Settings, Rules (a ruleset with "Require status checks to pass"), and
add it by its job name (`cargo test`) or status context. To stop a check
from gating landing, remove it there. Nothing in the queue's config
changes either way. On 2026-12-08, `main` of `cypher-asi/aura-harness`
was unprotected and had no active rule, so no GitHub check gates its
landings.

### The queue's status on a protected target

`/github protect` (or a ruleset made by hand) protects a target so only
the queue lands on it: a ruleset requiring the status `aura/merge-queue`
from Aura's GitHub App, blocking force pushes and restricting deletions,
with nobody on its bypass list (configuration.md, "Only the merge queue
lands on `main`"). GitHub checks a pushed commit's statuses when the
push arrives, and takes a status only on a commit it already has, so the
land step reads the target's required checks once (above) and, when they
name `aura/merge-queue` or can't be read:

1. pushes the tested merge to `aura-merge-queue/<target>`, a branch of
   the queue's own, force-updated each landing and left in place after
   (`integrate/stage.rs`); a failed push holds or fails the entry as a
   failed landing push does;
2. posts success on the entries' heads and on that merge; when the
   target requires the status, the merge's status must take, else
   nothing is pushed and the queue holds, saying the runner's token
   likely lacks Commit statuses write (after a failed read it is posted
   as well as it can be, and a target that did require it refuses the
   push);
3. fast-forwards the target to that merge, as before.

A target that doesn't require the status lands as before: no staging
push, and the statuses stay best-effort. The repository's workflows run
on pushes to `main`, so the staging push starts no CI.

## 5. The lease

The lease is a ref on the repo's remote, `refs/aura-queue/lease`, pointing
at a commit whose message is a small JSON record:

```json
{"owner": "runner:aura-queue-cypher-asi-aura-harness", "epoch": 7, "expires_at": "2026-11-29T05:10:00Z"}
```

It has no file tree and nothing else: no queue state, no logs, nothing
that could leak from a public repo.

- **Take.** Read the lease. If it is yours, or has expired (plus a
  2-minute margin for clock skew), push a new lease commit with
  `--force-with-lease=refs/aura-queue/lease:<sha read>`: a compare and
  swap on GitHub. Taking a lease from another owner increments `epoch`.
- **Renew.** Active steps renew every 30 s. Idle and drained processors
  normally check every 15 s. The grant lasts 2 minutes, then the same
  2 minutes of skew apply. After a crash an eligible, healthy standby
  can take over 4 minutes from the last renewal, plus up to one 15 s
  polling interval and Git latency. This is not a deadline: outages,
  clock differences, a closed takeover gate or slow Git can delay it.
- **Rollout.** The example above is the legacy format. New commits add a
  random `nonce` on every write (Git skips the lease check on identical
  objects) and `grant_until` for the new grant. New readers use that
  earlier expiry. The wire `expires_at` still says 10 minutes so older
  coordinators subtracting 10 minutes don't classify a live lease as stale.
  Old readers ignore the additions. Legacy grants without `grant_until`
  keep their absolute expiry; allow 12 minutes including skew if either
  side is old. Renewal age inferred by a new reader for an old grant may
  look up to 8 minutes too recent. Upgrade both desktops and runners to
  get the faster crash path. Rollback needs no ref edits; explicit release
  dates the lease expired for both versions.
- **Land, fenced.** Every push that moves the target is one atomic push
  that also renews the lease:

  ```text
  git push --atomic --porcelain origin \
      --force-with-lease=refs/aura-queue/lease:<my lease sha> \
      <tested commit>:refs/heads/main <renewed lease>:refs/aura-queue/lease
  ```

  The target update is not forced (fast-forward only), as today. If anyone
  took the lease since, GitHub rejects the whole push and the target
  doesn't move. Safety never depends on clocks: a holder whose clock is
  wrong, or that was paused for an hour, still can't land after losing the
  lease. Clocks only decide when a lease may be taken over.
- **Release.** The holder pushes a lease commit with `expires_at` in the
  past, again as a compare and swap.
- **Release by hand.** A channel's coordinator may release a lease whose
  holder stopped renewing it (`queue_release_lease {reason}`, after
  `queue_lease` reads it `stale`): the same compare and swap to the same
  owner and epoch dated expired, on the sha read, made only while the
  lease still says what was judged. A holder is `live` while it renewed
  within 4 minutes, `stale` after that only on longer configurations,
  and `expired` at the effective expiry plus skew. New default grants
  go straight from live to expired. Ordinary release refuses live leases; an
  expired lease needs no release. The queue waiting on the lease claims
  it at once, not a poll later. Each release is kept in the queue file
  (the newest 20) with who, why, whose lease and when it was last
  renewed, written to the swarm journal, shown on the QUEUE tab until a
  merge lands after it and in `queue_status` (`lease_released`), and told
  to the owners of the waiting entries
  (`lease/release.rs`, `lease/standing.rs`, `processor/lease_release.rs`).
- **Since when it is free.** A queue waiting on another holder says when
  the lease is free to take, not only when it runs out: `held by X until
  00:45 UTC, free to take from 00:47 UTC unless renewed`. At 00:46 it is
  still held: the skew margin is part of the wait.
- **Never held for good.** A holder that stops renewing without
  releasing (a crash, a machine gone, a hub closed) loses the lease at
  `expires_at` plus the skew: the next claim of any other owner that may
  take leases (a runner, or a hub whose gate is open) takes it at
  `epoch + 1`. This was checked against the code and is tested
  (`tests/it/lease.rs`). The one way it could be held for good was a
  lease commit whose message isn't a lease record (written by hand, or
  by another version): every claim failed to read it. Such a lease is now
  held by `unreadable` for the configured TTL from commit time plus skew.
- **Desktop restart.** Sessions remain distinct even in the same checkout.
  On app shutdown the processor settles Git work (up to 20 s), saves any
  interrupted run and checks durable idle state under the processor lock.
  It releases its own revision under the push lock within the shutdown
  budget. The next session can claim immediately and transfer directly
  to a verified cloud successor. A processor-only restart keeps ownership.
  Verified local handback wakes the lease waiter after reconciliation.
  Abort, uncertain cleanup or a lost CAS never proves release: read the
  remote again and respect any outstanding grant.
- **Operator takeover.** Only on explicit operator instruction, a channel
  coordinator can read `queue_lease` and pass its top-level `revision` as
  `queue_release_lease {reason, force_revision}`. This replaces another
  upgraded desktop's exact lease with this eligible local desktop at the
  next epoch, not an unlocked interval. A paused writer's atomic push
  fails; if its landing or renewal wins first, the reviewed revision is
  invalid. Reinspect rather than retrying blindly. No force for a closed
  gate, legacy writer, managed runner, unreadable lease or this session.
  Use verified handback or wait for normal expiry instead. This operation
  does not move the target or switch the runner.
- **One hub queue per repo.** A hub opens one queue, and so one
  `RunnerHook` and one lease owner, per repo: separate clones of the repo
  share it ([software-factory.md §4](../../../docs/software-factory.md#4-the-merge-queue),
  "One queue per repo"). A
  second hub queue of the same repo started the runner again every two
  minutes, each start replacing the runner's token, which knocked out
  the other queue's and filled the log with `401 Unauthorized`.

A repo with no remote (a local target) has no runner and no lease; its
local `ProcessorLock` is enough, as today.

### Why no entry lands twice

An entry has landed when its head is an ancestor of the target. Every run
already checks that first (`Integrator::landed`, the `on_target` check in
`pull_request.rs`) and marks the entry merged without pushing, recording
the merge that took the head in. A new owner working from a stale copy
of the queue can only re-run an entry, find it on the target, and record
it as merged. It can't land it again.

A run cut off before its push lands nothing, and its retry builds the
same merge commit again: the queue writes each merge from its tree with
fixed parents (the target, then the agent's head), identity, message and
dates (the later parent's), so the same target tip and agent head always
give the same commit id (`integrate/stamp.rs`, roadmap 3.4). A branch tip
the queue made is never merged; the agent's own head under it is
(`integrate/agent_head.rs`).

### Why no entry is lost

Every entry is in the hub's journal before it reaches the runner, and in
the runner's queue file once acknowledged. Each owner's queue file is
replaced atomically and recovered at start (`QueueState::recover`). On a
switch-over, the new owner starts from the union of both (§6).

## 6. Hand-off and fallback

| Situation | What happens |
|---|---|
| Runner turned on | The hub finishes its running entry, releases the lease and calls `handoff` with its queue. The runner imports the entries it lacks, takes the lease and starts. |
| Runner unreachable, lease still live | The hub keeps journalling pushes and retrying. It doesn't land, because the runner may still be landing behind a network partition. |
| Runner unreachable, lease expired (4 min upgraded, 12 min legacy) | The app's hub keeps waiting and starts the runner again every 2 minutes; merges land on the runner only. Its supervisor recycles the runner twice, then replaces its machine (§4 item 5). Nothing lands here unless the user chooses it (P8). |
| Runner back while the hub holds the lease (the user asked for the cloud again after landing here) | The runner sees a lease that isn't its own and only serves reads. The hub finishes its running entry and hands back as on turn-on (`LinkState::HandingBack` meanwhile). Entries the runner finished since the hub's last mirror are reconciled by `updated_at`: the newer record wins. |
| Runner stopped (its instance's Stop in AGENTS, `/cloud stop-runner`) | `release` on the runner, `handoff` in reverse: the hub imports the runner's queue and takes the lease. A user stop persists across app restart. Local eligibility opens before remote cleanup; a live remote lease still fences landing. See [cloud outages](cloud-outages.md). |
| Runner landed but never reported it | The runner pushed the merge (and renewed the lease in the same push), then stopped before saving the entry as merged, and still answers polls with it under test. The hub sees the entry's head on the target, and on the next poll, with the runner still reporting it running, records it merged with the landing merge commit (§4 item 2). With no run left and its lease run out, the app's supervisor recycles the runner (§4 item 5). |
| The app recycles a runner | A start of the same spec only answers with the runner the node already runs, stuck or not, and a stuck node may not answer a restart (`POST /v1/queue/restart` is still served, but nothing relies on it). So a recycle works on the machine: hibernate, wait until asleep, wake with the hub's build installed, claim, start. The new runner takes its own lease back (same owner, kept on disk) and recovers its run, which finds a landed head on the target and is recorded merged without landing twice. Two recycles that land nothing, with the lease run out, replace the machine with a fresh one under the same name; the queue is never handed back (P8). |

The one stale case: the runner failed an entry after the hub's last
mirror, then became unreachable. The hub still has the entry as queued,
so it runs it again. A real failure fails again (the agent may get a
second notice, saying the same thing); a flaky one may now pass and land,
tested. Nothing untested lands either way.

## 7. Batching

`batch = N` in `.aura/merge-queue.toml` sets the largest batch, at most
8. The default is 1: no batches, so each entry's own checks pass before
it lands, one at a time. **This repo runs batches of 4** (`batch = 4` in
its `.aura/merge-queue.toml`, since 2026-12-03, §12): with 15 entries
waiting at 4 to 5 minutes each, one at a time left the queue an hour
behind. The queue reads the size from the target's config file at each
step (`GitIntegrator::configured_batch`), so a change to it takes effect
on the next run after it lands, with no restart; `batch = 1` turns
batches off the same way.

### When a batch fails

- **A failing batch never lands a broken entry.** Nothing of a failed
  batch lands; the target only ever moves to a tested chain tip, in one
  push. Its entries go back to their places uncharged, and the next run
  tries half as many (bisection, below) until the culprit runs alone,
  fails with its own report and is the only entry failed.
- **A passing entry isn't stuck behind a failing one.** Once the culprit
  is out, the entries before and after it are tested together again and
  land; with a culprit at the front, the two behind it land as their own
  batch (`tests/it/batch.rs`, a culprit in the middle and at the front).
- **What happened outside the queue is settled first.** Right after a
  batch's fetch, an entry whose head the target already holds, whose PR
  was merged on GitHub, or whose branch is gone leaves the batch with
  its own record, and the others are batched again at once, at the same
  size (§10, "Pushes from outside the queue").
- **What isn't the entries' fault is decided first.** A conflict, a
  commit gone or a closed PR cuts the chain before anything is tested,
  and that entry runs on its own next. A failing test is rerun on the target (a broken
  target parks the queue) and on the batch tip (a flaky test passes),
  as for one entry. Tests that passed on the target's current tip when
  rerun there aren't rerun there again: every round narrowing down one
  failure runs on the same tip until something lands, and each of those
  reruns checked the target out and ran them on it (q1260 on 2026-12-06:
  three rounds of 12 to 14 minutes). A batch that runs past the entry
  timeout lands nothing more and the next entry runs alone.
- **Repeated failures fall back to one at a time.** Every failed run
  halves the size tried next and every pass grows it by one, so a run of
  failures soon tests entries alone.

### Building a batch

The processor claims up to `N` waiting entries, oldest first, that land
the same way (same remote, through PRs or by push). The integrator builds
a chain on the latest target `T`, each step a merge commit exactly as a
single landing makes one (the target first, then the branch, with
generated files resolved, built the same way on every run, so a rebuilt
chain has the same ids):

```text
T ── M1 ── M2 ── M3 ── M4        Mi = merge(M(i-1), head of entry i)
     │     │     │     │
     e1    e2    e3    e4
```

An entry that conflicts with the chain, is already on the target, or
moved since it was claimed **cuts the chain**: only the entries before it
are tested, and it runs next on its own, exactly as today.

### Testing and landing

The checks run once, on the chain's tip `Mk`, with `AURA_QUEUE_BASE=T` so
`scripts/queue-check.sh` selects the projects the whole batch changes
(RUS202). Without it the script would diff `HEAD^1..HEAD`, which for `Mk`
would see only the last entry. Within the harness it then checks only the
crates the batch's changes can break: the members whose folders `T..Mk`
touches and every member depending on them (`docs/monorepo.md`). They run
with `AURA_QUEUE_BATCH=1`, so tests run `--no-fail-fast`: every failing
test is reported, and bisection knows what each entry breaks, where a lone
entry's check stops at its first failure.

On a pass:

1. Nothing is pushed to the PR branches: each keeps the agent's head,
   which `Mi` has as its second parent (a queue pushing `Mi` to the
   branch first made a retry merge its own merge again: q874, roadmap
   item 5).
2. Each PR is read once; it must be open with the head it was tested at.
   Any other head, or a closed or merged PR, ends the batch. An entry
   whose PR was closed, merged outside the queue or moved fails or
   retries on its own, as today, and cuts the batch (below).
3. The target must still be `T`.
4. **One** atomic, fenced push moves the target from `T` to `Mk`. GitHub
   marks every PR merged, since each head is now on the target. The target
   never points at an untested `Mi`: it goes from `T` straight to the
   tested `Mk`.

Each entry records `merged = Mi` and a note naming the batch and the
tested commit (`landed in batch q110 to q113, tested as 3f2a1c9`).

A prefix `M1..Mj` lands only if `Mj` itself was tested. When step 2 cuts
the batch at entry `i`, the prefix `M(i-1)` wasn't tested on its own, so
nothing lands from that run: the entries before `i` go back to the front
of the queue and are tested again as their own batch, rather than landing
an untested prefix.

### Bisection

A failed batch says only that some prefix fails. The processor keeps `f`,
the shortest prefix known to fail on the current target, and an
adaptive size `s` (start at `N`, halve on every failed run, grow by one on
every pass, between 1 and `N`):

```text
k = min(s, waiting)            when f is unknown
k = max(1, f / 2)              when f is known
k == 1: run the entry alone, exactly as today (full PR report)
        merged → f = f - 1 (unknown at 0);  failed → f = unknown
k > 1:  test the prefix of k (the chain commit Mk)
        passed → land k entries; f = f - k
        failed → f = k
```

A broken target, a flaky test and an unreachable forge are decided first,
exactly as for one entry: a failed batch goes through the existing
diagnosis (rerun the failing tests on `T`; rerun them on `Mk` once to spot
flakiness). Only a batch whose failure is its own goes to bisection.
A check that is a script (`.aura/queue-check.sh`) is diagnosed too: it
runs again whole on the merge, then on `T` with `AURA_QUEUE_TIP` naming
the merge (so it covers the crates the merge did) and `AURA_QUEUE_TESTS`
the failing tests (so it runs only those). Until 2026-12-04 a script check
was never diagnosed (`merge-queue-reliability.md` §4.2).

Only an entry that fails **alone** is failed and reported to its agent.
A failed batch reports nothing to PRs beyond a pending status. So agents
get the same notices as today, about their own change, and an entry that
only fails in combination with an earlier one is found exactly. The
earlier ones land first, then it fails alone on top of them.

### What batching saves

Test runs per entry with a busy queue, simulated over 200,000 entries
with independent failures at rate `p` (the algorithm above; the last
column keeps `s` fixed at `N`):

| `p` (test failures) | `N`=1 | `N`=2 | `N`=4 | `N`=8 | `N`=4 without adaptive `s` |
|---|---|---|---|---|---|
| 0 | 1.00 | 0.50 | 0.25 | 0.12 | 0.25 |
| 0.05 | 1.00 | 0.61 | 0.44 | 0.40 | 0.39 |
| 0.10 | 1.00 | 0.70 | 0.60 | 0.59 | 0.54 |
| 0.20 | 1.00 | 0.88 | 0.85 | 0.86 | 0.83 |
| 0.30 | 1.00 | 1.01 | 1.01 | 1.01 | 1.12 |
| 0.45 | 1.00 | 1.14 | 1.15 | 1.15 | 1.70 |

Without the adaptive size, batching loses badly once more than a quarter
of entries fail their checks; with it, the worst case stays within 15% of
one at a time. `N = 4` gets nearly all of the gain at low failure rates,
and small batches keep each bisection short; a repo that wants it sets
it (this one does: `batch = 4`), and the default stays one at a time. Conflicts,
closed PRs and already-landed entries cut the chain before any test, so
they don't count towards `p`. The history file will tell the real check
failure rate; until then, 34 of 75 ids not landing today is an upper
bound that includes all of those.

### Pipelines

One processor per repo checks one batch at a time, so a queue fed by
hundreds of agents waits on a single check however large the machine.
`pipeline = D` (at most 8, default 1) has it check up to `D` batches side
by side instead: one lander, many testers.

1. The processor claims `D` batches' worth of entries (`D` times the
   planner's size) and builds **one** chain of them on `T`, in the queue's
   worktree, as for a batch.
2. The chain is cut into segments of the planner's size. Segment `j`'s tip
   is the chain commit after its last entry, so each tip holds every
   entry before it: the tips are exactly what landing them in order
   would test.
3. Every tip is checked at once. The first runs in the queue's worktree,
   with the full diagnosis and the live feed. Each other one runs in a
   worktree of its own (`work/worker-k`, with its own build cache
   `<CARGO_TARGET_DIR>-worker-k` and its own log), with `AURA_QUEUE_BASE=T`
   and `AURA_QUEUE_BATCH=1`.
4. The longest run of passing segments from the front lands, in one
   fenced push to its last tested tip, exactly as one batch does. The
   first failing segment's entries go back uncharged as a prefix known to
   fail, so bisection narrows it down next; whatever was checked after it
   is thrown away and goes back uncharged too, since it was tested on top
   of the failure.

While bisection narrows a failure down (and in single mode) one batch is
checked at a time, as before: only a run with nothing failing pipelines
(`Planner::pipelines`). A failure on a worker isn't diagnosed there: it
only ends the run at that segment, and the segment is checked again in
the queue's worktree, with the full diagnosis, as the known failing
prefix. Worker worktrees are prepared one after another, since git locks
the repository to add a worktree, and their checks are killed with the
run when it ends early.

Wall-clock checks per entry with a busy queue (`batch = 4`, simulated as
in "What batching saves"), and in brackets the checks run, which is what
the runner's machine pays for:

| `p` | `D`=1 | `D`=2 | `D`=4 | `D`=8 |
|---|---|---|---|---|
| 0 | 0.25 (0.25) | 0.12 (0.25) | 0.06 (0.25) | 0.03 (0.25) |
| 0.05 | 0.44 (0.44) | 0.32 (0.49) | 0.25 (0.58) | 0.21 (0.74) |
| 0.10 | 0.61 (0.61) | 0.48 (0.68) | 0.40 (0.82) | 0.35 (1.10) |
| 0.20 | 0.86 (0.86) | 0.72 (0.96) | 0.63 (1.20) | 0.60 (1.76) |

With checks that rarely fail, `D` batches side by side land `D` times as
fast for the same checks. The more entries fail, the less a pipeline
gains, and the more of its checks are thrown away. So what keeps a queue
of thousands of agents moving is entries that pass: the pre-ship check
below runs the queue's own check before an agent ships, and leaves the
queue little to fail. A runner of 8 vCPU checks two batches side by side
well; a pipeline of 4 or more wants a larger machine (§8), since every
segment builds at once.

### Trees

A pipeline throws away everything after its first failing segment.
`leaves = L` (at most 8, default 1, which is no tree) has the queue run
as a two-level tree instead, in rounds (`crate::tree`; the design is
`.aura/plans/merge-tree-of-runners_5e1d7a20.plan.md` at the monorepo's
top):

1. **Leaves.** Each new entry goes to one of `L` leaves: the one whose
   entries change the same folders (its files' folders, a crate deep;
   generated files and changelog fragments don't count), unless that leaf
   holds more than twice the mean and more than a group, else the leaf
   holding fewest (`tree::assign`). In a round every leaf checks one chain
   of its own entries on `T`, on a check worker of its own (`work/worker-k`):
   a new group of up to `batch`, or half of a chain that failed. A leaf
   never lands; a group it passed waits for the root. A leaf with 16
   passed entries waiting takes no new ones.
2. **Root.** In the same round the root merges up to 8 passed groups,
   taken in turn across the leaves, onto `T`, and checks the result in the
   queue's worktree with the full diagnosis. A group with an entry that
   won't merge with the groups before it is left out and goes back to its
   leaf, which merges it with main again.
3. The root passed: everything in it lands in one fenced push. It failed:
   the tip after each of its groups but the last is checked at once on
   the workers, the groups before the first failing one land, and that
   group goes back to its leaf, which narrows it down by halves while the
   root goes on with the others.
4. An entry narrowed down to itself, or one that can't join its leaf's
   chain, runs on its own after the round, exactly as without batches:
   that run lands it or fails it with its own report.

Between rounds every entry is back in its place in the queue, uncharged,
with what it waits for ("passed its leaf's check; waits for the root");
the processor only remembers which leaf holds it (`tree::forest`), so a
restart costs checks, never correctness. Only a checked tip lands.

Each entry a tree holds also says where it is, for a view to draw
(`MergeEntry::place`, `tree::place`): its leaf, and `waiting`,
`checking`, `narrowing`, `passed`, `root` or `alone`. The processor
writes it when a round starts and when it puts an entry back, beside the
sentence above, and it goes when the entry starts a run outside the
tree, finishes, or is put back by anything else. The queue never reads
it back: a lost or wrong place changes a picture, not what runs or
lands. The hub mirrors it with the rest of the runner's record, and the
SWARM tab's graph draws the leaves and the root from it
(`docs/design-system.md`, "Swarm view"); `MergeQueue::leaves` gives the
view the leaf count of the target's config.

Landings per check-time with a busy queue, simulated
(`scripts/merge_tree_sim.py`) on the same number of check workers: 7
leaves and the root against a pipeline of 8, `batch = 4`:

| Scenario | Pipeline of 8 | Tree of 7 leaves |
|---|---|---|
| 3% fail, 0.5% break across areas | 4.3 | 17.1 |
| 3% fail, 2% break across areas | 3.2 | 10.8 |
| 10% fail, 2% break across areas | 1.5 | 9.4 |

The leaves are the runner's own check workers for now; a tree of `L`
leaves builds `L + 1` checks at once, so it wants a machine to match (§8).

### Pre-ship check

`preship = "<command>"` in `.aura/merge-queue.toml` has `git_ship` run
`<command>` on the agent's branch, once it is merged with the target and
before anything is pushed, at the top of the agent's checkout, with
`AURA_QUEUE_BASE` set to the target's commit (so `scripts/queue-check.sh`
selects what the branch changes, as the queue does), for at most 30
minutes. A command that fails means nothing is pushed: the agent is told
what failed and fixes it on its own branch, where the queue would have
failed the entry later and sent it back. A command that runs past its
30 minutes, or can't be started, doesn't block: the ship goes on and
says so, since the queue still checks the entry. The command is read from the
fetched target, never from the branch, so a branch can't change what it
is checked with. `AURA_PRESHIP=0` in the agent's environment skips it.
Each run is logged with its outcome and time, and its output kept in
`aura-preship.log` in the checkout's git directory.

A managed cloud machine's checkout has no `origin` to fetch the target
from. There the check is the one the commit the machine was seeded at
names, run against that commit, and one the machine can't run (exit 126
or 127) doesn't block either (`managed-member-slots.md`, "The pre-ship
check there").

**On the runner first.** When the repo's merge runner is linked, the
check runs there, not on the agent's computer. `git_ship` pushes the
merged head to the scratch ref `refs/aura-preship/<branch>` (outside
`refs/heads`, so intake never queues it), asks the runner with
`POST /v1/queue/preship` (`PreshipRequest`: branch, head, base, ref, and
`limit_secs`, what the ship has left after its push), polls
`GET /v1/queue/preship/{id}` every 5 seconds, and deletes the ref once
it has a verdict. The runner fetches the ref, checks it is still `head`,
reads `preship` from `.aura/merge-queue.toml` at `base` (never the
branch's), and runs it in a worktree of its own (`work/preship-<k>`)
with a warm build cache of its own (`<check_cache>-preship-<k>`), one
check at a time beside the queue's checks. Only a check that ran and
failed stops the ship, as on the agent's computer; one that doesn't
finish, or whose ref moved, lets it go on. The check runs on the agent's
computer only when no runner answers: none is on for the repo, it isn't
linked yet or is stopped, the last poll missed, a node from before this
call refuses it, or three status reads fail in a row (a job the runner
lost to a restart is asked for once more first). The ship then says
why (`… (checked on this computer: the merge runner is not linked yet)`).
Scratch refs a ship left behind are deleted by the runner's intake once
unchanged for 24 hours. Jobs are kept in memory for an hour once done.

**Not checked twice.** A check that passes on the runner is kept
(`PassedChecks`, in memory, the newest 64) by the tree of `head` and the
full id of `base`. When the queue then merges the entry onto that same
target commit and gets that same tree, as it does when the target hasn't
moved since the ship, it skips each of its checks the pre-ship command
ran: the same command, or one step of a plain `a && b` chain that passed
as a whole (one with `||`, `;`, a pipe, a lone `&` or a newline covers
nothing, since a step of it may fail while it passes). The entry's result
says `build and test passed on this same code in its pre-ship check, so
not run again`. Another target commit, another tree (a batch, or main
moved) or a runner that restarted runs every check as before. This repo's
`preship` is `build && test`, so it covers both of the queue's checks.

### Formatting first

`.aura/queue-check.sh` runs `cargo fmt --all -- --check` in
`repos/aura-harness` before anything else, in the build and the test
check alike (the pre-ship check runs both), whenever the entry
gets harness crates checked. It takes seconds, where the build it saves
takes minutes. Entries that only change docs, plans or changelog
fragments skip it, as do the diagnosis's reruns of named tests
(`AURA_QUEUE_TESTS`) and `AURA_QUEUE_FMT=0`.

- **The entry's files fail it.** These are the harness `.rs` files the
  entry (or the batch) changes, or every file when it changes
  `rustfmt.toml` or the toolchain pin, or when the script can't tell
  what changed. The check prints rustfmt's diff and ends with the files
  and the fix, inside the lines the queue quotes as the reason:

  ```text
  queue-check: harness: formatting check failed: rustfmt would change 1 file(s) this change brings:
    repos/aura-harness/crates/ui/aura-ui-terminal/src/app/mod.rs
  queue-check: harness: run `cargo fmt --all` in repos/aura-harness, commit and ship again
  ```

- **The target's own files are noted.** A misformatted file the entry
  doesn't touch gives a `queue-check: note: fmt:` line in the entry's
  result, not a failure. Otherwise one bad file on `main` would fail every
  unrelated entry, and the entry that fixes it changes that file.
- **rustfmt that won't parse a file** fails without naming one; that is
  noted and the build, whose compiler error says more, decides.
- **Without rustfmt** the check exits 127 with
  `rustup component add rustfmt` as the fix. The queue reads exit 127 as
  its runner's trouble (`trouble::check_symptom`) and holds instead of
  charging the entry. Runner machines get rustfmt with rustup
  (`aura-engine-cloud` snapshots), and `rust-toolchain.toml` lists it.

### Lints next

Clippy lints every project the entry gets checked with `-D warnings`,
in the build and the test check alike, and since 2026-12-12 it does so
**in the build's own compile**: `.aura/queue-check.sh` makes clippy's
driver cargo's workspace wrapper for each build and test it runs
(`--config build.rustc-workspace-wrapper="<sysroot>/bin/clippy-driver"`,
as `cargo clippy` makes it the wrapper) and exports `CLIPPY_ARGS` as
`cargo clippy -- -D warnings` sets it. Each project's own crates are
then compiled once, by clippy's driver, which lints them and builds
them; dependencies are built by rustc, as under `cargo clippy`. The
build's targets are `--all-targets`, clippy's set. Before, a `cargo
clippy --all-targets` pass ran first, a check-mode compile of the same
crates again.

- **The driver is proved first.** Before anything compiles, the script
  compiles a one-line crate with a `clippy::ptr_arg` finding through the
  driver with those arguments; it must fail naming the lint. When it
  doesn't (the toolchain has no clippy, or a later clippy reads its
  arguments otherwise), the lints run as their own pass, as before, for
  each project the entry gets checked, before Postgres or any build:

  | Project | Command |
  |---|---|
  | harness | `cargo clippy --all-targets <the picked -p crates, or --workspace> -- -D warnings`, in `repos/aura-harness` |
  | gateway | `cargo clippy --all-targets --manifest-path repos/aura-gateway/Cargo.toml --workspace -- -D warnings` |
  | aura-db | the same for `repos/aura-db`, under `SQLX_OFFLINE=true` as its build |
  | zui | the same for `repos/zui` |
  | aura-api | the same for `repos/aura-api`, under `SQLX_OFFLINE=true` as its build; an aura-db change lints it too |

  Without clippy that pass exits 127 with `rustup component add
  clippy` as the fix, which the queue reads as its runner's trouble;
  `rust-toolchain.toml` lists the component.
- **A flag, not a variable.** `RUSTC_WORKSPACE_WRAPPER` would reach the
  tests, and a test that runs cargo on a scratch crate (the eval suite's
  polyglot tasks) would lint it with `-D warnings` and fail. `CLIPPY_ARGS`
  reaches only clippy's driver.
- **Its own artifacts.** Cargo keeps a crate built through a wrapper
  apart from one built without, so the test check and the diagnosis's
  reruns of named tests (`AURA_QUEUE_TESTS`) build with the driver too,
  and find the build check's artifacts. A cache made before this change
  builds each project's own crates once more, the first time (not their
  dependencies).
- **Any warning fails the entry**, one the target already has included
  (unlike the format check's notes): with the toolchain pinned, a new
  warning comes from code, or from a bump of the pin, and a bump runs
  every project's check, so the bump fixes its lints before it lands.
  The output ends with the fix, inside the lines the queue quotes:

  ```text
  queue-check: lints: a warning failed the build (clippy's lints and rustc's warnings are denied as `cargo clippy -- -D warnings` denies them): fix the warnings above (`cargo clippy --workspace --all-targets -- -D warnings` in the project's folder), commit and ship again
  ```

  (The separate pass ends with `queue-check: <project>: clippy failed:
  ...` instead.) A lint now fails the build where it compiles, not
  before the build starts.
- **Skipped** for entries that only change docs, plans or changelog
  fragments (nothing is built), and with `AURA_QUEUE_CLIPPY=0`, which
  builds without the driver.
- **What it saves**, measured in the check jail of a 4-vCPU boxd machine
  (warm cache; an entry changing `aura-core-types`, which nearly every
  harness crate depends on, and `.aura/queue-check.sh`, so every
  project is checked):

  | Step | Before | Lints in the build |
  |---|---|---|
  | jail: push and prepare, per check | 2 to 3 s | the same |
  | fmt, file size, invariants (each check) | 11 s | the same |
  | `cargo clippy` pass, every project | 96 s | none |
  | harness `cargo build` (with its tests) | 350 s | 357 s, lints included |
  | wasm32 lint of the web client | 11 s | 10 s |
  | the other projects' builds (cached) | 2 s | 2 s |
  | **build check** | **473 s** | **384 s** |
  | test check: gates, then nextest (14,225 tests, 160 s), doctests, the other projects' tests | 188 s | 186 s |
  | **both checks** | **661 s** | **570 s** |

  The lints add 7 s to a build that already compiles those crates,
  instead of 96 s of a compile of their own. The first build after this
  change compiles each project's own crates once more (426 s for this
  entry). Mold as the linker in the jail (the node's `RUSTFLAGS`, which
  the jail drops) saved another 17 s on top, against a cold rebuild of
  every jail cache to switch, and was left out; incremental builds, on
  in the jail, were as fast as mold with them off.

### Decided (COO2, 2026-12-06)

Clippy errors had reached `main` twice: the queue's check ran no clippy,
trusting CI with it, while the installed CI ran `cargo clippy` at the
repo's top, where no workspace has been since the `repos/` move, and
the toolchain followed `stable`, so a Rust release could add lints to an
unchanged `main`.

1. **Clippy runs in the queue's check** for every Rust workspace under
   `repos/` an entry changes, with `-D warnings`, sharing the build's
   cache ("Lints next" above). CI no longer keeps that gate alone.
2. **CI runs fmt, clippy and tests in each project's folder**: the
   workflows in `.github/ci-workflows/` (`ci.yml` for the harness,
   `gateway.yml`, `aura-db.yml`, `zui.yml`), installed
   into `.github/workflows/` by a person with
   `bash scripts/install-ci-workflows.sh` (agents' tokens have no
   `workflows` permission; the queue's lands the PR)
   (docs/monorepo.md 10.10). Each installs the pinned toolchain.
3. **The toolchain is pinned** to a version, `1.100.1` in the top's
   `rust-toolchain.toml`, not `stable`. New lints come only with a
   deliberate bump of that file, which runs every project's full check
   in the queue, lints included. The MSRV (1.91.0) stays CI's
   `cargo +1.91.0 check`.

### New config keys and older builds

Hubs and runners from before 2026-12-04 evening read
`.aura/merge-queue.toml` strictly and refuse a file with keys they don't
know, which stops their queue; and since the file is read from the
target, the change that takes the key out can't land through it. **Set
`pipeline`, `leaves` or `preship` in a repo only once every hub and
runner working on it has the change that added the key.** Builds since
`aura/preship-check-on-rus391` log a key they don't know and leave it
out, refusing only one that reads as a typo of a known key (at most two
edits away, as `targte`), so later keys are safe to add.

## 8. Cost

boxd bills active vCPU, memory in use and disk written, per second
(`PriceRates::boxd_list`: €0.039 per active vCPU-hour, €0.012 per GiB-hour
of memory in use, €0.00008 per GiB-hour of disk).

**Recommended size: `S8x32`** (8 vCPU, 32 GiB), so `cargo test
--workspace` builds and tests with 8 jobs. `S4x16` costs about half as
much while testing and takes roughly twice as long cold.

| State | Estimate |
|---|---|
| Testing (8 vCPU busy, 12 to 20 GiB in use) | about €0.45 to €0.55 per hour |
| Awake and idle (node only, 2 to 4 GiB in use) | about €0.03 to €0.05 per hour, €22 to €36 a month |
| Hibernated (disk only: repo, cache 30 to 60 GiB) | about €0.003 to €0.005 per hour, €2 to €4 a month |
| Today's load (41 landings, an estimated 3.5 h of checks) | about €2 a day testing; batching lowers it |

Idle options, for the user to choose:

1. **Always awake.** About €25 to €35 a month idle on top of testing.
   Lands at once, any time.
2. **Hibernate after 30 minutes with nothing queued (recommended).** Only
   the hub's cloud agents push into the queue, and they only work while
   the hub is open, so an empty queue has nothing to do until the next
   push. The hub wakes the runner on the next push (seconds; the cache is
   on disk and survives). Queued entries still land after the app closes.
   Idle cost is disk only, about €2 to €4 a month.
3. **Suspend (memory kept) after 5 minutes idle.** Wakes faster than
   hibernation; memory stays billed while suspended.

A runner is made for a repo on GitHub the first time its queue opens
with a boxd key set, at `AURA_QUEUE_RUNNER_SIZE` or else the largest size
the org's quota allows, and hibernates after `AURA_QUEUE_RUNNER_IDLE_SECS`
with nothing to do (§9). Everything is built and tested against the fake
fleet provider (`aura_engine_cloud::fake::FakeProvider`) first.

## 9. Config

The runner's settings are environment variables, as every cloud setting
is (`aura_config::QueueRunnerConfig`):

| Variable | Default |
|---|---|
| `AURA_QUEUE_RUNNER` | on, for a repo on GitHub with a boxd key set; `0` (or `false`, `off`) has the hub run the queue |
| `AURA_QUEUE_RUNNER_SIZE` | the largest size the org's boxd quota allows |
| `AURA_QUEUE_RUNNER_IDLE` | `hibernate` (or `suspend`, `awake`) |
| `AURA_QUEUE_RUNNER_IDLE_SECS` | `7200` |
| `AURA_QUEUE_JAIL` | on: the runner's checks run in its jail (§3, "Checks in the jail"); `0` runs them as its node's user, with its GitHub token in reach, only to keep a queue landing on a machine the jail can't run on |

The sizes come from boxd at runtime (`VmProvider::machine_sizes`, from
`GetOrgMachineDefaults`): the class ladder 1x4, 2x8, 4x16, ... up to the
org's quota ceiling, plus any sizes granted to the org.

**Choosing a size:** `aura cloud queue-bench [--sizes 8x32,16x64]
[--repo owner/name]`, run on the hub, makes a fresh machine of each
allowed size, sets it up (toolchain, a clone of main), times
`bash scripts/queue-check.sh test` cold and then warm, destroys the
machine (a 6-hour self-delete is the backstop), and writes the timings
and costs to `~/.aura/queue-bench.md`, with the smallest size within 10%
of the fastest warm run as its pick. A size boxd refuses or shrinks shows
as such.

The default grant lasts 2 minutes and renews every 30 s during a run
(`LeaseTimes::default`).

The branch the runner lands on is the project's target branch, which
the hub writes into the runner's clone and the runner's queue follows
when it changes ([target-branch.md](target-branch.md)).

```toml
# .aura/merge-queue.toml (the repo's, committed on the target)
batch = 4                # this repo's; the default 1 is one at a time; up to 8 tested together
# pipeline = 2           # batches checked side by side (§7, Pipelines); default 1, up to 8
# leaves = 4             # groups checked side by side, then together at the root (§7, Trees); default 1, up to 8
# preship = "bash scripts/queue-check.sh test"   # run by git_ship before it pushes, on the runner when one is linked (§7)
```

## 10. Failure cases

| Failure | Behaviour |
|---|---|
| Runner crashes mid-check | On restart it recovers its queue file: running entries go back in their place (charged one attempt, as today). Its lease is still its own (same owner id, kept on disk), so it goes on. |
| Runner stopped on purpose mid-check (stop, restart, release, node SIGTERM, app quit) | The processor puts its run back uncharged before it ends (`processor/stop.rs`); git work under way (a merge or a landing) gets up to 20 s to finish first, checks are dropped at once. Only a stop that couldn't save that is charged, as a crash. |
| Machine watchdog restarts the node (a lease call pending 6 minutes) | A recycle for trouble, not a planned stop: the runner stops through `QueueRunner::stop_for_trouble`, with the same 20 s grace for git work under way, and its running entry goes back charged one attempt, failing after three as after a crash. The spec and lease are kept, and systemd starts the node again. |
| Runner crashed, killed or aborted mid-git (a fetch, a merge, a landing): git's `*.lock` files stay behind | The next processor clears them before it recovers the queue (`stale_locks.rs`), at its start and after a stall cut-off, once no git process works in the clone (from `/proc`, waiting up to 20 s; else it leaves them and logs the pid). Only locks unchanged since they were listed go, never `<git dir>/aura/`. The entry is charged only the crash's attempt and lands. Before, its next fetch failed it with "cannot lock ref", and a locked lease ref kept the runner from its lease. |
| Runner crashes mid-push | The atomic push either moved the target and lease or neither. On recovery, entries whose heads are on the target are marked merged. |
| boxd reboots the runner's machine (to resize it from the base snapshot's size, or to start it from stopped) | It comes back without the node the snapshot had running, but with that node's claim socket on disk, so a claim is refused (`Connection refused`). Before claiming, the hub asks the machine whether its node answers and starts it when it doesn't (`VmFleet::start_node_unless_up`). |
| boxd's bot check is on for the runner's machine (boxd's default) | boxd's proxy answers every call the hub makes to the node with a challenge page (a 503 with `x-boxd-proxy: challenge`), read as `node not reachable`, so the runner never starts. The hub turns the check off each time it makes, wakes or finds the runner (`queue_runner::ensure_runner`), as it does for agent machines. |
| Lease renewal due during the landing push | The fenced push holds the lease's lock until git answers, and a renewal takes the same lock. The processor used to await the renewal in place of the run, so a renewal due during the push waited for a lock only the unpolled run could free: main and the lease moved on GitHub, but the runner never saw its push end, never renewed again, never deleted the branch and kept reporting the entry running (q824 on 2026-12-03). The run and the renewals are now polled side by side (`Processor::step_renewing_every`), so the renewal waits until the push lets go. q844 on 2026-12-04 was the same hang: the fix reached main as q854 at 00:10Z, landed by a runner started from a build before it, and the runner landed q56 and q831 to q844 without a break, so it was never idle and never took the hub's build. Since roadmap item 5 (RUS312) the fenced push doesn't hold the lease's lock while git talks to GitHub, and a renewal made during the push answers from the lease the queue holds, so a renewal never waits on a push at all (`lease/fenced.rs`, `tests/it/lease_push.rs`). |
| A build or test hangs (a test waiting forever, a deadlock, a call that never answers) | The check is cut off once its log stays the same size for `check_silence_secs` (10 minutes; `checks/silence.rs`), well before its whole limit, `check_timeout_secs` (this repo: 40 minutes). Cargo prints a line per crate and libtest one per test, and one for a test past 60 s, so a working check is never that quiet. Its process group is killed and it fails as a timeout: a batch lands nothing and is halved until the silent entry runs alone (the others land), and an entry alone fails once, saying `check printed nothing for 10 min`, without the diagnosis rerun. Before, only the 60 minute check limit ended it, and the queue waited that long. |
| A build or test fails on the runner (a linker error, a full disk) | The run's record keeps the end of the failed step's output in `output`: its last 30 lines, at most 4,000 characters, as the check's failure quotes them (`checks::tail`). A held run keeps what held the queue the same way. The record rides on the runner's page to the hub's copy of `merge-runs.jsonl`, and `queue_status` lists the last 1,500 characters of it under `recent_runs`. The agent whose entry failed gets the reason's first line, then the output once, fenced: the failure's excerpt, or the rest of its reason when it has none. Before, the record kept only the reason's first line (`build ... ended with exit 1:`), so the error itself stayed on the runner (q1456 on 2026-12-08, a linker failure while the runner's disk was full). |
| A check run by an app the desktop supervisor started (the queue's checks and the pre-ship check on the hub, an agent's `cargo test`) | The check never sees the supervisor's variables (`AURA_SUPERVISED` and every `AURA_SUPERVISOR_*`; `aura_exec_traits::supervisor_env`): the check's `sh -c` (`checks/mod.rs`) and every command an agent runs, over pipes or in a terminal, start with them removed. Before, a test that reads them (aura-app's channel summaries) saw a supervisor no test set up, so it passed in CI and failed in the queue. |
| A run hangs outside its checks (a git call, the landing push, a GitHub call that never answers) | The processor's watchdog (`processor/lease.rs`) cuts the run off once one step that isn't a build or a test lasted `Limits::stall` (30 minutes): the run ends as `QueueError::Stalled`, the processor recovers (the entry goes back in its place, charged one attempt) and goes on, so a hung call can't stop the queue. Builds and tests have their own timeouts and are never cut off this way. |
| A run holds the lease's lock for good | The same watchdog times each lease renewal (`processor/watchdog.rs`): one still waiting after 10 minutes (independent of the grant; a push is killed by its own 5 minute git timeout before that) means the run will never let go of the lock, in whatever step, so it is cut off as above, 20 minutes before the step limit and without needing the run to report its steps. Its git children are killed, the lock is freed, and its entry runs again; one whose push had landed is found on the target and recorded merged without a second push. A long run between renewals is never flagged, only a renewal that waits. Since roadmap item 5 a renewal no longer waits for the push, so this is a backstop for anything else that could hold the lock. |
| A runner start hangs | It fails after 60 s (`QueueError::TimedOut`), so the node's queue routes never hang behind it; the hub starts it again 2 minutes later. A whole start or recycle from the hub fails after 60 minutes (`CloudError::Timeout`), so the app's poll and supervisor go on. |
| Runner answers but its processor is stuck | Its polls show work that never moves, and it stops renewing its lease. The app's supervisor sees the lease run out on GitHub (or entries wait 5 minutes with nothing running) and recycles the machine (§4 item 5); two recycles that land nothing hand the queue back to the hub. Nothing in this depends on the stuck node answering. |
| Runner on an older build than the hub's | A woken runner installs the hub's build before its node starts. One found running reports its build when claimed; when it differs, the app recycles it onto the hub's once no run is under way there (once per hub build, again every 6 hours when it didn't take): an idle one at once, a busy one once drained (`POST /v1/queue/drain`, §3), so it doesn't wait for a break that may not come; right away when it is in trouble. A node from before the drain call keeps its build until it is idle. |
| App quits or restarts while recovering | The supervisor's ladder is saved with the queue, in wall-clock times: the restarted app goes on where it left off (the next recycle, or the next replacement and when it is allowed). |
| Runner loses the lease mid-check | The renewal fails; it abandons the run. The atomic push would have been rejected anyway. |
| Hub and runner both think they own the queue | Only the lease holder's atomic push can move the target; the other's is rejected and it stops. |
| GitHub unreachable | Nobody can land or take the lease; the queue holds (`ForgeUnavailable`), as today. |
| Clock skew | Affects only when an expired lease may be taken (2-minute margin); never safety. |
| Cache corrupt | A check that fails on `T` alone with build errors is diagnosed as a broken target, which parks the queue; deleting the cache folder on the machine and a cold rebuild clear it. |
| Someone pushes to the target while a run is checked | The landing push is never forced, so it is rejected (with the lease: the whole atomic push, read as "moved", not as a lost lease). The run starts again from the fetch on the new target, up to 3 times, then its entries go back uncharged and run again at once, as a batch of the same size (`BatchOutcome::Moved`, `RunOutcome::Requeued`; run cause `outside`). Only after 3 such runs in a row does a batch fall back to one entry and an entry alone fail, saying so. |
| Batch tip passes, a PR closed before landing | The batch is cut before that entry, and the prefix is tested before it lands (§7). |
| Broken target | Detected before bisection; the queue parks as today until the target moves. |
| Entries of three branches in a row end the same way (a red GitHub check on the target, a land step that always stalls) | The queue holds on the shared cause (`HoldKind::Systemic`) instead of failing each entry: they wait uncharged until the target moves or 30 minutes pass, and the coordinator is asked to give the cause one owner. See "A cause several branches share" below. |

### Pushes from outside the queue

The target also moves by pushes the queue didn't make: the user's own,
another member's, a PR merged with GitHub's button. The queue takes
them as they come (`integrate/outside.rs`, `integrate/batch/fetch.rs`,
`tests/it/outside_pushes.rs`, `tests/it/outside_moves.rs`):

| What happened outside | What the queue does |
|---|---|
| A push brought a waiting entry's commits onto the target (GitHub then marks its PR merged and deletes its branch) | Right after the next batch's fetch the entry is recorded merged, "landed outside the queue", with the commit that brought it in. Nothing is tested for it, and its owner hears as for any landing. |
| A PR was merged by squash or rebase, so its head never reaches the target | The queue asks GitHub for the branch's merged PR and records the entry merged when that PR's head is the entry's. It asks once per entry and head, and again only after the target moved by a push that wasn't the queue's, so a steady queue pays one read per new entry. |
| A waiting entry's branch was deleted and nothing says it landed | The entry is removed (failed, "branch … was deleted … push it again to queue it") and its owner is told. |
| Any of these for one entry of a batch | Only that entry leaves. Git refuses a whole fetch that names a missing branch, so the queue asks the remote once which of the batch's branches it has and fetches the others again. The rest are batched again at once; the batch size doesn't change. |
| The target moved while a run was checked | See the table above: tested again on the new target, never the entries' fault. |
| A PR was pushed to or merged by hand while its batch was checked | Read as a moved target: the batch is built again from the fetch, which settles the merged one and tests the other at its new head. A PR closed by hand still ends the batch and its entry runs alone. |

Before this (2026-12-06, 03:34Z to 04:13Z) a hand push that held two
waiting entries left them in line as ghosts: every batch with one failed
its fetch in under a second, the queue fell back to one entry per run,
and each ghost cleared only when it reached the front alone.

### A cause several branches share

The throttle (`state/throttle.rs`) counts failures per branch, so a
cause every entry runs into gets blamed on each entry in turn. On
2026-12-08 entries of many branches failed the land step on the same
red GitHub check (`cargo machete`, red on main), and zpay's land step
stalled 30 minutes on suites that never report; each entry's agent was
told to fix it on its own branch.

The queue now keeps a streak (`state/systemic.rs`): the entries that
ended the same way since the last landing. Two endings are the same
only when their step, their failure's kind and their key are equal. The
key is the reason's first line, then the failing tests (sorted) or, when
none are named, the output, each in lower case with PR numbers,
durations and commits left out but exit codes kept. So "GitHub check
cargo machete failed on PR #883 at 1111aaaa" and the same for #889 at
3333cccc are one cause, and two build failures with different compiler
errors are two. A conflict, a cancel, a failure in no known step and a
batch's stall are no streak's: each ends the streak, and so does a
landing. A run cut off for stalling (`QueueError::Stalled`) counts as an
ending in the step it was cut off in.

Once entries of three branches (`SYSTEMIC_BRANCHES`) are in a streak,
the entry that ended so goes back to its place uncharged, and the
queue holds as `HoldKind::Systemic`, naming the branches, the step and
the cause. The streak's earlier failures go back to wait with it,
uncharged, unless their branch merged since or has another entry waiting
or running. The hold learns the target's tip at the processor's next
look and ends when the target moves, or after 30 minutes
(`SYSTEMIC_RETRY`). The streak outlives its hold: the next entry that
ends the same way holds again at once, with the same reason, so no
entry is charged for the cause until something lands.

The app tells each waiting entry's agent that its entry waits and not
to change its branch for it, and tells each coordinator on the repo
once per hold, urgently, to give the cause one owner and stop
requeueing rather than ask each member to fix its own PR.
`queue_status` shows it as `hold.kind = "systemic"`.

## 11. Work plan

Each step is its own PR through the queue:

1. This document and `scripts/queue-speed.sh`.
2. Batching in `aura-exec-merge-queue`: `batch` config,
   `QueueState::claim_batch`, `Integrator::integrate_batch`, the chain and
   bisection. Works for the local queue on its own.
3. The lease ref and the fenced, atomic landing push.
4. The runner: queue routes in the node, `NodeClient` methods, the
   persistent `CARGO_TARGET_DIR`.
5. Runner provisioning in the fleet behind `AURA_QUEUE_RUNNER`, tested
   on `FakeProvider`.
6. The hub as a client: the journal, mirroring for the Queue tab and
   notices, fallback and hand-back.

## 12. Decisions

- **Historical same-owner handback (session IDs supersede this; see §5)**, rather
  than leaving it to expire (legacy ttl plus skew, 12 minutes of nothing
  landing). A gated claim that finds a live lease under its own owner
  that it doesn't hold in this process releases it with the usual
  compare-and-swap, dated expired. It is safe because owners are one per
  queue (`hub:` and a tag of the repo's common dir) and only a processor,
  holding the repo's OS-level `ProcessorLock`, claims: such a lease was
  left by a run that is gone. Were that run somehow alive, its fenced
  push finds the lease moved and lands nothing. A lease already released
  or expired past the skew is left alone, so polls don't push it again.
  It assumes no two hubs share an owner, as the lease already does: two
  hubs of one owner would each renew the other's lease.
- **A stale lease may be released by hand; a live one never** (COO2's
  ask after the 2026-12-20 stall). `queue_release_lease` refuses every
  holder that renewed within 4 minutes, testing or idle, with no force:
  releasing a live idle holder gains nothing (it takes the lease back on
  its next renewal), and a managed runner never takes an expired lease
  back, so releasing it would stop landing. A stuck run is the stall
  watchdog's to cut off. The release is the holder's own release made by
  someone else, so at most one queue holds the lease and none lands
  without it. An expired lease is not released: it is free already.
- **This repo tests up to 4 entries together** (`batch = 4`). Four is
  §7's pick: at 5 to 10% of entries failing their checks it brings test
  runs per entry down to 0.44 to 0.60, nearly what 8 gets, while each
  bisection stays two halvings short, and with the adaptive size the
  worst case stays within 15% of one at a time. The costs: entries of a
  batch land together only once the whole batch passed, with
  `--no-fail-fast`, so a failing batch takes longer to report; a flaky
  test the rerun doesn't catch costs a bisection; PRs show a pending
  "in a batch" status while tested. If failures climb past a quarter of
  entries, `batch = 1` turns it off with no restart.

### Requesting a channel handoff

Choose **Run on this machine** (`/runner local`) or **Run in the cloud**
(`/runner cloud`) once for the repository. A saved local choice starts the
coordinator processor without consulting cloud credentials. A saved cloud
choice reconnects rather than allocating. Neither choice replaces the Git
lease. The legacy automatic default checks credentials only if no choice
is saved and the runner is enabled.

For managed cloud the desktop user initiates the move. No separate machine
launch or release input is required. The account needs a GitHub link, App
access and enabled operator capacity (see the [pool prerequisites](../../aura-api/README.md)).
If preparation is refused, correct setup before requesting cloud again;
the local journal and lease were not transferred. After an uncertain
transfer check `/runner status` and Git ownership first. Reconnecting to a
live managed owner verifies its epoch and queue page without restaging.
Never force a second transfer or delete the journal to clear a hold.

A **pending** managed handoff means the desktop lacks a live local grant,
not that the API refused dispatch. A restarted desktop has a new owner ID.
A future lease expiry alone does not imply that the old session is running:
compare Git revisions and renewal times. Let the processor acquire normally,
including the skew margin. Do not override a live holder.

An explicit desktop request can wait up to 30 minutes in the OS user's
local data directory (`aura/queue-handoffs`, keyed by Git common directory).
This is deliberately separate from the successful restart preference and
from repository-controlled files. It carries no credentials. Sessions sharing
that directory and queue serialize changes with a file lock. Only a local
holder on the same managed account, origin and target can act. A local
choice cancels the request; if another switch holds the lock, retry after
it finishes. Separate machines or clones do not exchange requests.

The holder waits out any running entry and consumes the request once,
before preparation, under the submission lock and drain reservation. This
trades automatic retry after a crash during provisioning for never replaying
an ambiguous transfer. Stage, Git compare-and-swap, readback and verified
runner page remain mandatory. After expiry or a failed attempt, check Git
and request again only if transfer did not happen.

In the channel, use `/runner status`, `/runner local`, or `/runner cloud`.
The channel coordinator can query `queue_runner` with `{}` or request a change
with `{"cloud": false}` or `{"cloud": true}`. Channels sharing a repository
share its queue and runner. A status query does not start a queue.

Requested placement is not proof of ownership. The effective runner comes
from the Git landing lease; `none` or `unknown` is not a successful takeover.
A busy source finishes its current run. If a switch is refused, read the
reason and retry after the run finishes or connectivity returns. A cloud
node too old to acknowledge a drained release must be upgraded before a
switch to local. Switching placement does not destroy the cloud machine.

If a turnover hold prevents the first link after a restart, first compare
the waiting branches and commit IDs with the remote. A desktop user's
`/runner local` can resume the local journal when no machine is linked or
known, the previous cloud runner's Git lease has expired past the clock
margin, and the journal has waiting work and no unresolved run. This
cannot import cloud-only work. A coordinator request cannot use this path.
Check `/runner status` for `effective: local` before reporting recovery.
Local placement persists until an explicit switch back to cloud.

## Recovering a refused managed switch

Keep the current queue owner in place. Record the time, HTTP status and desktop
trace, not tokens, headers, receipts or raw responses. The desktop generates
`x-aura-runner-trace` per request; the fleet operator can look for `runner_trace`
in Aura API refusal logs. An older API, proxy or failed connection may have no
matching event. A trace identifies a request, never authorizes recovery.

- **Enrollment or capacity:** Ask the operator to verify the signed-in account,
  linked GitHub user, runner grant, repository and target. Missing eligibility
  does not prove that a machine was allocated.
- **Partial allocation:** A grant is bound but boxd reports no VM. Stop. Do not
  retry, clear the binding, adopt a namesake, or force a lease change. An operator
  must reconcile the reservation and pinned release with provider create history,
  outstanding operations, immutable instance identity and current Git lease.
  If creation is uncertain, leave the reservation fenced and escalate. Only after
  confirming no pending create or live writer may the operator use the approved
  recovery procedure to repair the provisioning state. Confirm the Git owner and
  journal again before any new explicit switch.
- **Invalid stage acknowledgement (HTTP 200):** The desktop shows the local
  stage trace and fixed text, not the raw response. It enables no successor
  and does not retry automatically. Check the Git lease owner and compare
  the local journal with the remote queue before proceeding.
- **Unknown or interrupted operation:** Do not infer success or failure from HTTP
  alone. Ask support to check the trace and current Git lease before proceeding.

### Disposable restart and landing regression

From `repos/aura-harness`, with no competing local queue build, run:

```sh
cargo test -p aura-app --lib restart_through_fenced_landing -- --nocapture
```

The fixture creates a bare origin and three clones. A desktop child sees a
live competing lease and saves one pending cloud request. After it exits,
the previous owner releases. A fresh desktop child takes epoch 2 and runs
one reconciliation tick without another request. A matching intent and
idle queue allow transfer to `runner:fixture` at epoch 3. The test waits
for `QueueRunner::standby` to confirm its own renewal **before** submission:
the lease SHA changes and expiry advances while `main` stays put. The
runner merges one queued head in one attempt. A fast-forward from a stale
holder must return `NotOwner` and move neither ref.

This exercises local Git, persistence, drain, transfer and runner processing.
The fixture supplies managed identity and destination, substitutes a local
transfer callback for provisioning and HTTP readiness, and drives the tick
directly. It does not verify desktop scheduling, cloud dispatch or deployment.
An older running desktop can still show the last switch failure after it
acquires the lease. Updating the checkout does not replace that process,
and a request never persisted by an older build cannot replay on upgrade.

`queue_lease` reports `renewal_basis: reader_ttl_estimate` for renewal
estimates derived from expiry. A ten-minute legacy grant read with a
two-minute TTL can imply a future renewal. In that case, or for a release
sentinel, the basis is `unknown` and both `renewed_at` and
`minutes_since_renewal` are null. Neither reporting nor clock skew grants
earlier takeover: the original expiry, skew and release rules still apply.

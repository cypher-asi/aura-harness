# Boot logs: what happened when a cloud machine came up

Every cloud machine boot the app shows (an agent moved to the cloud, a merge runner connected, a coordinator or member started, a sleeping machine woken for a turn, a node updated, a machine replaced or destroyed, an agent brought back) leaves two kinds of trace:

- **The boot journal**, `AURA_HOME/logs/boots.jsonl`: one JSON record when a boot begins and one when it ends. It holds boots only, so it covers weeks of them, across launches, builds of the app, channels and projects. Start here to compare boots or to find the slow or failing ones.
- **The app's log**, `AURA_HOME/logs/aura.log`: every line logged while the boot ran, inside a span naming the boot. Go here for one boot's full story: each call it waited on, each retry, the engine's view of it.

`AURA_HOME` is `~/.aura` unless set. The journal rotates at 10 MB into `boots.jsonl.1` up to `.4` (the oldest is `.4`), and the app's log at 10 MB into `aura.log.1` up to `.3`. A busy day of turns fills `aura.log` within hours, so a boot older than that is usually only in the journal. The code is `crates/surface/aura-app/src/app_log/journal.rs` (the journal), `crates/surface/aura-app/src/event_loop/cloud/boot/record.rs` (the records) and `crates/engine/aura-engine-cloud/src/boot.rs` (what a boot reports).

Nothing secret reaches either file: every line is masked before it is written, boot facts are built from machine info and names only, and the output of the node claim (whose input carries tokens) is never streamed.

## When the switch feels slow

Selecting Cloud acknowledges the request on the input frame. The switch stays busy until the desktop receives the outcome. A move requested during reconnection waits in the same console and checks ownership again when the hub is ready. A second click cannot enqueue the same move twice.

Compare the time of the click with the journal's `begun_at`. For delays before that timestamp, look in `aura.log` for `event_loop::timing` warnings. Within the boot, `check_placement` covers launch capability and the original primary VM. The API checks numbered reservations and older rows during `create`. A retained offline placement or legacy API still needs a full inventory. A reservation retry repeats only the same launch intent. Keep the final request ID for support if it remains busy.

## The boot journal (`aura.boot/v1`)

Each line is one JSON object. A boot writes a `begin` record as its console appears and an `end` record as it ends, both with the same `boot` id. The end record repeats everything the begin record says, so it stands alone: to study boots, read only the `end` records. A boot whose console was dropped before it ended (the app quit, its task stopped) still writes its end, with `abandoned: true` and `ok: null`. A boot with a `begin` and no `end` was cut off harder: the app crashed or was killed.

Both records:

| Field | What it holds |
|-------|---------------|
| `schema` | `aura.boot/v1`. Fields are only added within a version; one that changes meaning or goes away bumps it. |
| `event` | `begin` or `end`. |
| `boot` | The console's id, `boot-<ms since epoch>-<n>`. The app's log names the boot by it. |
| `kind` | The operation, one of `start`, `move`, `merge_runner`, `cloud_hub`, `recall`, `wake`, `reconnect`, `update`, `replace`, `move_anyway`, `destroy`. |
| `title` | What the console's header said (`Starting in the cloud`). |
| `cause` | What started it: `work` (a channel member given work), `user` (asked for in the UI), `retry <n>` (the app retrying a failed start, its nth retry), `turn` (a turn needed the machine), `coordinator` (a channel's coordinator replaced the machine), `returned to local` or `agent archived` (a recall). `null` when not known. |
| `agent` | `{id, name, code}`: the full 64-hex id, what the UI calls it, its code (`RUS253`). |
| `project` | `{id, name}`: the agent's project and its folder's name, or `null`. |
| `channel` | `{id, slug, title}`: the channel the agent is a member of, or `null`. |
| `app` | `{version, git, built_at, pid, launched_at}`: the app's version, the commit it was built from (`AURA_GIT_SHA` when the build sets it, otherwise the repository's HEAD as it was built; `null` outside a git checkout), when its executable was written, its process, and when this run of it began. Tells one build's boots from another's. |
| `begun_at` | When the boot began, RFC 3339 in UTC, to the millisecond. |
| `in_flight` | Boots under way in this app as it began, itself included. |

The `end` record also has:

| Field | What it holds |
|-------|---------------|
| `ended_at`, `ms` | When it ended, and how long it took in all, `lead_ms` included. |
| `lead_ms` | How long its work ran before its console began: the engine can start a stage before the app shows the boot (a turn's reconnect or wake). Every `at_ms` counts from that earlier start, so no stage begins before its boot or runs past it, and `ms` is `ended_at - begun_at` plus `lead_ms`. |
| `ok`, `abandoned` | `true`/`false`, or `null` with `abandoned: true`. |
| `summary` | What its console said as it ended: the error a failed boot showed the user. |
| `most_in_flight` | Most boots under way at once while it ran, itself included. Above 1, boots competed for boxd, the snapshot builder and the link. |
| `plan` | The stages it meant to run, in order (`["connect", "snapshot", "create", "claim"]`). A stage in the plan and missing from `stages` never began. |
| `stages` | Each stage that began: `{stage, at_ms, state, ms, detail}`. `at_ms` is when it began, in ms after the boot began; `state` is `done`, `skipped`, `failed` or `running` (still running as the boot ended: its `ms` runs to the end); `detail` says why it was skipped or how it failed. |
| `failed` | `{stage, error}`: the first stage that failed, or `null`. |
| `slowest` | `{stage, ms}`: the stage that took longest. |
| `waits` | Each slow call a stage waited on: `{stage, what, last, at_ms, ms, limit_ms}`. `what` is what it waited on as first said (`creating aura-x from snapshot aura-site-v4`); `last` is what it said last when that changed (its progress: `building aura-site: 212 of 640 crates`); `limit_ms` is when it would have given up. A wait whose `ms` is near its `limit_ms` was close to timing out. At most 200 are kept. |
| `waits_dropped` | Waits past those 200, counted only. |
| `waited_ms` | The waits' `ms` added up. Waits of a stage can overlap, and waits of different stages don't, so compare it with `ms` per stage rather than for the whole boot. |
| `facts` | What the boot found out, last value per key: `machine` (its name), `region`, `snapshot` (`<name> v<n> (cached)`, `... building (<why>)` then `... v<n> (built)`, or `... the lockfiles changed since: starting from it while a new one builds in the background`), `rebuilt because` and `base rebuilt because` (why the project or base snapshot was built rather than reused: what changed in its key, such as `repos/aura-harness/Cargo.lock changed` or `aura changed (0.1.0+protocol1 → 0.1.0+protocol2)`, or what boxd said of it), `builder`, `woke from`, `domain`, `commits`, `changes` and more. |
| `progress` | `{stage: {done, total}}`: how far each stage with a count got (files synced, crates compiled). |
| `output` | `{lines, stderr_lines, tail}`: how many lines the boot's commands printed, and the last 20, each as `[stage] line` or `[stage stderr] line`. A failed command's last lines are here. |

### Stages

The desktop uses one console per request. `BootConsoleUi::report` opens the console before work starts, forwards the events and drains them before the summary. `BootReporter::step` and `BootReporter::run` use the same stage lifecycle for callbacks and futures. The stage names live in `crates/engine/aura-engine-cloud/src/boot/stage.rs`.

- Coordinator and member moves share `check_placement`, project preparation, `create`, `readiness`, file sync and record import. A user move can also save and restore a checkpoint. The coordinator can then activate its separate `cloud_hub` service in the same console.
- A merge runner checks placement against the Git owner. A new handoff drains local work, creates the machine, transfers the lease and checks readiness. An existing owner goes straight to verification.
- Managed node creation checks the pinned release, installs the same unit and waits for the service, its claim socket and HTTP health together. The runner uses a loopback listener and its own identity. The hub runs its own service after receiving its grant.
- During `create`, a named wait shows the current server phase, deadline and retry. A busy reservation retries after two and four seconds with the same launch key and token. This leaves the saved checkpoint and Git setup in place. A failed launch shows its cause while cleanup runs. The API checks the allocation generation and the exclusive lease before resuming cleanup.

- Wakes and reconnects: `wake`, `reattach`.
- Node updates before a turn: `check_version`, `upload_build`, `check_build`, `install_build`, `restart_node`, `reclaim`.
- Recalls: `seal`, `copy_record`, `pull_changes`, `destroy`.

## Service output on a fresh VM

The node and hub use the system journal. Systemd opens standard output before creating `LogsDirectory`. When the parent of a file target is missing, the service can fail with `209/STDOUT` before Aura starts. In that case the missing claim socket is a consequence of the startup failure.

On the VM, use `sudo journalctl -b -u aura-node.service` or `sudo journalctl -b -u aura-hub.service` for the current boot. Managed launch errors only include selected service status fields. Keep raw journal entries private.

## The app's log

A boot the app runs logs inside its console's span, in front of every line:

```
2026-12-03T05:12:09.123456Z  INFO boot{id=boot-1764738729000-7 kind=start agent=3f9a0c1d22e4b5a6}: aura_engine_cloud::boot: boot stage done stage="create" ms=41250
```

`agent` is the first 16 hex digits of the agent's id, the same as the agent's id as the engine prints it. These messages say what the boot did:

| Message | Fields |
|---------|--------|
| `boot begun` | `name`, `code`, `project`, `channel` (its slug), `cause`, `in_flight` |
| `boot plan` | `stages` (comma-separated keys) |
| `boot stage started` / `boot stage done` / `boot stage failed` / `boot stage skipped` | `stage`; `ms` once over; `error` or `reason` |
| `boot waits` | `stage`, `what`, `limit_ms`: a slow call begins |
| `boot wait ended` | `stage`, `what`, `ms`: it ended, however it ended |
| `boot fact` | `key`, `value` |
| `boot ended` (info) / `boot failed` (warn) | `ms`, `stages` (each as `create 41250ms`, `claim failed after 3000ms`, `repo skipped`), `slowest`, `waits`, `waited_ms`, `longest_wait`, `machine`, `snapshot`, `summary`; a failed one also `abandoned`, `failed_stage`, `error` |
| `snapshot build step done` / `snapshot build step failed` | `snapshot`, `builder`, `step`, `ms`, `crates` (compiled by a build step), `error` |

Other spans name the work a boot depends on, so its lines can be told apart when several run at once:

| Span | What runs in it |
|------|-----------------|
| `boot{id kind agent}` | A boot the app runs: start, move, recall, a wake asked for in the UI, replace, move anyway, destroy, and the cloud hub's own start (`connect`). |
| `turn{agent}` | A cloud agent's turn in the engine, with the boot it needed first: the wake of a sleeping machine, a reconnect, a node update. Its console's `boot begun` and `boot ended` lines are in `boot{...}`, so join the two on `agent` and time. |
| `follow{agent}` | Following a run already going on a node (after a restart of the app). |
| `catch_up{agent}` | The hub catching up with an agent's machine as it starts. |
| `mail{agent}` | Mail carried to an agent's node. |
| `snapshot_build{snapshot}` | A project snapshot's build, in a task of its own that every waiting start shares; `background=true` for the next one built while starts use the last. Its lines also carry the span of the boot that began it (`boot{...}:snapshot_build{...}`), even after that boot stops waiting; the other starts waiting on it record it as a wait of their `snapshot` stage. |
| `host{agent action}` | A HOST action (wake, sleep, destroy) the user took on a machine. |

## Finding things

The commands below run from `AURA_HOME/logs` and need [`jq`](https://jqlang.org) (`pacman -S jq`, `brew install jq`, `apt install jq`; without it, Python's `json` module reads the journal a line at a time just as well). Read the journal oldest first:

```sh
cd ~/.aura/logs
boots() { cat $(ls -r boots.jsonl*); }
```

One boot's story, from its id in the journal:

```sh
rg -F 'boot{id=boot-1764738729000-7 ' aura.log*
```

Everything about one agent (its boots, turns and mail), from the first 16 hex digits of its id:

```sh
rg -F 'agent=3f9a0c1d22e4b5a6' aura.log*
```

The last boots, one line each:

```sh
boots | jq -c 'select(.event == "end") | {begun_at, kind, cause, agent: (.agent.code // .agent.name), channel: .channel.slug, ok, ms, slowest, failed}' | tail -20
```

A channel's boots over time:

```sh
boots | jq -c 'select(.event == "end" and .channel.slug == "site") | {begun_at, kind, agent: .agent.code, ok, ms, failed: .failed.stage}'
```

Boots that never ended (the app crashed or was killed):

```sh
boots | jq -s 'group_by(.boot) | map(select(length == 1 and .[0].event == "begin") | .[0] | {boot, begun_at, kind, agent: .agent.code})'
```

## Finding what to make faster or more reliable

Failures by kind and stage, most common first, with the last error of each:

```sh
boots | jq -s '[.[] | select(.event == "end" and .ok == false)]
  | group_by([.kind, .failed.stage]) | map({kind: .[0].kind, stage: .[0].failed.stage, n: length, last: .[-1].failed.error})
  | sort_by(-.n)'
```

How long each stage takes (median, 90th percentile, worst), slowest first:

```sh
boots | jq -s '[.[] | select(.event == "end") | .stages[] | select(.state == "done")]
  | group_by(.stage) | map(sort_by(.ms) | {stage: .[0].stage, n: length, p50: .[length / 2 | floor].ms, p90: .[length * 0.9 | floor].ms, max: .[-1].ms})
  | sort_by(-.p90)'
```

What the waiting time goes to, by stage and what was waited on:

```sh
boots | jq -s '[.[] | select(.event == "end") | .waits[]]
  | group_by([.stage, (.what | split(" ")[:2] | join(" "))]) | map({stage: .[0].stage, what: .[0].what, n: length, total_s: ((map(.ms // 0) | add) / 1000 | floor)})
  | sort_by(-.total_s) | .[:15]'
```

Waits that came within 10% of giving up, a timeout about to bite:

```sh
boots | jq -c 'select(.event == "end") | .boot as $boot | .waits[] | select(.limit_ms and .ms and .ms > .limit_ms * 0.9) | {boot: $boot, stage, what, ms, limit_ms}'
```

Starts whose snapshot was ready, built while they waited, or an older one started from while the next built behind them, and how each kind of start went:

```sh
boots | jq -s '[.[] | select(.event == "end" and .kind == "start") | (.facts.snapshot // "") as $said
    | {ok, ms, snapshot: (if ($said | test("\\(cached\\)")) then "cached" elif ($said | test("\\(built\\)")) then "built" elif ($said | test("lockfiles changed")) then "older, rebuilt behind" else "none" end)}]
  | group_by(.snapshot) | map({snapshot: .[0].snapshot, n: length, failed: map(select(.ok == false)) | length, p50_ms: (sort_by(.ms) | .[length / 2 | floor].ms)})'
```

One build of the app against another (a change made boots slower or faster):

```sh
boots | jq -s '[.[] | select(.event == "end" and .kind == "start" and .ok)]
  | group_by(.app.git // .app.version) | map({build: (.[0].app.git // .[0].app.version), n: length, p50_ms: (sort_by(.ms) | .[length / 2 | floor].ms)})'
```

Whether boots slow down or fail when several run at once:

```sh
boots | jq -s '[.[] | select(.event == "end")] | group_by(.most_in_flight)
  | map({at_once: .[0].most_in_flight, n: length, failed: map(select(.ok == false)) | length, p50_ms: (sort_by(.ms) | .[length / 2 | floor].ms)})'
```

Starts the app retried, and whether the retry helped:

```sh
boots | jq -c 'select(.event == "end" and (.cause // "" | startswith("retry"))) | {begun_at, agent: .agent.code, cause, ok, failed}'
```

When a stage is slow, its waits in the slow boots say which call took the time (`what`, and `last` for how far it got), and the boot's lines in `aura.log` show each try of it. A stage whose time is not covered by its waits is spending it in this app or the engine rather than waiting on boxd or the machine: look for lines between its `boot stage started` and `boot stage done`.

## Adding to what a boot records

A boot records what its `BootReporter` is told, so new work shows up without touching the journal:

- A new stage: add it to `BootStage` with a stable `key` and run it with `boot.run(stage, ...)`. Its start, end, time and failure are logged and recorded.
- A slow call: wrap it in `boot.wait(stage, what, limit, call)`, saying what it waits on. Its time and limit are recorded, and a line is logged as it begins and ends.
- Something found out: `boot.fact(key, value)`. Keys are the journal's vocabulary, so keep them stable, and never put a secret in one.
- A field that changes meaning or goes away: bump `SCHEMA` in `record.rs` (`aura.boot/v2`), so a reader can tell old records from new.

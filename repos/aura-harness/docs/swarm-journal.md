# Swarm journal: how a run of the swarm went

A night of agents, coordinators and the merge queue leaves three traces in `AURA_HOME/logs` (`~/.aura/logs` unless set):

- **The swarm journal**, `swarm.jsonl`: one JSON record a line for what the swarm did. It has each turn's start and end, each notice and inbox message delivered, each merge queue event and runner state change, a `stall` record when the app freezes, and a `heartbeat` every minute that says where every member, queue and the event loop stand. Start here: it reads back as one timeline, and it rotates at 10 MB into `swarm.jsonl.1` up to `.9`, which holds days.
- **The app's log**, `aura.log`: every line logged, with the detail behind each record (tool calls, model errors, retries). It rotates into `.1` up to `.3`, and a busy night fills it in hours.
- **The boot journal**, `boots.jsonl`: each cloud machine boot ([boot-logs.md](boot-logs.md)).

`scripts/swarm_timeline.py` summarizes the journal: turns per agent and how they ended, what the coordinators were busy with, what the queue landed and how long entries waited, runner trouble, stalls, and the heartbeat's trend hour by hour.

```sh
scripts/swarm_timeline.py                     # the whole journal
scripts/swarm_timeline.py --since 8h          # the last eight hours
scripts/swarm_timeline.py --since 2026-12-03T00:00 --until 2026-12-03T09:00
```

Every line is masked before it is written, and text fields are cut to 240 characters: a record says what happened, the log and the chats say the rest. The code is `crates/surface/aura-app/src/app_log/swarm.rs` (the journal), `app_log/watchdog.rs` (stalls), `event_loop/swarm_log.rs` (turns, notices, heartbeat), `event_loop/factory/service/journal.rs` (queues) and `event_loop/factory/runner/status.rs` (runners).

## Records

Every record has `at` (RFC 3339 UTC, to the millisecond) and `event`. Agents are named by `agent`, the first 16 hex digits of the id as `aura.log` prints it, `name`, the agent's code or name, and `coordinator`, `true` for a channel's coordinator.

| `event` | When | Fields |
|---------|------|--------|
| `app_start` | The app started writing | `pid`, `version`, `launched_at` |
| `turn_start` | A turn began, here or on a cloud machine | `cloud`; `cause`: `user` (typed), `task` (an assignment or new request), `message` (an inbox message or harness notice carrying on with its task), `build`; `urgent`, `topic`, `owes` (inbox requests it owes a report on), `text` (the prompt) |
| `turn_end` | A turn ended | `outcome`: `done`, `failed`, `cancelled`, `interrupted` (the user stopped it to carry on), `held` (a pause or retry may get past its trouble), `lost` (a cloud turn whose outcome never came back); `why`, `ran_s` (when its start was seen in this run), `owes`, `queued` (messages waiting for its next turn) |
| `notice` | The harness told an agent something | `agent` is the one told; `starts_turn` (it went to the model, not only the chat), `urgent`, `topic` (`merge-queue:<branch>`; a later notice on it replaces this one), `text` |
| `inbox` | Another agent's message was delivered | as `notice`, and `kind`: `assignment` (work a coordinator hands out), `request` (asks for an answer) or `reply` (a report back). `text` names the sender (`✉ From RUS12: …`) |
| `queue_opened` | A repo's merge queue opened | `repo` (`owner/name` on GitHub, else its folder), `folder`, `target`, `runner` (lands on a cloud runner) |
| `queue_enqueued` | A push was queued | `repo`, `id`, `branch`, `agent`, `how`: `added`, `updated` (a new head of a queued branch), `duplicate` |
| `queue_not_queued` | A push could not be queued | `agent`, `why` |
| `queue_finished` | An entry merged, failed or was cancelled | `repo`, `id`, `branch`, `status`, `agent` (its name), `attempts`, `detail`, `waited_s` (queued to started), `ran_s` (started to finished) |
| `queue_held` | The queue held an entry or itself | `repo`, `id`, `branch`, `status`, `agent`, `kind`, `why`, `retry_at` |
| `queue_action` | A coordinator or the user changed the queue by hand | `repo`, `by`, `action` (`{"action": "cancel", "id": "…"}`, `requeue`, `prioritize`, `hold`, …), `outcome` (`done`, `refused: …`, `failed: …`) |
| `queue_runner` | A cloud runner's state changed | `repo`, `machine`, `size`, `state` (`starting`, `landing`, `idle`, `hibernated`, `unreachable: merges wait`, `can't start: merges wait`, `fallback: the hub lands`, `stopped: the hub lands`), `why` (the last poll's error) |
| `queue_runner_error` | Why polls fail changed | as `queue_runner`; `why` is the new error (`401 Unauthorized`), `null` once a poll answers again |
| `queue_runner_started` | A runner came up | as `queue_runner`. Each start claims the machine anew, which revokes the token of any other link to it: two of these for one repo close together mean two queues fight over one runner |
| `queue_runner_start_failed` | A runner didn't start | as `queue_runner`, `why` |
| `stall` | The app stopped moving for a minute or more | `what`: `event_loop` (stuck on one event, `kind` says which), `event_loop_idle` (handled nothing for 3 minutes, though its sweep comes every minute) or `runtime` (tokio's workers ran nothing); `stuck_s`, `still` (written again, every 5 minutes while it lasts), `stderr_dropped`, `threads` (each group of threads: `comm` its name, `state` the kernel's letter, `wchan` what it waits in, `n` how many) |
| `stall_end` | It moved again | `what`, `kind`, `lasted_s` |
| `stall_restart` | A stall lasted 5 minutes in an app its supervisor started, so the watchdog ended the app to be started again | `what`, `kind`, `stuck_s`, `exit` (75), `threads` |
| `queue_runner_heal` | A queue's runner landed nothing for 5 minutes while merges waited, so the app acted | as `queue_runner`; `step` (`starting the runner again`, then 10 minutes later `handing the queue back to this computer`), `stuck_s`. A hand-back shows as `stopped: the hub lands`, and the runner is tried again an hour later once this computer lands nothing |
| `app_restart` | The desktop app crashed or froze, and its supervisor started it again | `code` or `signal` (how it ended: 75 is the watchdog's), `ran_s`, `pause_s` (the wait before starting it: 2 s, doubling to 32 s), `crashes_10m`, `supervisor_pid` |
| `app_gave_up` | The supervisor didn't start the app again | as `app_restart`; `why`: `it crashed too often` (5 times in 10 minutes), `it ended as it started` (within 20 s of starting), `it could not be started again` |
| `heartbeat` | Every minute | below |

### The heartbeat

| Field | What it holds |
|-------|---------------|
| `states` | Members per state: `{"working": 4, "free": 9, "failed": 1}` |
| `agents` | Each channel member not archived, coordinators first: `agent`, `name`, `coordinator`, `state` (`working`, `free`, `failed`, `stalled`, `starting`, `held: retrying`, `held: sign-in`, `held: plan limit`, `held: cloud binary`, what the coordinator's `members_now` says), `title` (what it is on), `queued`, `owes`, `parked` (waiting on the user), `turn_s` (how long its turn has run) |
| `queues` | Each open queue: `repo`, `queued`, `oldest_queued_s`, `running` (`id`, `branch`, `agent`, `running_s`), `last_finished` (`id`, `status`, `ago_s`), `runner` (what the QUEUE tab says of it) |
| `loop` | The event loop over the last minute: `events`, `busy_ms`, `slowest` (`kind`, `ms`); `in_flight` (the event it is on, `kind` and `s`), `idle_s` (since it last finished one) |
| `process` | `threads`, `rss_mb`, `stderr_dropped` (log lines dropped because the terminal stopped reading) |

## What to look for

A queue that doesn't move: `heartbeat.queues[].oldest_queued_s` grows while `running` stays empty or one entry's `running_s` grows; the summary marks such a queue `STALLED` once nothing has finished for half an hour. `queue_runner` and `queue_runner_error` say whether its runner is reachable and why not. A runner that stays `idle` or `landing` while its queue is stalled answers its polls but lands nothing: its lease on GitHub (`git ls-remote origin refs/aura-queue/lease`, the commit message holds `owner` and `expires_at`) has stopped being renewed, and stopping it on the HOST tab gives the queue back to this computer. More than one `queue_opened` for one `repo` is a second queue for it, which the runner can't serve both of.

Churn rather than progress: count `turn_start` by `cause` and agent against `queue_finished` with `status: merged`. Coordinator turns started by `message` that end `done` with nothing changed, `queue_action` cancels followed by the same branch's `queue_enqueued`, and runs of `notice` records on one `topic` are the back and forth.

Slow tasks: `turn_end.ran_s` per agent and `queue_finished.waited_s` and `ran_s`. A turn that ends `held` over and over is a retry loop: its `why` says on what.

A freeze: a `stall` record names what was stuck and what every thread waited on in the kernel. `wchan` `n_tty_write` or `pipe_write` on the `aura` or `tokio-runtime-worker` threads means a write to the terminal blocked, and a growing `stderr_dropped` says the terminal stopped reading. `futex_wait_queue` everywhere is a lock. A gap in the heartbeats without a `stall` means the whole process stopped (suspended, `SIGSTOP`, the machine asleep). `app_start` with no `stall_end` before it is a restart: an `app_restart` just before it says the supervisor started it again after a crash (or a `stall_restart`), and none means someone started it by hand.

With `jq`, oldest first:

```sh
cd ~/.aura/logs
swarm() { cat $(ls -r swarm.jsonl*); }
swarm | jq -c 'select(.event == "turn_end") | {at, name, outcome, ran_s, why}' | tail -30
swarm | jq -c 'select(.event | startswith("queue_runner")) | {at, repo, state, why}'
swarm | jq -c 'select(.event == "heartbeat") | {at, states, queues: [.queues[] | {repo, queued, oldest_queued_s}]}' | tail -20
```

## Adding to the journal

`crate::app_log::swarm::record(event, fields)` writes a record from anywhere. Keep `event` names and field meanings stable, as tools read them, and pass free text through `swarm::text`. Never put a secret in a field: lines are masked, but only for the token shapes the mask knows.

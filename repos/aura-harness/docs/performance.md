# Performance

## Memory

What the terminal UI keeps per agent, measured with dhat's heap profiler
in `crates/ui/aura-ui-terminal/tests/ui_memory.rs`:

```sh
cargo test --release -p aura-ui-terminal --test ui_memory -- --ignored --nocapture
```

Each agent takes 20 turns, each turn a 2 KiB reply and a `write_file`
call with 20 KiB of arguments and a 20 KiB result. The session's 300
Record panel rows come with each switch. Every agent is shown once, then
the first is shown again. "Held" is the heap the UI holds then, over an
empty UI's. `AURA_MEMORY_AGENTS` and `AURA_MEMORY_TURNS` change the
counts.

| Agents | Before: held | Before: per agent | After: held | After: per agent |
|-------:|-------------:|------------------:|------------:|-----------------:|
| 10     | 13.5 MiB     | 1,377 KiB         | 7.2 MiB     | 736 KiB          |
| 50     | 63.6 MiB     | 1,302 KiB         | 7.4 MiB     | 152 KiB          |
| 200    | 251.5 MiB    | 1,288 KiB         | 8.3 MiB     | 43 KiB           |

Over a long session (12 agents, six rounds of five turns each, one agent
shown per round), the heap after each round:

| Round        | 1   | 2   | 3    | 4    | 5    | 6    |
|--------------|----:|----:|-----:|-----:|-----:|-----:|
| Before (MiB) | 4.7 | 8.3 | 12.3 | 15.9 | 20.1 | 23.5 |
| After (MiB)  | 1.5 | 2.4 | 4.1  | 6.2  | 7.3  | 8.3  |

After the fix, 36 agents hold within 0.2 MiB of 12. What still grows is
the chats kept whole, which grow with their agents' turns up to
`MAX_MESSAGES`, not with the number of agents.

### What held it

Ranked by size, before the fix:

1. **Off-screen chat views** (`app/agent_views.rs`): one per agent ever
   shown or heard from, never let go of. Each held up to 2,000 messages
   with every tool call's arguments and result, the laid-out lines for
   them, and the Record panel's rows. This was nearly all of the UI's
   per-agent memory. Now only the `KEPT_VIEWS` (4) agents most recently
   on screen, and an open channel's coordinator, keep theirs. Every
   other view lets go of its chat once nothing is under way, and is
   loaded again from the record when shown (`app/agent_views/shed.rs`).
2. **Idle sessions in the app** (`LoopState::idle`): each agent opened,
   and each finished subagent, kept its model conversation and kernel
   for the rest of the run, archived agents included: up to its context
   window per agent. Now the loop keeps the `IDLE_SESSIONS_KEPT` (16)
   sessions most recently left idle, and saves and lets go of older
   settled ones; an archived agent's go at once
   (`event_loop/idle_sessions.rs`). They reopen from their checkpoint.
   The load harness (below) shows no change in resident memory, because
   its members' conversations are a few short mock turns; what it saves
   in real use grows with how long each agent's conversation is.
3. **Smaller caches**: the HISTORY tab's summaries in memory are now
   capped at 2,000 beside the channel store, and the trace step builder
   clears its cache-hit and blocked tool ids each turn. Already bounded,
   and left alone: the TRACE feed (300), the shown chats and records read
   ahead (8), mail (2,000) and the flow graph.

The load harness's resident memory (`/proc/self/statm`), each N in its
own process, before and after the idle-session cap, on the system
allocator (the harness's default):

| Members | Before    | After     |
|--------:|----------:|----------:|
| 10      | 62 MiB    | 62 MiB    |
| 50      | 91 MiB    | 97 MiB    |
| 200     | 263 MiB   | 263 MiB   |

At 200 members, most of that is the UI and the harness's own feeds, not
sessions. The 50-member gap is run-to-run noise.

### Heap versus resident memory in the app

With the load harness under dhat (`--features dhat-heap`, see
`event_loop/tests/load/heap.rs`), the Rust heap of the whole app at 200
members is small next to its resident memory:

| At 200 members                 | Rust heap live | Resident |
|--------------------------------|---------------:|---------:|
| End of the 2 s warm-up         | 8.4 MiB        |          |
| End of the 10 s measured span  | 26.1 MiB       | 100 MiB  |
| Peak                           | 28.0 MiB       |          |

The rest of the resident memory is not allocated by Rust code: RocksDB's
native memtables and block cache, thread stacks, and memory the system
allocator holds after freeing. That is where to look next, not in more
caps on Rust collections. The largest live sites at the peak, from
`python3 scripts/dhat_top.py dhat-heap-200.json`:

| MiB | Site |
|----:|------|
| 5.7 | `aura_agent_trace::recorder::RunRecorder::start` (each run's recorder and its buffers) |
| 5.2 | `Message` chats on screen or still working (`VecDeque<Message>` growth) |
| 2.3 | `Message::append`, the text of replies streaming |
| 1.4 | the harness's mock provider |
| 1.2 | `aura_agent_trace::records::RecordRow` |

`an_idle_agent_off_screen_holds_little_however_long_its_chat` and
`a_long_session_grows_with_the_chats_kept_not_with_the_agents` run with
the tests and fail if an idle agent off screen holds more than 64 KiB.

### Where the app's resident memory goes

The load harness now also prints what RocksDB holds natively, from its
own properties (`RocksStore::native_memory`: block cache, memtables,
index and filter readers), and `--features load-mimalloc` runs it on
mimalloc, the allocator the `aura` binary ships with. At 200 members
over 10 s, on mimalloc:

| Part                                              | MiB |
|---------------------------------------------------|----:|
| Resident at the end                               | 380 |
| Rust heap live (dhat, peak 24-28)                 | 23  |
| RocksDB native: memtables 15, block cache 0, readers 0 | 15  |
| Left: memory mimalloc keeps after it is freed, thread stacks, mapped code | ~340 |

What is left is freed memory mimalloc has not yet given back. Its
`purge_delay` option keeps freed pages committed for 1 s (v3's default),
and the app frees fast: 815 MiB is allocated over the 10 s for 23 MiB
live. Run with `MIMALLOC_PURGE_DELAY=0 MIMALLOC_ARENA_EAGER_COMMIT=0`,
the same harness ends at 63, 78 and 161 MiB for 10, 50 and 200 members,
against 116-129, 175-181 and 378-386 MiB with the defaults. The system
allocator does the same (309 MiB at 200, 161 with `MALLOC_ARENA_MAX=2`).

The `aura` binary now sets both (`src/allocator.rs`). mimalloc reads its
options from the environment as the process starts, and v3's purge
delay has no build-time default, so instead of an `unsafe` call to
`mi_option_set` the binary execs itself in place with the two variables
added when they are missing; a user's own value of either is kept.
Measured on mimalloc (`--features load-mimalloc`), two runs each,
defaults against both options at 0:

| Members | Resident, defaults | Resident, purge at 0 | Loop busy | Probe wait p99 | Longest UI stall |
|--------:|-------------------:|---------------------:|----------:|---------------:|-----------------:|
| 10      | 120-124 MiB        | 62 MiB               | 1% / 1%   | 0.07-0.38 / 0.07-0.19 ms | 4.1-4.4 / 2.7-4.5 ms |
| 50      | 175-203 MiB        | 80-81 MiB            | 5% / 5%   | 0.40-2.24 / 0.19-1.32 ms | 2.0-4.5 / 2.1-5.2 ms |
| 200     | 381-383 MiB        | 162 MiB              | 25-27% / 27-29% | 2.47-4.75 / 2.69-3.89 ms | 7.6-7.7 / 6.3-20.7 ms |

Handing pages back costs the loop about two points of busy time at 200
members, and `the_app_stays_responsive_with_200_agents` passes either
way. mimalloc v2 (`features = ["v2"]`, whose purge delay is 10 ms) was
tried and is worse on both counts: 306-344 MiB and 29-30% busy at 200.

The biggest sources of that churn, by bytes allocated over the span:

| MiB | Site |
|----:|------|
| 290 | the agent registry encoding every agent on each change (`persist_with`, `AgentRecord`, hex ids): O(agents) per create, archive or join |
| 70  | parsing every permanent agent's file at the start of every turn (`AgentDefinitions::reload`) |
| 67  | RocksDB reads |
| 42  | `AgentUi::for_agent` wrapping each command |

The definitions are now parsed again only when a file changed (its size
or time). That takes the event loop from 26% to 19% busy at 200 members;
resident memory stays within noise (378-382 MiB), as it is the purge
delay that holds it.

A registry save now compares each agent with its stored row in place
and builds rows only for the agents that changed, instead of encoding
every agent to find them. With 200 agents a change (a title, an
archive, a new agent) allocates 37 KiB instead of 318 KiB;
`registry_changes_allocate_little_with_200_agents` in `load/budget.rs`
holds it under 64 KiB (`--features dhat-heap --lib -- --ignored
registry_changes --test-threads 1`; ignored otherwise, since dhat would
count the bytes of every test running beside it). What is written was already only the changed rows,
in one batch.

## Responsiveness

How the app holds up with many agents at once, how to measure it, and
what it is held to.

### The load harness

`crates/surface/aura-app/src/event_loop/tests/load/` runs the real event
loop (`run_loop`) and the real terminal UI (`aura_ui_terminal::App`, its
renderer and its frame loop, `terminal::frames::run`, on a 200×60 test
screen) with N simulated agents:

- a channel's coordinator with N members: half on this computer, half on
  cloud machines, plus N archived agents in the registry, as a long-lived
  data directory has them;
- each local member is assigned work every 2 s, which its mock model
  answers, so turns start and end, reports go back to the coordinator as
  inbox mail, and the coordinator's turns post to the channel;
- each cloud member streams one long turn through the real cloud turn
  path: text every 20 ms, and a tool step every 25 texts;
- the user types into the input every 37 ms, and each key is timed from
  its arrival to the end of the frame that shows it;
- the user switches agents every second, between cloud and local
  members by turns, and scrolls;
- a probe goes to the loop every 50 ms, to time how long an event waits
  before the loop takes it;
- the UI, the loop and the agents run at the app's
  [CPU priorities](configuration.md#cpu-priority).

Run it in release:

```sh
AURA_LOAD_AGENTS=10,50,200 cargo test --release -p aura-app --lib -- load:: --ignored --nocapture
```

- `AURA_LOAD_SECS` sets the measured span; the default is 10 s, after a
  2 s warm-up.
- `AURA_LOAD_UNPACED=1` builds the agent lists and saves the inbox after
  every event, as the app did before the pacing below, for comparison.
- `AURA_LOAD_CONTENT` adds what agents send besides short replies, as a
  comma list:
  - `code`: each cloud member's reply is a code block streaming four
    lines at a time, 2,000 lines before the block closes;
  - `tools`: every tenth cloud member's tool steps write 256 KiB, its
    input streaming in for five seconds, and print 1 MiB;
  - `mail`: 200 mails a second arrive in the INBOX;
  - `long`: the first local members' chats hold 2,000 messages each, so
    a switch to one shows a long chat;
  - `resize`: the screen narrows and widens every second;
  - `all`: each of them.
- `AURA_LOAD_BURN=N` keeps N processes busy, started as the agents'
  commands are, as builds and tests keep a machine busy.
- Each N prints a table. It shows:
  - how long probes waited (event-loop latency);
  - the loop's time per event, by kind;
  - frame time, and how long each key waited for the frame that showed
    it;
  - the UI's time per command, by kind;
  - how many commands waited for the UI;
  - the longest stall on the UI thread: the longest it went without
    looking for input;
  - how many agent events were dropped on a full channel;
  - the process's resident memory before and after.

Run it, and the app's other tests, with the temp folder outside any git
repository (`/tmp` is: `git -C "$TMPDIR" rev-parse --show-toplevel` must
fail). A local channel member whose project folder is in a repository
works in a git worktree of it, on a branch of its own
(`isolation/member.rs`). With `TMPDIR` inside a checkout, every member a
run starts adds a worktree and a branch to that checkout's repository,
thousands over a day: budget runs took 71 to 147 s instead of about
13 s, so their numbers were void, and the tests that expect no
repository around their folders failed.

The app logs a warning whenever one loop event takes over 100 ms, naming
its kind (`The event loop was held up by one event`). Events over 20 ms
are logged at debug level.

### Comparing runs

One run says little: on a laptop the same build's numbers move by more
than most changes do (key to frame p99 from 5 to 20 ms over eleven runs
of the same code). To tell whether a change helps:

- **Measure alike.** Every run compared is on mains power, with the
  same platform profile (`/sys/firmware/acpi/platform_profile`), with
  the temp folder outside any git repository (above), and nothing heavy
  runs meanwhile: no builds, tests or merge queue checks.
  The runner pauses between runs, 30 s by default, so the machine is
  back where it was before the next.
- **Judge by the spread.** Run each build five times, interleaved
  (A B, A B, ...), each run in a fresh process. A change counts when its
  median is better by more than half the larger of the two builds'
  ranges, and at least four of the five pairs (the two builds' runs in
  one round) agree. Anything less is no change.

`scripts/load-runs.sh` does both. Name each build as a commit, or `.` for
this checkout with its uncommitted changes, with `+NAME=value` settings
for its runs if wanted:

```sh
scripts/load-runs.sh main .
AURA_LOAD_CONTENT=all AURA_LOAD_BURN=16 scripts/load-runs.sh 6efec7acd main
scripts/load-runs.sh main+AURA_RUNTIME_NICE=5 main+AURA_RUNTIME_NICE=7
```

It checks each commit out once, in a detached worktree under
`.worktrees/`, and builds each harness once (`--profile cloud-dev`) into
one target directory. Before and after each run it notes the platform
profile, mains power, the cores' clocks, the hottest thermal zone and
the load average. At the end it prints each build's median and range of
every number, and whether each build after the first is better, worse
or the same by the rule above. `LOAD_ROUNDS`, `LOAD_SECS` and
`LOAD_PAUSE` set the rounds (5), the measured span (30 s) and the pause
(30 s), and `scripts/load-runs.sh --compare <runs.tsv>` judges saved
runs again. Run it with no arguments for the rest.

### Numbers

Release build, 4 vCPU (AMD EPYC), 10 s measured. Times are in
milliseconds.

#### Before (`AURA_LOAD_UNPACED=1`, the behaviour before this change)

| N | loop busy | probe wait p99 / max | slowest kinds (total ms) | UI work per 10 s | frame p99 | longest UI stall |
|---|---|---|---|---|---|---|
| 10 | 1% | 0.03 / 0.04 | inbox message 43, inbox save 22, work done 11 | ≈ 20 ms | 1.8 | 2.7 |
| 50 | 7% | 0.04 / 0.06 | inbox message 347, inbox save 179, work done 144 | ≈ 180 ms | 1.5 | 2.1 |
| 200 | **68%** | **15.6 / 32.0** | inbox message 2,648, work done 2,536, inbox save 1,574 | ≈ 1,860 ms | 1.3 | 12.4 |

At N = 200, every loop event that started or ended a turn cost 2 to 17
ms, and the UI processed 2,500 copies of each agent list per 10 s.

#### After

| N | loop busy | probe wait p99 / max | slowest kinds (total ms) | UI work per 10 s | frame p99 | longest UI stall |
|---|---|---|---|---|---|---|
| 10 | 1% | 0.03 / 0.04 | inbox message 33, agent lists 11, inbox save 3 | ≈ 20 ms | 1.7 | 1.8 |
| 50 | 3% | 0.04 / 0.06 | inbox message 219, agent lists 16, work done 12, inbox save 9 | ≈ 140 ms | 1.4 | 1.6 |
| 200 | **15%** | **0.05 / 0.08** | inbox message 962, work done 489, inbox save 27, agent lists 9 | ≈ 1,000 ms | 2.9 | 12.4 |

### What held the loop up, ranked

Measured at N = 200 by switching each suspect off and running again.

1. **The agent lists, rebuilt on every turn start and end and every
   assignment** (`AgentHub::send_agent_list`, 34 call sites).
   - Each build read every agent's record head, the archived agents' too.
   - Each sent four whole lists that the UI rebuilt its trees from.
   - Switching it off took the loop from 68% to 32% busy and probe wait
     p99 from 15.6 ms to 0.05 ms.
   - The UI also spent about 1.2 s per 10 s on the list commands.
2. **The inbox save after every loop event** (#96).
   - Each event built and compared a full snapshot of what is owed,
     queued, running, the threads and the factory's stages, and waited
     for the write.
   - It cost 1,574 ms of loop time per 10 s, of which only about 30% was
     the write; the rest was building and comparing the snapshot.
3. **What is left is the work itself.** Delivering an inbox message
   (about 1 ms) and ending a turn (about 0.5 ms) grow only slowly with N.

These were checked and are not the cause in this load:
- **Rendering:** a frame takes under 3.2 ms at any N, with off-screen
  chats not wrapped.
- **Cloud streams:** about 48,000 text commands per 10 s cost the UI
  167 ms in total.
- **Cloud hub lock contention:** the streams here are fed in-process,
  so the real cloud hub's sockets and locks are not exercised; see
  below.

### The fixes

- **Pacing** (`event_loop/pacing.rs`).
  - The agent lists are built at most every 250 ms and the loop's own
    inbox saves happen at most every 200 ms.
  - The first ask after a quiet interval still runs at once.
  - An ask within the interval marks the work due, and the loop runs it
    once the interval is over, with the state as it is then. The last
    ask is never lost.
  - While the loop handles what the user just did (a UI event), lists go
    at once, so the user sees their own action immediately.
- **What is not paced.** Saves that something waits on are still
  written, and waited for, at once:
  - mail filed by `assign`, `send_to_agent` and cloud machines
    (`saved::persist`);
  - the loop's last save at shutdown (`flush_saved`).
  - A crash can lose at most the loop's own changes of the last 200 ms,
    never anything a sender was told was sent.

### Content, and a busy machine

The numbers above are for short replies. With code, tool output, mail
and long chats, the UI was what held the app up, not the loop.

N = 200, 10 s measured, built with `--profile cloud-dev` (release
without LTO) on an 8-core laptop (Intel Core Ultra 7 258V). Times are
in milliseconds; frames are those drawn in the 10 s.

#### Before (the app before the fixes below)

| content | loop busy | probe wait p99 | frames | frame p99 / max | key to frame p99 / max | longest UI stall |
|---|---|---|---|---|---|---|
| short replies | 18% | 1.1 | 270 | 2.0 / 4.3 | 2.9 / 4.8 | 5.6 |
| code | 29% | 95 | 131 | **596 / 720** | **888 / 1,321** | **761** |
| tools | 20% | 1.1 | 270 | 1.6 / 2.3 | 3.1 / 5.5 | 6.7 |
| mail | 21% | 2.7 | 271 | 2.0 / 7.7 | **35 / 48** | **53** |
| long | 26% | 4.5 | 270 | 9.9 / 11.9 | 10.0 / 12.7 | 12.6 |
| resize | 19% | 3.0 | 270 | 1.8 / 2.2 | 3.0 / 4.1 | 6.3 |
| short replies, 16 busy processes | **76%** | **37** | 270 | 7.2 / 11.9 | 9.2 / 13.2 | 14.2 |
| all, 16 busy processes | **95%** | **127** | 104 | **635 / 743** | **1,268 / 1,474** | **843** |

#### After

| content | loop busy | probe wait p99 | frames | frame p99 / max | key to frame p99 / max | longest UI stall |
|---|---|---|---|---|---|---|
| short replies | 18% | 0.6 | 810 | 1.6 / 2.4 | 2.1 / 3.2 | 4.0 |
| code | 20% | 1.2 | 758 | 4.6 / 10.9 | 4.9 / 9.1 | 11.4 |
| tools | 15% | 0.4 | 809 | 1.7 / 2.4 | 2.9 / 3.2 | 6.8 |
| mail | 18% | 0.7 | 809 | 1.4 / 4.0 | 2.0 / 2.4 | 4.2 |
| long | 21% | 2.1 | 804 | 1.9 / 3.9 | 2.8 / 4.4 | 5.6 |
| resize | 17% | 0.4 | 809 | 1.5 / 3.4 | 2.4 / 2.8 | 5.4 |
| all | 22% | 1.5 | 752 | 5.9 / 21.3 | 6.8 / 13.8 | 21.7 |
| short replies, 16 busy processes | 63% | 18 | 688 | 5.4 / 13.3 | 10.9 / 21.1 | 22.4 |
| all, 16 busy processes | 77% | 26 | 589 | 13.8 / 17.4 | 18.6 / 23.3 | 20.8 |

- The typing alone draws 270 frames: before, the screen was drawn only
  for a key or a 50 ms tick; now what the agents change gets a frame up
  to 60 times a second too.
- Runs vary, so the last three rows are the middle of several. Over
  eleven runs of all content, key to frame p99 was 5 to 20 ms (under
  8 ms in nine) and the longest stall 9 to 38 ms. Over three busy runs
  each, key to frame p99 was 10 to 12.5 ms with short replies and 9 to
  20 ms with all content, whose longest stall was 18 to 67 ms.
- With short replies and 16 busy processes, keys show a little later
  than before (the slowest 19 to 28 ms instead of 13). The app's own
  threads now run 3 nice levels below the UI instead of 10, so they
  compete with it more, and in return the loop takes events sooner
  (probe wait p99 11 to 24 ms instead of 37). Runs right after that
  change showed the same.

### What held the UI up, and the fixes

Largest first, each measured at N = 200 when it was made.

1. **Streaming code, highlighted from the top for every chunk.**
   - Each chunk of an open code block laid the whole block out again,
     every line highlighted from the top (syntect takes about 160 µs a
     Rust line), so a frame cost more the longer the block got.
   - A growing block (`GrowingCodeBlock` in `aura-ui-widgets`) now
     highlights each whole line once as it comes and keeps its rows; a
     reply that stops streaming is finished from its streamed layout.
   - Code: frame p99 596 ms to 156 ms, longest stall 761 ms to 381 ms.
2. **Long code, highlighted in the frame that showed it.**
   - A switch to a member mid-stream, a resize, or a reply that showed a
     long block at once held one frame up for the whole block.
   - Code over 2 KiB is now highlighted on two other threads
     (`syntax/later.rs`) and drawn plain until its colors are ready; one
     more frame then draws it in color. What each line was highlighted
     to is kept, up to 32 MiB, so a switch back, a resize or a new theme
     colors a closed block again without highlighting it. A block still
     streaming is highlighted again from the top after a resize, as
     `GrowingCodeBlock` keeps highlighting of its own. Only the
     terminal's frame loop and the desktop window highlight later;
     anything else, tests included, highlights at once.
   - All content: frame p99 493 ms to 7.7 ms, key to frame p99 687 ms
     to 13 ms.
3. **The INBOX, listed again for every mail.**
   - Each mail grouped, sorted and formatted up to 2,000 messages into
     rows again, whether the tab was open or not: 2.8 s of the UI
     thread's 10 s with 200 agents mailing each other.
   - The rows are now listed when next drawn or used after a change, and
     kept until the next one.
   - Mail: `AddMail` 2,819 ms to 30 ms in total, key to frame p99 35 ms
     to 2.9 ms. All content with 16 busy processes: key to frame p99
     542 ms to 18 ms.
4. **A busy machine, starving the loop.**
   - The app's own threads ran at the nice level of the builds and tests
     agents start, 10 below the UI.
   - They now run 3 below it (`AURA_RUNTIME_NICE`), the commands agents
     start still 10 (`AURA_AGENT_NICE`), and the loop takes a waiting UI
     event before anything else.
   - Short replies with 16 busy processes: probe wait p99 37 ms to 9 ms,
     the loop busy 76% to 47% of the time.
5. **A burst of commands, applied whole.**
   - The terminal applied every command waiting, up to 4,096, and the
     desktop each batch from its inbox whole, up to about 5,000, before
     it looked at input or drew again.
   - Both now apply 4 ms of commands at a time, in order and at least
     one each time, and keep the rest for after the next input or frame.
     What is left stays in the channel, so a UI that is behind still
     holds the session up rather than queueing without bound.
   - The harness's bursts are too small to show it in its numbers.
6. **Twenty frames a second.**
   - What the agents changed on screen waited for the next 50 ms tick.
   - A change on screen now gets its frame 16 ms after the last one, or
     twice as long as that frame took, so drawing never takes more than
     half the UI's time. Animations still step once a tick, and an idle
     screen wakes no more often than before.
   - All content: 740 frames in 10 s instead of 271, half of them under
     0.9 ms instead of 1.5 ms. Drawing takes about 10% of a core instead
     of 5%.

The input also keeps its cursor while an agent works, and each terminal
frame is drawn as one synchronized update (mode 2026), so the cursor no
longer jumps about while anything streams.

Checked and left:
- **Merging streamed text.** 47,000 `AppendText` commands per 10 s cost
  1 to 3% of the UI thread, so merging them would save about 1%.
- **The agents' event channels.** No run dropped an event on one.
- **Laying out only what is on screen.** Resizing and 2,000-message
  chats draw within 4 ms on their own; long code is another matter
  (see below).

### What it is held to

- **Every test run** (counts, not times):
  - a burst of 100 list asks builds the lists once, and the last ask
    still goes from the loop once the interval is over;
  - 100 loop events save the inbox once;
  - a 2,000-line block streamed into a reply highlights each line once
    (plus the last two each frame);
  - long code is drawn plain until another thread highlights it, and the
    frame is drawn once more in color;
  - 100 mails list no INBOX rows until the rows are wanted;
  - 100 steps coming into a full TRACE feed (300 steps for each of 200
    agents) list no rows until the rows are wanted, and then once;
  - a graph node changed several times while the UI's channel is full
    reaches the UI as one update in its last state once the channel has
    room, instead of being dropped;
  - every placed channel member's reach is worked out in one blocking
    call, each the reach worked out for that member alone;
  - commands left when time runs out are applied next, in order, in the
    terminal and the desktop;
  - no command is applied between a key and the frame that shows it, in
    the terminal and the desktop, unless commands have waited 50 ms, as
    under a flood of input;
  - the next frame comes 16 ms after the last, or twice the time it took,
    and the tick still every 50 ms;
  - the cursor stays in the input while a reply streams.
- **`load::budget::the_app_stays_responsive_with_200_agents`** (ignored;
  run it in release with `--ignored`), at N = 200 with all content unless
  `AURA_LOAD_CONTENT` names other. In brackets, what it was before the
  fixes above, and what eight runs of all content gave after:
  - probe wait p99 within 5 ms (15.6 ms before the pacing, with short
    replies; 0.3 to 2.7 ms);
  - the loop busy at most 40% of the time (68% before the pacing; 19 to
    23%);
  - no loop event over 100 ms;
  - frame p99 within 16 ms (596 ms with code before; 4.3 to 5.9 ms);
  - key to frame p99 within 16 ms, a frame at 60 Hz (888 ms with code
    before; 5.1 to 7.3 ms);
  - the UI never more than 50 ms without looking for input (761 ms with
    code before; 9 to 22 ms).
  - With `AURA_LOAD_UNPACED=1` it fails, as the code before the pacing
    does.

### Not covered yet

- **Real cloud sockets.** The harness feeds cloud streams in-process, so
  the cloud hub's sockets, mirror copies and locks are not measured.
- **Frames with long code** are the slowest left: up to 11 ms with code
  alone, 12 to 17 ms with tools, resizing or long chats besides, and up
  to 37 ms with all content at once. Which frames those are hasn't been
  traced; a block is still laid out whole, so laying out only the rows
  on screen is the likely fix.
- **The desktop app** applies commands 4 ms at a time and highlights long
  code later, as the terminal does, but the harness drives the terminal
  UI only, so the desktop's frames under load are not measured.
- **The loop's own work.** Delivering mail and ending turns are the
  largest costs left on the loop: about 1.7 s and 0.55 s of its 10 s
  with all content. They need a profile before any of it moves off the
  loop.
- **A busy machine.** With 16 busy processes on 8 cores the loop is busy
  32 to 92% of the time, and a key waits 9 to 20 ms at p99. With short
  replies, probe wait p99 was 8.5 to 9.6 ms right after the priority
  change and is 11 to 24 ms now; whether a later change or the laptop's
  state accounts for that hasn't been found.
- **Commands the harness doesn't send.** It sends no `SetTasks`, and
  `CompleteTool`, about 200 a second, only for `read_file` and
  `write_file` results, which need no formatting. `SetRecords` comes
  once with the history, and `SetPlans` only when shown. So the cost of
  tasks, other tools' results, records and plans under load is
  unmeasured.
- **Memory** grows with the load: resident 100 to 290 MiB at N = 200
  over 10 s, and about 370 MiB with all content. See Memory above.

## Startup

How long the app takes to start with many agents
(`crates/surface/aura-app/tests/startup_perf.rs`):

```text
cargo test --release -p aura-app --test it startup_perf:: -- --ignored --nocapture
```

The test writes N agents with 400 turns each (about 2 KB per message)
to a fresh data directory, opens it once as the previous run would, then
times `session::start` with the mock provider. The cloud is not
configured. Each time is in milliseconds from the call:

- **start**: `session::start` returns. No frame is drawn before this.
- **chat**: the chat the session opens on is sent.
- **usable**: the loop answers the UI's first event. From here, typing,
  switching chats and opening channels are handled.
- **loaded**: startup's background steps are done (`StartupDone`).

The middle of three runs, on the build machine (release build):

| Agents | Before: start | chat | usable | After: start | chat | usable | loaded |
|-------:|-----:|-----:|-------:|-----:|-----:|-------:|-------:|
| 10     | 153  | 154  | 203    | 117  | 118  | 118    | 165    |
| 50     | 114  | 115  | 168    | 108  | 108  | 109    | 149    |
| 200    | 119  | 120  | 162    | 122  | 123  | 124    | 160    |

Both columns are on the same main (`1ef4d378`). Measured again after
merging the later main, "after" was 159/160/160/202 ms at 10 agents,
134/134/135/184 at 50 and 126/127/128/165 at 200: run-to-run noise
is about 40 ms, but "usable" stays within a few milliseconds of
"chat" in every run.

Before, the loop took no UI event until it had sent the side panels,
brought the cloud hub up, refreshed peer reach and resumed everything
the last run cut short, so "usable" came 35 to 55 ms after "chat"
with no cloud. Each of those steps scales with what it waits on: with
the cloud configured, its connect and the reach refresh are network
calls. Now the loop takes UI events once the saved inbox is restored,
and runs those steps one at a time between them (`event_loop::startup`).
So "usable" follows "chat" within a few milliseconds whatever the
steps cost, and they finish by "loaded".

The number of agents barely moves startup. The session reads only the
open chat's record. The agents panel's rows took 4 ms with 200 agents,
and rebuilding a 400-turn chat about 30 ms. What remains is opening the
database (about 100 ms). The first start after a lot was written pays
more for it: 0.7 s with 200 agents of 400 turns
(`AURA_PERF_FIRST_OPEN=1`).

The session also opens on the chat the UI was last in, a channel or an
agent (`SessionOptions::open_on`, read from `ui_selection.json`).
Before, it opened on the registry's active agent and the UI then
switched, loading a second chat.

### Agents come back one at a time

What a restart brings back starts one agent at a time
(`event_loop::restart_pace`): the cloud turns followed again on their
machines, the turns the quit cut short, the agents that still owe
reports, and the restored queues, in that order. A reconnect of the
cloud later in a run starts its queued agents the same way. Before,
each of those loops started every agent at once, and with many agents
the sessions, kernels, first model calls and machine wakes all loading
together could take down the computer.

- The next agent starts once the one before has loaded: a local turn's
  first output from its model (or its call failing), a cloud turn's
  first event past waking its machine, or its turn, move or start
  ending. One that hasn't loaded within 3 minutes (`LOAD_TIMEOUT`, as a
  sleeping machine can take that long to wake) stops holding up the
  rest.
- An agent with nothing to load (skipped, busy, held, or queued behind
  its own work) doesn't wait: the next one starts straight after it.
- A followed cloud turn counts as running from when it is queued, so no
  second turn starts on its machine meanwhile. One the user stops while
  it waits goes next, loading or not, since only reaching its machine
  stops it there.
- An agent waiting its turn stays in the saved inbox's `pending_resume`
  until it carries on, so a quit partway through resumes the rest next
  time.
- Work the user sends never waits: it starts its agent at once, and that
  agent's entry finds it busy when its turn comes.
- Tests run unpaced (`RestartPace::paced` is off under `cfg(test)`), so
  they see every agent back at once, as before; `tests/restart_pacing.rs`
  turns it on.

## Channel members' status lines

The second line under each member of a channel's MEMBERS tab says what
the member is doing, and, while it works on a task, reminds the user
which task. It is the only agent list with a live line: archived
members show their title, and PROJECTS, ARCHIVE and AGENTS show none.

### How the line is fed and drawn

- Each member's stream reaches the UI as `UiCommand::ForAgent`. One for
  a member off screen is applied to its held chat
  (`app/agent_views/offscreen.rs`) and asks for no frame of its own. A
  cloud member sends text about every 20 ms and a tool step every 25
  texts.
- While any member works its spinner turns, so every 50 ms tick renders
  the whole UI again. The line is computed then, for the members on
  screen only (`renderer/channel_side.rs`, `app/now_line.rs`).
- On the desktop the native panels are drawn from the list views the UI
  hands over, and only the grid rows whose contents changed are painted
  anew. A status swipe (a new step sliding in) makes the steps between
  ticks full renders instead of quad retouches; with 20 or more members
  some member is always mid-swipe.

### What changed

- **A line is read from its chat only when it may have changed**
  (`app/now_line/memo.rs`). Reading it walks the chat back to its
  latest running step, all of it while the member thinks or writes. A
  kept line goes when a command for that member arrives (streamed reply
  and thinking text excepted), when the chat's message count or
  streaming state differs, when a running tool's line may be shortened,
  or when a frame doesn't draw the member.
- **MEMBERS no longer copies the channel each frame.** It borrows it,
  builds the rows and notes the status lines after, and finds the member
  lit as the agent in the chat once per frame instead of on every row.
- **Lists are drawn line by line** (`view::draw_lines`), not laid out by
  a `Paragraph` first, both into the grid and from the views the desktop
  draws. A list's lines never wrap, so the layout did nothing but cost:
  140 µs of MEMBERS' frame with 24 members, 77 µs now.
- **A command for a chat off screen allocates less**: its view's key is
  put back rather than copied, and the agent's name is looked up only
  for a notice.

### Numbers

`members_timings` in `aura-ui-terminal` (`renderer/members_bench.rs`)
opens a channel with N members at work, three in four on a task, each
chat holding 600 messages, the coordinator on screen, on a 200×60
screen. Each 50 ms tick every member thinks, streams text three times a
tick, or runs a tool, out of step with the others. `members_timings` in
`aura-desktop` (`shell/bench/members.rs`) runs 24 such members for ten
seconds of the window's clock. Both are run as in
[Comparing runs](#comparing-runs): five interleaved rounds, the
`cloud-dev` profile, 4 vCPU, the medians below with each range.

| | Before | After |
|---|---|---|
| Lines read from chats per frame, 24 / 48 members | 24 / 25 | 7.5 / 7.8 |
| MEMBERS drawn alone, p50 ms, 24 members | 0.259 (0.242–0.288) | 0.231 (0.214–0.237) |
| MEMBERS drawn alone, p50 ms, 48 members | 0.309 (0.283–0.466) | 0.230 (0.227–0.241) |
| MEMBERS drawn alone, p99 ms, 48 members | 0.506 (0.466–0.588) | 0.388 (0.356–0.405) |
| Whole screen, p50 ms, 24 / 48 members | 0.677 / 0.671 | 0.642 / 0.616 |
| Applying a tick's commands, p50 ms, 24 / 48 | 0.043 / 0.078 | 0.044 / 0.072 |
| Desktop frame, mean ms, 24 members | 1.218 (1.004–1.703) | 1.088 (0.970–1.275) |
| Ticks with a status swipe, of 200 | 200 | 200 |
| Frames an idle channel asks for, of 100 ticks | 1 | 1 |

At 600 messages reading a line is cheap: with every line read every
frame the after build's MEMBERS takes about as long. Most of the gain is
the drawing. The desktop paints 36 grid rows anew over the ten seconds
instead of 6: the members turning to their titles and fading in.

### Title and info rotation

A working member with a task (its title, else the subtask it was
spawned for) takes turns between what it is doing and that task
(`app/now_line/rotation.rs`):

- Its turn starts on the info, shown for 6 s; then the title shows for
  3 s, the info for 6 s, and so on. The info shows first and longest
  because it changes; the title is the reminder.
- Each member is offset by one of 8 slots 250 ms apart, picked by a hash
  of its id, so a channel's rows turn in a loose wave over 2 s and a
  member keeps its slot from one run to the next. The clock starts when
  its row first shows it at work, on the frame clock.
- Each turn fades the new line in from the background over 400 ms, in 4
  steps of 100 ms; the first info of a turn shows at once. A lit row,
  and a theme without animations, show it at once.
- A member with no task shows its info alone, an idle member its title
  (or `Idle`), and a failed, starting, waiting, reconnecting, warning or
  node-update line stays put.
- A turn never slides: a fade only changes the row's color, so it never
  sets `status_sliding` and costs no frame of its own. It shows on the
  ticks the member's spinner already draws, and an idle channel asks for
  no frames.

## Merge queue live run view

A click on a QUEUE row opens the merge over the chat with its run's
output as it comes (`renderer/detail/merge_entry.rs`). On a run of a
few thousand lines it took half a second a frame, and it draws a frame
for every wheel tick, pointer move, part of output and the one-second
live clock. Measured with an ignored test on a 200×60 test terminal:

```sh
cargo test --release -p aura-ui-terminal --lib merge_entry_perf -- --ignored --nocapture
```

It takes in N lines of cargo test output (some wider than the panel,
some long paths) as one part, opens the panel, then times a frame with
no change, a page scroll and its frame, 20 lines arriving and their
frame (each averaged over 30), a frame at a new width, and a frame of
the merge runner's panel on the same run. Each figure is the best of 3.
`AURA_PERF_LINES` changes the sizes. Before, the UI held at most 5,000
lines, so the 20,000-line run showed its last 5,000.

| Lines  | When   | Apply    | Open      | Idle      | Scroll    | Follow    | Expand    | Runner panel |
|-------:|--------|---------:|----------:|----------:|----------:|----------:|----------:|-------------:|
| 5,000  | Before | 5.43 ms  | 531.88 ms | 515.50 ms | 517.91 ms | 521.25 ms | 510.14 ms | 2.08 ms      |
| 5,000  | After  | 0.39 ms  | 0.83 ms   | 0.48 ms   | 0.49 ms   | 0.50 ms   | 0.72 ms   | 2.63 ms      |
| 20,000 | Before | 86.04 ms | 534.51 ms | 528.28 ms | 536.34 ms | 537.61 ms | 530.54 ms | 2.09 ms      |
| 20,000 | After  | 1.97 ms  | 1.70 ms   | 0.48 ms   | 0.50 ms   | 0.51 ms   | 1.43 ms   | 1.65 ms      |

### What was slow, and the fixes

1. **Placing each line on screen measured every line before it.** The
   panel worked out the row each line starts on by summing the rows of
   all the lines above it, for every line: N²/2 line measurements a
   frame, about 12.5 million at 5,000 lines. Now the document above
   `OUTPUT` (some 20 lines, where every link and time is) is summed
   once, and the output's rows come from counts kept between frames.
2. **Every frame rebuilt the whole log.** Each frame cleaned every
   output line of escape sequences and tabs and copied it three times
   into the document. Now lines are cleaned once as they arrive, and the
   panel lays out only the rows on screen, straight from the run
   (`Source::Run`).
3. **Every frame measured every line's wrapping.** Row counts are kept
   per run, generation and width (`OutputRows`): a frame measures only
   the lines that arrived since the last, lines dropped at the cap cost
   nothing, and a new width (expand, restore, a resize) measures each
   line once.
4. **Taking in output was quadratic in a part's size.** Splitting a
   part into lines drained each line from the front of the text, moving
   the rest every time: 86 ms for the 1.6 MB part. Now one pass splits
   it, and lines that would be dropped at once are never cleaned.
5. **Opening the panel again added the log again.** Each new watch
   reads the log from its start, and the UI appended it to what it held,
   so a run opened three times showed its lines three times, up to the
   cap. The watch's first part now says `restart` and replaces it.

The merge runner's panel lays out every run it shows each frame, so it
keeps to a running run's newest 5,000 lines; it stays near 2 ms.

## Merge queue log follower

While a check runs, the queue follows its log (`live/log_tail.rs`,
`Reading::read_more`): every 250 ms it reads up to 256 KiB from where it
stopped and turns each line into the run's feed. It split the read into
lines by draining each line from the front of the text, which moved
everything after that line each time: quadratic in a read's size. Now
one pass (`take_lines`) hands out each whole line, and the unfinished
end is moved once per read. A read with no `\n` in it is not split
again, so a long unfinished line is not scanned on every read. The lines
are exactly the old ones: the `\n` and any `\r` before it are dropped, a
partial last line waits for the next read, and a read may end anywhere,
even between `\r` and `\n` (`live/log_tail/split_tests.rs` checks every
cut of a mixed log against the old loop).

Measured with an ignored test that reads a log of N cargo test lines
(some long, every tenth CRLF) from its start, best of 3:

```sh
cargo test --release -p aura-exec-merge-queue --lib log_tail_perf -- --ignored --nocapture
```

| Lines   | Bytes   | Before    | After    |
|--------:|--------:|----------:|---------:|
| 5,000   | 179 KB  | 6.23 ms   | 0.90 ms  |
| 20,000  | 728 KB  | 32.48 ms  | 3.36 ms  |
| 100,000 | 3.7 MB  | 187.15 ms | 14.27 ms |

A read is at most 256 KiB, which kept the old cost per read bounded,
but a follower that starts behind or a check that prints fast spent tens
of milliseconds a read moving text. `AURA_PERF_LINES` changes the sizes.

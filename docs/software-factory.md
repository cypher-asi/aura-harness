# Software factory

The user gives a channel requirements. The channel's members plan the
work, build it and ship it, each task on its own branch, and a merge
queue lands submitted pushes on `main` one at a time **through the branch's
GitHub PR**: it opens or updates the PR, tests it merged with the latest
`main`, and merges it pinned to the tested head. Nobody has to approve a
plan (unless the user asks to, with `/plan`) or press merge, and nobody merges a PR by hand. Merging straight
into `main` without a PR is an opt-in (`land = "push"`, below), and is
how a repo that isn't on GitHub lands. Agents ask a
question only when a wrong guess could cause harm, lose data or leave
major inconsistencies.

For human review before queue submission, commit the changes and call `git_push` with `{"enqueue": false}` instead of `git_ship`. This updates the branch on `origin` without submitting it to the queue (`pushed: true`, `queued: false`). It does not withdraw an earlier queue entry. To submit after review, call `git_ship` on the branch.

```mermaid
flowchart LR
    A[assignment or typed task] --> P[plan mode: create_plan]
    P -- plan written --> B[build the plan]
    P -- asked a question --> P
    B --> S[git_ship: commit, pull main, push the task's branch]
    S --> Q[(merge queue)]
    Q -- open or update the PR, merge with main, build, test pass --> M[PR merged at the tested head]
    Q -- conflict or failure --> F[PR stays open with a comment; reason back to the agent]
    F --> B
```

## 1. Plan, then build, with no stop between

Code: `crates/surface/aura-app/src/event_loop/factory/flow.rs` (the stages,
pure and unit-tested) and `factory/hooks.rs` (where the event loop applies
them).

- When a channel member that isn't the coordinator gets an inbox
  **assignment** that is a new task, it enters the flow at `Assigned`. A
  member's first assignment, a `fresh` one and a plan-only one are new
  tasks. It moves to `Planning` when the assignment's work starts, not
  when the message arrives, so a turn still running for an earlier task
  is not taken for the new one. Any other assignment to a member that has
  a task follows on from it and builds, with no plan first ("Work that
  follows on", below).
- **A bare `/plan`'s planner** enters the flow at `Assigned` as it joins
  the channel (`channels::start_planner`). The request typed into its
  chat is its task. `/plan <request>` goes to the coordinator instead, for
  a plan the user reviews ("Plan review with `/plan`", below).
- A **task typed** straight into a member's chat enters the flow too, as
  its turn starts (`hooks::typed_task`). These messages are not tasks and
  run as before:
  - "implement" or `/build`, which build the plan;
  - anything sent to a member the user put in plan mode, which waits for
    "implement" or `/build`;
  - an @mention from the coordinator's chat, which is conversation;
  - a message to a local member with a plan still open, which carries on
    with that plan (`continue_open_plan`).
- A turn at `Planning` runs in **plan mode**. For a local agent the kernel
  switches its policy, as `/plan` does. For a cloud agent the hub sets the
  mode, so the machine gets the plan-mode prompt. Either way the chat
  shows plan mode, with no note about it (`/plan`'s note about
  "implement" is for plan mode chosen by hand). The plan the turn writes
  shows in the chat as a plan card, "Creating plan..." then "Created
  Plan", which opens the plan in a modal. The channel's MEMBERS
  shows `(P)` after the member's name, as PROJECTS does.
- Nobody is asked to start the build. While the agent is at `Planning`,
  its `<plan_mode>` section is the one for a plan built right after the
  turn (`plan_mode::Build::RightAway`, from `AgentHub::plan_build`). It
  tells the model to ask only when a wrong guess is harmful, and to end
  its turn once the plan is written instead of telling the user to say
  "implement". A local agent's "Plan ready" note says the plan is built
  next, without waiting for approval.
- When the turn ends having run `create_plan` itself, the hub queues the
  build at the front of the agent's work. The plan is read from the turn's
  own tool calls (`factory::turn`), so an older plan is never taken for
  the new one, and rewriting the same plan file counts:
  - a local agent gets `Work::Build`, the same path as `/build`, and its
    chat says "Building <plan>";
  - a cloud agent gets the build-plan prompt after leaving plan mode, and
    its chat says "Plan written: building it now."
    (`hooks::BUILDING_PLAN`).

  The inbox answer to the coordinator waits for the build turn, so the
  report says what was built rather than "plan written".
- When the turn ends **without** a plan, the agent asked a question. The
  question goes back as its answer, and the agent stays at `Planning`. The
  reply comes back to a turn that still plans, and once that turn writes a
  plan, the build starts. Switching the agent out of plan mode first takes
  the task over: it leaves the flow, and the next turn runs as asked.
- A turn that fails or is stopped leaves the flow. Its work is given up,
  as before. One that was planning also takes the agent out of plan mode,
  where it couldn't edit or ship.
- If the build can't start (`start_build` finds no plan to build), the
  flow ends and the planning turn's inbox answer is sent then.
- **Resume:** a plan that is open but unfinished, for example after a
  restart, carries on through the existing `continue_open_plan`. A new
  assignment always starts with a new plan, even if an old one is still
  open.
- Members are told the rules in a `<software_factory>` block after their
  `<channel>` block (`factory::FACTORY_RULES`). The block covers two
  things:
  - Plan first, and don't ask for approval.
  - Ask only when a wrong guess is harmful. Otherwise pick the safe
    default and say which one.

### When a planning turn writes no plan

A planning turn usually ends having written a plan with `create_plan`,
and the build follows. When it writes none, what it did decides
(`flow::advance`):

- **It asked something** (its last reply ends in a question): the reply
  comes back to a turn that is still planning.
- **It pushed**: the task is done.
- **Neither**: the task needed no plan, so the flow ends and the member
  leaves plan mode. Before this, such a member stayed "planning" with
  nothing to wait for, and went back into plan mode on every turn and
  every reopen.

### Entering and leaving plan mode

Code: `event_loop/mode_tools.rs` (the two tools),
`event_loop/modes/self_switch.rs` (what the loop does for them) and
`tests/self_plan_mode.rs`.

A member is never locked in plan mode. Every top-level agent that works
(so not a coordinator, and not a sub-agent, which works in its parent's
mode) has two tools that take no arguments and act on the caller only:

| Tool | What it does |
|---|---|
| `exit_plan_mode` | Returns the agent to the mode it had before plan mode. A task the factory was planning moves on to `Building`, so what the turn builds is still shipped and reported. |
| `enter_plan_mode` | Puts the agent in plan mode. A member that takes tasks moves to `Planning`, so the plan its turn writes is built right after. The tool's result carries the plan-mode instructions, since the turn's prompt was written before the switch. |

- Both pass plan mode's ceiling: the kernel classes them as plain
  invocations (`tool_mode_class`). A local agent's switch is recorded by
  its kernel as a `mode_change` entry before it takes effect, and holds
  from its next tool call. A cloud agent calls them through its hub
  (`ChannelHubTools`), which notes the mode for its next turn's prompt.
- `read-only` and `debug` are the user's to leave: `enter_plan_mode` is
  refused there, so planning is no way around them.
- At the `ask` and `strict` approval levels `exit_plan_mode` asks first,
  like any call that leads to edits. A channel member works at `yolo`, so
  nobody has to let it out.
- The `<plan_mode>` section says when to leave (`plan_mode::render`'s
  second argument): when the task needs no plan, for a plan built right
  after the turn; only when told to build, for a plan the user asked for.

### Work that follows on

Code: `factory/follow_on.rs`, `inbox/task_start.rs` and
`tests/follow_on.rs`.

An assignment used to reset its member to `Assigned` the moment it
arrived. One sent while the member's build ran dropped the build's ship
step, and the turn that took it up planned again, in plan mode, on top of
built and uncommitted work the member could then neither commit nor ship.

- `assign` settles, as it files an assignment, whether it **follows on**
  (`Owed::follows_on`): it is neither `fresh` nor plan-only, and its
  member has a task (an assignment it still owes, or the last one it
  reported finished). The mark is saved with what the member owes, so a
  restart keeps it.
- **Delivery never moves a member that builds or ships.** A new task that
  arrives then is handed out as its own turn starts, after the build and
  its ship have had their turns.
- **Work that follows on starts in build mode**, whatever earlier turns
  left behind: its member enters the flow at `Building`, leaves plan mode
  if it was in it, and is asked to ship what it built, as after a planned
  build. A task still to be planned takes the work in as part of what it
  plans, and a plan waiting for the user's review is revised by it (below).
  The member calls `enter_plan_mode` when it judges the work needs a plan.
- An assignment is settled by the first turn that takes it up. A prompt
  that names it again (a restart's resume, a retry) changes nothing, so a
  restart never sends a member that builds back to planning.
- **Archiving** a member ends a task of its that was still to be planned
  and takes it out of plan mode, so one brought back starts as its next
  work says. A plan waiting for review, and a build under way, are left.

### Across restarts

Each member's stage is saved with the reports members owe, in one atomic
write of `<data dir>/inbox-owed.json` (field `flows`). That write runs on
a blocking thread after every event the loop handles, and once more as
the app quits. The file is bounded (1,000 members, 2 MiB of saved
prompts) and is read as empty, with a warning, when it is corrupt. On
start, each member continues where it was (`factory/saved.rs`):

| Saved stage | What happens on reopen |
|---|---|
| assigned | Nothing extra: the task is the inbox's queued or undelivered message. |
| planning, turn under way | Plan mode, and the prompt that turn started with runs again. |
| planning, waiting for a reply | Plan mode; the reply comes back to a planning turn. |
| building | The build of its plan runs again. |
| shipping | It is asked to ship again. |
| reviewing | Plan mode; its plan still waits for the user's review (`factory/saved_review.rs` keeps it). |

The report its build held back is still owed, and goes out when the flow
ends. A cloud member whose turn was under way gets nothing re-queued,
since its turn goes on on its machine and is reattached. Members that
settled or failed (`Flows::leave`) are not saved, and archived ones are
dropped. A saved stage whose member owes no report, has nothing queued
and no turn under way is dropped as stale too (`saved::is_settled`): its
task is over even though the stage was saved before the flow saw it end. `Flows::resumes_after_restart` tells a turn resumed on reopen
that the factory has queued that member's work already.

### Plan review with `/plan`

Code: `factory/flow/review.rs` (the stage, pure and unit-tested),
`factory/review/` (the event loop's side), `inbox/plan_only.rs` (`assign`)
and `tests/plan_review.rs`.

The one stop in the flow is the user's own: `/plan <request>` typed in a
coordinator's chat, for complicated or risky work the user wants to see
before anything is built. A plain message works as above, with no stop.

```mermaid
flowchart LR
    U["/plan request"] --> C[coordinator: assign, plan_only]
    C --> P[member plans, plan mode]
    P -- plan written --> R[Reviewing: plan waits in the channel]
    R -- "revise (assign to, a reply)" --> P
    R -- Proceed --> B[build, ship]
    R -- Proceed with edits --> W[member rewrites its plan] --> B
    R -- Cancel --> X[member archived, todo cancelled]
```

- The UI sends the request to the coordinator as the user's message,
  `/plan` first (`channels::plan_in_channel`); no planner member starts.
  The coordinator hands it out with `assign` as any work. Work assigned
  in a coordinator turn that started from `/plan` is **plan only**
  whatever the call says (`plan_only` is the explicit flag), and its
  brief says so. The member is marked before its letter goes out
  (`Flows::request_review`).
- Its planning turn runs with the `<plan_mode>` section for a plan the
  user reviews (`plan_mode::Build::AfterReview`). When it writes a plan,
  the member moves to `Reviewing` (`Next::AwaitReview`) instead of
  `Building`: it stays in plan mode, nothing is queued, and its report to
  the coordinator is held back, as during a build. The plan (read from
  the turn's `create_plan` call) is kept with the channel it waits in,
  and the channel's chat says "Plan ready for your review: <name>" under
  the member's name. The coordinator's `<members_now>` says "plan waits
  for the user's review", and the stall sweep leaves the member alone.
- After each loop event the channels whose reviews changed get their list
  (`ChannelCommand::PlanReviews`); the chat shows it above the input.
- **Proceed** (`UiEvent::ReviewPlan`, `PlanDecision::Proceed`): as
  written, the build starts exactly as a factory build does. Edited, the
  member is asked to rewrite its plan at the same path to the user's
  version and end its turn; that turn's plan is built right after (if it
  wrote none, the approved plan is built as it was). Only the user
  proceeds: the coordinator has no way to start the build. "implement"
  typed in the member's own chat also counts as the user's go.
- **Revise**: any turn of the member while its plan waits (the
  coordinator passing the user's changes on with `assign` `to`, a
  message) goes back to planning, and the plan it writes goes back to
  review. A turn that writes none leaves the plan waiting. Its reply
  answers what it was asked, but never the plan-only assignment itself.
- **Cancel** (`PlanDecision::Cancel`, or the coordinator taking the
  work back with `assign` `withdraw`): the flow ends and the member leaves
  plan mode, the coordinator gets a reply saying the user cancelled with
  a `<task_cancelled todo_id="…"/>` line that cancels its todo, the
  channel says "Plan cancelled; nothing was built.", and the member is
  archived. No member, stage, owed report or open todo is left behind.
- Proceed and cancel act only on a plan waiting at `Reviewing` in the
  coordinator's own channel; while the member revises, they are refused.

#### In the chat (`aura-ui-terminal` `app/plan_review/`, `renderer/review_bar.rs`)

A **review bar** sits right above the plan bar under the coordinator's
chat, one entry per plan waiting there (newest first, three shown, a
"+N more waiting" row for the rest):

```text
●  Plan for review · RUS478 · Login form — proceed?
   Open plan   Edit   Proceed   Cancel
```

- **Open plan** shows the plan as the plan document over the chat, read
  from the text the hub sent, so it works for a cloud member's plan too.
- **Edit** puts the plan, as a person reads it (title, overview, todos,
  body, no frontmatter), in the chat input, setting the typed draft
  aside as editing a queued message does. The input's title reads
  "Editing RUS478's plan: Enter proceeds with your edits · Esc stops
  editing". Enter proceeds with the edits (unchanged text proceeds as
  written); Esc puts the draft back.
- **Proceed** builds it as written. A message that is only "proceed",
  "go ahead", "implement" and the like, or `/build [code]`, typed in the
  coordinator's chat while a plan waits does the same; with several
  waiting, `/build` takes the newest or the one whose code it names.
- **Cancel** asks first: the button turns to a red `Cancel?`, and only a
  second press cancels.
- While the member revises, the entry reads "RUS478 is revising its
  plan…" and only Open plan works.
- A bare `/plan` in a coordinator's chat sends nothing: it leaves
  `/plan ` in the input and says what it does. The slash menu describes
  `/plan` as a plan you review in a channel's chat.

#### Decisions

- **A bar above the input, not a card in the chat.** It stays in view
  however far the chat scrolls and keeps out of the chat's own drawing.
  The member's "Plan ready for your review" post still marks the moment
  in the chat.
- **Editing in the input, not in a panel.** The input already edits long
  text, and editing a queued message works the same way.
- **Only the user proceeds.** The coordinator can pass changes on or
  cancel, never start a reviewed plan's build. More work it assigns to
  the member revises the plan under review. A `fresh` task that is not
  plan-only is other work: the old review ends as it is sent.
- **The member itself is not locked.** It can call `exit_plan_mode` while
  its plan waits, though its instructions say to do so only when the user
  or its coordinator tells it to build. If it does, the review ends, its
  task builds, and the channel says "Left plan mode to build ...: its
  plan no longer waits for your review." under its name. To hold the
  member until the user proceeds instead, refuse the call in
  `self_switch::leave` while `Flows::review_of` has a mark.
- **Cancel asks twice**, since it archives the member.
- **A bare `/plan` in a channel shows a hint**; `/mode plan` still starts
  a planner member.

## 2. Ship: commit, pull main, push

When a task is done, the agent ships it with the `git_ship` tool
(`crates/exec/aura-exec-tools/src/git_tool/ship.rs`). Each step has a
timeout. The steps are:

1. **Commit** every change (`add -A`, `commit`). If nothing changed, this
   step does nothing. Two kinds of files never go in, whatever git tool
   commits (`git_commit`, `git_commit_push`, `git_ship`):
   - **Plans** (`.aura/plans/`): the plan tool's working notes, rewritten
     as an agent's todos change. They stay in the worktree, out of every
     commit, so one agent's plans never ride along in another task's PR.
     Plans already tracked on `main` stay there; a plan meant for the
     repo is committed by hand, outside the agent tools.
   - **The hub's seeded files** on an old cloud machine (`git_tool/seed.rs`).
2. **Pull its own branch:** `fetch origin refs/heads/<branch>` and merge
   it, so a merge the queue put on the PR's branch comes in first and the
   push stays a fast-forward. A branch origin doesn't have yet is skipped.
3. **Pull main:**
   - `fetch origin refs/heads/<target>`, then `merge --no-edit FETCH_HEAD`.
   - A conflict runs `merge --abort`, names the conflicted files and stops
     without pushing.
   - If origin has no `<target>` branch, the pull is skipped.
4. **Push** the current branch with `git_push_impl`. That respects the
   cloud node's branch pin.
5. **Return** the merge queue marker
   (`"merge_queue": {branch, head, remote}`).
6. A repo without `origin` skips steps 2 to 4, and its local branch is
   queued with `remote: null`.

How shipping is started:

- The factory rules (and, on a machine, the `<cloud_git>` note) tell the
  agent to call `git_ship` at the end.
- If a build turn ends without a push, the hub queues one more turn that
  asks the agent to ship (`hooks::SHIP_PROMPT`). The hub never runs git
  for an agent: every ship goes through the agent's own kernel and tool
  policy, like any other tool call.
- A local agent whose folder another channel member also works in is not
  asked: `add -A` there would commit the other member's work too. Its chat
  says so. `git_ship` calls of one folder also run one at a time, so two
  members never race on its index.

### One branch per task

Code: `crates/exec/aura-exec-tools/src/git_tool/branches.rs` and
`tools_start.rs`.

- `git_start_task { task }` fetches the target and checks out a new
  branch `aura/<task slug>-<agent code>` at `origin/<target>`. A name
  that exists here or on origin gets `-2`, `-3`, ... before the code, so
  no branch is ever reused. It refuses, naming them, while uncommitted
  changes or commits origin doesn't have would be left behind.
- The agent code comes from the machine's pinned branch, else from the
  current `aura/...-<code>` branch.
- A cloud machine is still placed on one branch, but may push that one
  and any other `aura/<slug>-<same code>` (`allowed_by_pin`). Another
  agent's branch, the protected branches and the queue's target stay
  refused.
- **Follow-up work.** When `git_ship` finds the branch's last push is
  already on the target and new commits sit on top, it moves them to a
  fresh branch first (named after its optional `task`, else the old
  name with a number) and ships that. A merged branch is never pushed
  again.
- The factory rules and the `<cloud_git>` note tell agents to start each
  task with `git_start_task` and never to merge a PR themselves.

## 3. No push skips the queue

Pushes from `run_command` are blocked, not detected: a push that already
reached the remote can't be taken back, and one to the target branch must
never land at all. There are two layers (`fs_tools/cmd/push_guard.rs`):

- **Typed pushes are refused.** A command whose words run `git push`,
  however it's typed (after git's global options, in a script, through
  `sh -c`, `env`, `xargs` or `eval`), `gh pr merge`, or a GitHub API
  call that merges or moves a branch (through `gh api` or `curl` to
  `api.github.com`: a PR's `pulls/<n>/merge`, a write to `/merges` or
  `/git/refs`, a GraphQL `mergePullRequest`, `enablePullRequestAutoMerge`
  or ref mutation), is refused
  before it runs, pointing the agent at `git_ship`. A command that only
  names a push (`git commit -m "git push later"`) is refused too, which
  is the safe side to err on.
- **Scripted pushes fail.** Every command `run_command` starts gets
  `url.aura-blocked-push://….pushInsteadOf` for `https://`, `http://`,
  `ssh://` and `git@` through `GIT_CONFIG_COUNT`. So a push that a
  script or a build makes goes to a URL no git transport serves, and
  never reaches the remote. Fetch, clone, pushes to a repository on
  disk (a test's bare fixture) and every other git command are
  unaffected. The push tools run git themselves, without it.

A deliberate evasion is still possible: a script file that clears
`GIT_CONFIG_COUNT`, or pushes to a remote with an explicit `pushurl`
(which `pushInsteadOf` doesn't rewrite), and then pushes. That needs an
agent working against its own instructions, so the guard isn't built
for it; branch protection on the target is the guard. Every value it
sets must stay valid git config: an invalid one fails every git run
that reads it, the tests an agent runs included.

- Every successful push carries the marker. That includes `git_push`,
  `git_commit_push` and `git_ship`. Implemented in `Pushed::to_json` and
  `Shipped::to_json`.
- Every tool call of every agent, local or cloud, reaches the UI through
  `AgentUi`, which hands each command to `factory::observe::record`. A
  result counts as a push only when its call started as `git_push`,
  `git_commit_push` or `git_ship`, so another tool's output that happens
  to hold a marker (a `run_command` echoing one) queues nothing.
- A cloud turn's conversation is read again when the turn ends, and its
  pushes are queued again; a stream cut off mid-turn can't lose one. The
  queue drops the repeat.
- Pushes to `main` or `master` (`PROTECTED_BRANCHES`) are refused with
  `GitToolError::ProtectedBranch`, and so are pushes to the target a
  workspace's `.aura/merge-queue.toml` names. The target only moves
  through the queue.
- **Known gap:** a raw `git push` typed into `run_command` doesn't go
  through the git tools, so it skips the queue. The prompts steer agents
  to `git_ship`.

## 4. The merge queue

Crate: `crates/exec/aura-exec-merge-queue`. The cloud runner and
batching are designed in [merge-queue-runner.md](../repos/aura-harness/docs/merge-queue-runner.md).

**Where merges land.** For a repo on GitHub, once a boxd key is set, a
cloud runner runs the queue: one boxd machine per repo builds, tests and
lands each entry, one at a time, and the user's machine lands nothing
while it is on. Merges wait while the runner starts, can't start or
can't be reached; the HOST tab's runner row and the QUEUE tab say why.
Stopping the runner (HOST tab, `/cloud stop-runner`) lands them on the
user's machine until the app restarts. `AURA_QUEUE_RUNNER=0` keeps the
queue on the user's machine, as does a repo that isn't on GitHub or a
hub without a boxd key.

| Module | Role |
|---|---|
| `entry` | `MergeEntry`, `MergeStatus` (queued, running, merged, failed), the `QueuedPush` marker |
| `state` | `QueueState`: enqueue, claim, finish, recover, expire and prune, all pure |
| `store` | Atomic JSON file, changed only under its file lock, and the one-processor lock |
| `lock` | The operating system's file locks (`flock`; no-sharing opens on Windows) |
| `checks` | Running a check in its own process group, its output in a log file |
| `config` | Target branch and checks |
| `integrate` | `GitIntegrator`, which lands one entry |
| `processor` | `MergeQueue` (queue, read, announce) and `Processor`, the lock holder that recovers and lands |

- **Ordering:** entries run in first-in, first-out order, and at most one
  runs at a time.
  - A new push of a branch that is still queued updates that entry's head
    and keeps its place.
  - The same push again (the same branch and head) is a duplicate in any
    state: queued, running, merged, failed or cancelled. Only a new head,
    or `queue_requeue` by hand, runs it again. A cloud turn re-read or
    an agent shipping an unchanged branch can't loop.
  - A branch that failed twice or more in a row since it last merged
    waits before its next entry starts: 1 minute, doubling with each
    failure more, at most 30 minutes (`state/throttle.rs`). Its entry
    keeps its place and takes its pushes; other branches pass it.
  - A branch with no commits beyond the target (its head is on the
    target already) lands as a no-op: the queue checks that before any
    PR call, closes its open PR if it has one, deletes the branch and
    marks the entry merged. It never runs `gh pr create`, which GitHub
    refuses with "No commits between".
- **One queue per repo:**
  - A repo's queue is keyed by its common git dir. Every worktree and
    clone path of the repo inside the hub therefore shares one queue and
    one processor.
  - A separate full clone (a common git dir of its own) whose `origin` is
    the same repo shares it too: a push from it goes to the queue of the
    channel project's repo it is a clone of, and a clone's QUEUE tab
    shows that queue (`factory/repos.rs` `queue_repo`, `RepoKey`). The
    `origin` is compared normalized: `github.com/<owner>/<name>` for any
    form of a GitHub URL, host and path for another host, the canonical
    path for a local one (`aura_exec_merge_queue::forge::origin_key`).
    Each queue with a cloud runner starts the runner, and each start
    hands it a fresh token that knocks out the other queue's, so two
    queues of one repo fought with `401 Unauthorized` errors until a clone
    shared its repo's queue.
  - Only a `Processor` lands entries, and one exists per repo: it holds an
    OS lock on `merge-queue.lock` for as long as it lives. The lock goes
    with its process however that ends, so nothing refreshes it and no
    other process can take it from a live processor, however long a merge
    runs.
  - Every change to the file is a read, modify and write under the lock
    on `merge-queue.state.lock`. Processes sharing a queue (two hubs on one
    repo) see each other's pushes, and a processor picks up pushes queued
    elsewhere within 15 seconds.
- **Persistence:** the queue lives at
  `<git-common-dir>/aura/merge-queue.json`.
  - The file is rewritten atomically (temp file, fsync, rename) before
    any change is announced.
  - An unreadable file is moved aside, never deleted.
- **Crash recovery:** once a processor holds the lock (never before), an
  entry left `running` goes back to `queued` in its old place. After 3
  interrupted attempts it fails.
  At startup the hub opens the queue of every channel project that has a
  queue file, so processing resumes.
- **Timeouts:**
  - each git call: 5 minutes;
  - each check: 60 minutes by default;
  - each entry in total: 3 hours. An entry cut off by that limit is checked
    first: if the target already holds its commit (the push landed just
    before the cut), it counts as merged;
  - an entry may wait for up to 24 hours after its last change (queued,
    pushed again, or put back after a crash) before it expires.
- **History:** every finished entry is kept. The queue file keeps the 100
  newest; older ones move, under the queue file's lock, to
  `<git-common-dir>/aura/merge-history.jsonl`, one JSON line each. The
  queue file records how much of that file is committed, so a crash
  between the two writes never duplicates or loses an entry. The QUEUE
  tab gets the newest 100 and `N older merges` under them; scrolling to
  that line asks for the next 100 (`UiEvent::LoadOlderMerges`), read
  backwards from the end of the history file.
- **Landing an entry** (`integrate`):
  1. Fetch the target and the entry's branch into private
     `refs/aura-queue/*` refs.
  2. Check out the entry's exact head in the queue's own worktree, which
     lives outside `.git` in a per-repo work folder under the user's cache
     folder (`~/.cache/aura/merge-queue/<repo>-<hash>/worktree` on Linux),
     with the check log beside it. The worktree is reset and cleaned each
     time; ignored build caches are kept. The worktree queues used to keep
     in `<git-common-dir>/aura/merge-worktree` is removed with `git
     worktree remove` (or deleted and pruned) the first time the new one
     is made.
  3. Fast-forward if the head is already based on the target. Otherwise
     merge it with the target: one merge commit, the target first. The
     queue merges rather than rebases, because `git_ship` already merged
     main into the branch and the agent resolved the conflicts; a rebase
     would drop that merge and replay the same conflict. A conflict fails
     the entry and names the files.
  4. Run the build, then the test, on exactly that commit. The commands
     are those of `.aura/merge-queue.toml` as the target's commit has it
     (`git show <target>:.aura/merge-queue.toml`), read per entry, so a
     push can't change the checks that gate it. Each check runs in a
     process group of its own, which a timeout kills whole; its output
     goes to `<git-common-dir>/aura/check.log`, and the failure reason
     keeps the end of it.
  5. Move the target. By default a pushed entry of a repo on github.com
     lands through its PR (see "Landing through the PR" below). Only
     with `land = "push"`, or for a repo not on GitHub, does the queue
     move the target itself:
     - With a remote: a non-forced `push <sha>:refs/heads/<target>`. If
       the target moved in the meantime, the push is rejected and the
       entry is retried from step 1, up to 3 times. A push cut off by its
       timeout counts when the remote's target holds the commit.
     - A local target: a compare-and-swap `update-ref`. If the target is
       checked out, it is moved with `merge --ff-only`, but only in a clean
       checkout; a dirty checkout fails the entry.
- **Landing through the PR** (`integrate/pull_request.rs`). This is the
  default (`land = "auto"`): every pushed entry of a repo on GitHub
  lands through its PR. `land = "pull_request"` makes it required, so an
  entry the queue has no GitHub repo for fails instead of being pushed;
  `land = "push"` opts out and merges straight into the target:
  1. The branch's tip as fetched is the head that is tested: a push made
     since the entry was queued is tested too. A tip that no longer holds
     the queued commit (a force-push) fails the entry.
  2. The queue finds the branch's open PR, or opens one titled by the
     branch's first commit, and sets the `aura/merge-queue` commit status
     to pending.
  3. It merges the branch into the latest target in its worktree as a
     merge commit (always one, the target first, even for a branch based
     on the target) and runs the checks on it, generated files resolved
     as above.
  4. Before landing, the queue reads which checks the target's branch
     protection and rulesets require, and waits only for those (check run
     names or commit status contexts) on the tested PR revision, never
     its own `aura/merge-queue` status. None required: it waits for none,
     since the queue built and tested the merge itself and the commit it
     pushes never runs GitHub's CI. A required check not reported yet is
     pending; one pending past 20 minutes fails the entry by name. A
     failed read of the protection or rulesets waits for every check
     GitHub reports instead, and the run's status says so. It allows 30
     seconds for registration even if the first read is green. Failure,
     timeout, or unreadable CI never authorizes a push. A batch needs a
     ready snapshot for every PR. To make a check gate landing, mark it
     required on the target in GitHub's branch protection or a ruleset.
     Nothing is pushed to the PR branch.
  5. With the remote target unchanged (`ls-remote`), it sets the status
     to success, reads the PR again (closed: the entry fails and the
     branch is kept; a head that moved is tested again, up to 3 times),
     and pushes exactly the tested merge commit to the target, without
     force. GitHub marks the PR merged, since its head is now on the
     target. The target is never at a commit the checks didn't run on:
     `gh pr merge` would make a new merge commit of its own on whatever
     the target is then, which nothing tested.
  6. After a confirmed merge, the branch is deleted on origin with
     `--force-with-lease` on the merged commit, so newer work on it stays.
  - On a conflict, a failed check or a refusal nothing merges: the PR
    stays open, the queue comments on it with the reason, the conflicting
    files or the output, and sets the status to failure. The entry fails
    with the same details (`MergeEntry::failure`, `MergeEntry::pr`).
  - A PR closed by hand while it is tested is abandoned: the entry fails
    and the branch is kept, so no work is lost.
  - A head that is already on the target (merged some other way) ends
    the entry as merged; the queue closes the PR, if GitHub left it open,
    with a comment, and deletes the branch with the lease.
  - GitHub refusing the queue's credentials (401/403, or `gh` not signed
    in) fails the entry with a message saying how to sign the hub in;
    waiting would not fix it. Only an unreachable GitHub holds the queue.
  - Everything `gh` writes is declared in `forge/gh.rs` and
    `docs/invariants.md`: PRs (`gh pr create`), comments, closing a PR
    that landed already, and the commit status. No branch is written
    through `gh`.
  - GitHub unreachable holds the queue
    (`QueueState::hold`): the entry goes back to its place without an
    attempt counted, nothing starts for 5 minutes, and its agent is told
    it waits through no fault of its own.
  - The forge is `GhForge` (`forge/gh.rs`): `gh` with `--repo
    owner/name`, a 60-second limit per call, and its own sign-in (or
    `GH_TOKEN`). Tests use a fake GitHub over a bare repo
    (`tests/support/forge.rs`).
  - **Branch protection.** A status alone doesn't stop someone merging
    by hand. Protect the target and require the `aura/merge-queue`
    status; see `docs/software-factory-review.md` for the command.
- **A failing test is diagnosed before anyone is blamed**
  (`integrate/diagnose.rs`, `failure.rs`). When the test check fails, the
  failing tests are read from its log (libtest's `test x ... FAILED` and
  `---- x stdout ----` blocks) and, for a `cargo test` command:
  1. the whole test command runs once more on the same merge; if it
     passes, the entry merges, and its note and a comment on its PR name
     the flaky tests;
  2. else they run on the plain target. If they fail there too, the
     target is broken: the entry goes back to its place uncharged and is
     parked until the target moves (or 2 hours pass), and the queue
     reports it (`QueueEvent::Held`, `HoldKind::TargetBroken`) with the
     tests, their output on the target, and the target's first-parent
     commits since the queue last merged (its last 5 after a restart) as
     suspects. Other entries still run, so the fix can land;
  3. else the entry broke them, and fails naming them, with their output.
  The hub sends the report once per broken tip to the coordinator of
  each channel on the repo and to the agents whose queue entries merged
  a suspect commit; a commit merged outside the queue is named as such
  with its author (`notes::broken_target_prompt`).
  An entry that fails the same tests on a tip already found broken parks
  at once, without the two reruns.
  Output that names no tests fails the entry as before.
- **Results:**
  - A failed entry goes back to the agent that pushed it as a notice. The
    notice starts a turn that names the PR, the conflicting files or the
    failing output, and tells the agent to fix it on the same branch and
    ship again (`factory/notes.rs`).
  - A merged entry adds a line to the agent's chat.
  - Every change is sent to the QUEUE tab of each channel whose project is
    in that repo (`UiCommand::SetMergeQueue`).

### Config: `.aura/merge-queue.toml` (optional, committed on the target)

```toml
target = "main"                    # branch merges land on
build = "cargo build --workspace"  # "" turns the build check off
test = "cargo test --workspace"    # "" turns the test check off
check_timeout_secs = 3600
land = "auto"                      # through the PR (default); "pull_request" requires it; "push" merges straight into the target
batch = 1                          # entries tested together: 1 (the default) = one at a time; at most 8 (this repo: 4)
```

By default each entry is built and tested on its own, merged with the
latest target, and lands only once its own checks pass; then the next
one starts. With `batch` above 1, the queue tests up to that many waiting entries as
one combined merge, lands them together at exactly the tested commit, and
narrows a failing batch down until its culprit fails on its own, so only
that entry is failed and reported. A failing batch lands nothing and
charges no entry an attempt; once its culprit is out, the entries around
it are tested together again and land, so a passing entry is never stuck
behind a failing one. Conflicts, moved branches and closed PRs cut a
batch before it is tested; a broken target or a flaky test is diagnosed
before bisection, as for one entry. This repo runs `batch = 4`
(2026-12-03): the size is read from the target at each step, so a change
takes effect once it lands, with no restart. Checks get the target commit the merge
is onto as `AURA_QUEUE_BASE`. See
[merge-queue-runner.md §7](../repos/aura-harness/docs/merge-queue-runner.md#7-batching). Hubs from
before batching reject a `batch` key, so set it only once every hub that
runs the queue is updated.

`target` is read from the file as committed on `main` (the local branch,
else `origin/main`; `aura_exec_merge_queue::resolve_target`), so an
uncommitted edit in a checkout can't move it and every worktree agrees.
A repo with no `main` reads its working tree's file. The queue, `git_ship`
(when the call names no target), the push guard, new cloud machines and
the QUEUE tab all use that one answer. The push guard refuses both it and
the target a workspace's own uncommitted file names. The other keys are
read from the target branch's commit, per entry. Without the
file, the checks are inferred from the merged tree's files:

- `Cargo.toml`: `cargo build --workspace --all-targets` and
  `cargo test --workspace`
- `package.json`: `npm run build --if-present` and `npm test --if-present`
- `go.mod`: `go build ./...` and `go test ./...`

A repo with none of these merges unchecked, and the entry's detail says so.

## 5. The QUEUE tab

The QUEUE tab sits right after INFO in the right side panel of an open
channel (`SidePanelTab::ChannelQueue`), in the terminal UI and the desktop
app, which draws the same tabs.

- The header shows the target branch and the repo.
- Then comes one block per entry, newest first:
  - the state, coloured: merged, failed, running or queued;
  - the branch and short head;
  - the agent;
  - the queued and finished times;
  - the number of attempts, when it is more than one;
  - the merged sha;
  - the detail, which for a failed entry is the reason.
- A broken target comes first, above every block, in the error colour.
- A failed merge shows its failing tests and their output (the
  assertion or snapshot diff, up to 24 lines), or the files that
  conflicted, right under its state line, before its other facts. Its
  PR's address comes after the merged sha.
- The tab is reached by clicking it, by Shift+Left/Right, or with the
  mouse wheel and keys for scrolling.

Code: `crates/ui/aura-ui-terminal/src/renderer/channel_queue.rs`, with
views in `aura_ui::events::{MergeQueueView, MergeEntryView}`.

## 6. A new cloud machine starts on the latest code

A machine starts from its project's snapshot plus the hub's HEAD, or, for
a fork, from its parent's disk. It never gets the hub's uncommitted
changes (see "Machines and the hub's uncommitted work" below). Either can be
behind GitHub, because the merge queue lands other agents' work on
`origin`'s target branch and not in the hub's checkout. So every new
agent's machine pulls the latest target (main unless the committed
config names another; the hub resolves it when it places the agent)
from GitHub on top of what it has, before the agent's first turn:

1. The agent's branch is checked out at the hub's HEAD and `origin` is set
   to the project's GitHub repository (`workspace::start_branch`). A fork instead moves its parent's
   disk to its own branch (`workspace::fork_branch`). When `origin`
   already has the agent's branch (the agent was placed before: a
   replaced machine, a retried or restarted start), the branch is checked
   out where `origin` has it instead, and step 2 merges the target onto
   that (`workspace::pull::resume_or`; the boot's `resumed` fact says so).
2. `git fetch origin <target>` runs with the machine's credentials (from
   its claim), bounded by 120 seconds. Then `origin/<target>` is merged into the
   agent's branch. That is a fast-forward when the branch has nothing of
   its own (`workspace::pull::pull_latest`).
3. Only then is the working tree marked as the base the hub takes
   patches against, so later pulls back to the hub see only the agent's
   own changes.

The pull never fails a placement and never loses work:

- **Skipped:** without `origin`, without a `main` on it, or without
  access, nothing changes.
- **Refused:** a merge that would touch uncommitted changes in the
  workspace is refused by git before it changes anything.
- **Aborted:** a merge that conflicts is aborted, so the branch is left
  as it was. The agent then merges main itself when it ships
  (`git_ship`), and the queue merges it with main anyway.

The outcome shows as the `github` fact of the machine's boot ("merged
origin/main at 1a2b3c4d", "up to date with origin/main" or "skipped: …").

### Machines and the hub's uncommitted work

Machines used to start with the hub's uncommitted changes unpacked in
their workspace. A ship commits every change it finds, so it pushed that
unfinished work too. Two things stop that now:

- **New machines start from commits only.** The hub no longer seeds a
  machine with its uncommitted files (`hub/seed.rs`), and says how many
  stayed home in the `changes` boot fact: commit them to share them.
  This is the safer of the two options, because nothing uncommitted from
  the hub ever reaches a machine, so nothing has to be told apart later.
- **Machines seeded before that never commit the seed.** Their starting
  point is the commit at `refs/aura/base`, and its diff against its
  parent is exactly the seeded files. After staging, `git_commit`,
  `git_commit_push` and `git_ship` unstage the seeded files the agent
  left as they were. A seeded file the agent changed too fails the
  commit (`SeededHubChanges`), since its edits can't be told apart from
  the hub's (`git_tool/seed.rs`).

### Restarting while cloud turns run

A turn under way means its machine is awake, so a restarted app
reconnects to it rather than waking it (`hub/reconnect.rs`):

- **Reconnect, not wake.** For each turn mark, the hub claims the node
  again, since node tokens aren't kept across restarts, and attaches to
  the turn's run. There's no wake call and no update check (#76). The
  chat and the member's row say "Reconnecting…" until it's reached.
- **Fast and in the background.** The agent on screen is reconnected
  first, then the rest, at most `RECONNECTS_AT_ONCE` (8) at a time. The
  streams that follow have no limit, and startup doesn't wait on any of
  them.
- **Retries.** A node that can't be reached is tried again after 2, 5, 15
  and 30 seconds. Then the turn is reported failed and its mark kept, as
  before, so a later pickup can still find it. A turn is still picked up
  only once (#102).
- **Sleeping machines.** A machine with a turn mark that sleeps has
  finished that turn, so it is woken to copy the reply, and its chat says
  "Waking cloud machine". One with no mark is left asleep: catch-up no
  longer wakes it. What it made is copied when it next wakes for work.

### A machine runs the hub's build before it can commit

A node reports, at claim, the build it runs (`NodeClaimed::build`, the
blake3 digest of its own executable, first 16 hex). The hub compares it
with the digest of the cloud build it gives machines (`AURA_CLOUD_BINARY`
or `<cloud home>/bin/aura`, read again only when that file changes):

- A node that lacks `git_ship` or runs another build is **outdated**,
  and is updated before a turn as below. A build installed once isn't
  installed again, even when the node, too old to report its build,
  still looks outdated after it.
- The update is tried before each turn and again right after each turn
  ends. A node too old to say what it runs counts as idle, with no turn
  mark, once the hub has seen a run there end or after 30 minutes of
  not knowing.
- **Commit tools follow what the node can do, not the exact build.** A
  node that lacks `git_ship`, or reports no build (older than #159, so
  possibly without the seeded-file guard of #76), runs its turns with
  `git_commit`, `git_commit_push`, `git_ship` and `git_start_task` off
  (`hub::COMMIT_TOOLS`), and its prompt says why. A node that reports a
  build keeps its tools even when the hub's cloud build is newer: it is
  updated when next idle. Each turn logs `cloud turn's commit tools` with
  both builds and the decision.
- A cloud build older than the hub's own executable is **rebuilt by the
  hub** (`snapshots/cloud_build.rs`) as soon as the hub starts: it runs
  `scripts/build-cloud-binary.sh` from the source tree it was built
  from, in the background, with a one-hour limit and its output in
  `<build>.build.log`. One rebuild at a time, and one try per hub
  executable, so a failing build doesn't loop. The script installs
  through a rename; the hub's next read sees the new build and updates
  machines before their next turn. Only file times are compared, so
  rebuilding the hub after pulling is what triggers it. A hub without
  its source tree only warns, and the hub's own executable is never
  rebuilt over.
- A stale cloud build is first **adopted from the merge queue runner's
  build cache** when the source tree is clean at a commit the runner
  built after its landing (`snapshots/adopt.rs`): the runner's build,
  checked by its blake3 digest and sha256, becomes the cloud build.
  New machines then fetch it from the runner in a second or two
  instead of an upload from the user's computer, and fall back to the
  upload on any miss (`fleet/build_fetch.rs`;
  [merge-queue-runner.md §3, "Cloud build cache"](../repos/aura-harness/docs/merge-queue-runner.md#cloud-build-cache)).
- A cloud build a **base build refuses** (it says it speaks an older
  node protocol, needs a newer glibc, or doesn't start on the image) is
  asked its protocol on the hub's computer first, so most refusals need
  no builder, and is remembered by its digest (`snapshots/refused.rs`):
  every start after it is refused at once until the file changes. The
  refusal also starts a rebuild, whatever the file's age, within the
  same one try per hub executable. A member whose start was refused
  that way waits, its work queued, until the app sees the file change
  (`CloudHub::cloud_binary_changed`), with no retry cap.
- Without a cloud build to compare (the machines run an installed aura),
  only the `git_ship` rule applies.

### Machines from before the merge queue

Machines made before the merge queue run an older aura. It has no
`git_ship`, its pushes carry no queue marker, and its prompt still says
to open a pull request. Three things keep them in the queue:

1. **They are updated.** A node now reports its git tools when it is
   claimed (`NodeClaimed::tools`). When a turn or session is about to
   start on a node without `git_ship`, and the machine does no work, the
   hub uploads its own cloud build, installs it once it starts on the
   machine, restarts the node and claims it again
   (`fleet/update.rs`, `hub/node_update.rs`). The node's store stays on
   disk, so the conversation survives. If the update fails, the old node
   keeps running. A turn is never cut off by it:
   - **One update at a time.** A per-agent lock serializes updates, and
     the busy check and the update's own busy count are taken under one
     lock, so no turn this hub starts can begin during the update.
   - **The node is asked.** A turn the node started itself (for mail, or
     a spawned agent) isn't counted by the hub. So before restarting,
     the hub asks the node (`GET /v1/cloud/processes`). A node too old
     to answer counts as idle only once its hub socket has reported that
     nothing runs. If the node can't be reached, there's no update.
   - **Marks outlive lost watches.** A turn's mark goes only when its run
     is known to have ended: its end was seen, the node says the run is
     gone, or the hub stopped it. When the hub stops watching for another
     reason (the machine couldn't be woken, the node stopped answering,
     the 6-hour limit passed and the stop didn't take), the turn is
     reported failed but its mark stays (`CloudHub::unsettled_run`). The
     node isn't restarted under it, and a later turn's mark replaces it.
2. **The ship prompt fits the node.** Before asking a cloud agent to
   ship, the hub checks whether its node offered `git_ship`. If not, it
   asks for `git_commit_push` and says not to open a pull request
   (`FALLBACK_SHIP_PROMPT`).
3. **Their pushes are queued anyway.** A push tool's result from an old
   node (`{"pushed": true, "branch", "commits": [...]}`) is read as a
   push of its newest commit to `origin` (`QueuedPush::from_legacy_output`),
   both live and when the turn ends, so it lands in the queue like any
   other. A push made by hand (`run_command git push`) is still not seen.

## 7. Isolation of parallel agents

- **Cloud channels:** each member has its own machine, its own clone and
  its own branch (`aura/<slug>-<code>`). Members never share a checkout,
  and the branch pin keeps each one to its own branch.
  - **Why member branches went back to main.** A member's branch name
    comes from its task title and code, so it stays the same for the
    whole task. Every placement ran the machine's branch script, which
    for a channel member did `checkout -f -B <branch> origin/<target>`.
    A second placement of the same member mid-task (a coordinator's
    `cloud_replace`, a retried failed start, a start lost to an app
    restart and begun again) therefore made the branch afresh at main's
    tip on the new machine. The pushed commits stayed on
    `origin/<branch>` but were gone from the member's checkout; unpushed
    ones went with the old machine (the replace's loss gate warns about
    those). Now the script first fetches `origin/<branch>`, and when
    `origin` has it, checks the branch out there and merges the target on
    top; a merge that conflicts is aborted and the branch stays as pushed
    (`workspace::pull::resume_or`, tested in
    `aura-engine-cloud/tests/it/resumed_branch.rs`). Only a branch
    `origin` lacks starts at the target. Local members were checked too:
    their worktree is re-added on the existing branch (no `-B`), and the
    sweep deletes only branches whose commits another ref holds, so
    nothing there moves a branch back. The merge queue, `git_ship`,
    `git_push` and `git_start_task` never reset a branch either.
- **The queue:** it works only in its own worktree and private refs. It
  never touches an agent's workspace or the user's checkout, except the
  clean fast-forward of a local target described above.
- **Local channels:** each member works in a git worktree of its own,
  `<data dir>/worktrees/<agent id>`, on its own branch
  `aura/<definition>-<id8>` (`isolation/member.rs`, set when it joins in
  `channels/join.rs`). Its subagents work in its worktree. A project
  folder below the repository's top maps to the same folder inside the
  worktree. So a member's ship commits and pushes only its own work.
  - The branch starts at what is shipped, `origin/<target>` (the target
    `.aura/merge-queue.toml` names, else `main`), never at the shared
    checkout's HEAD, which is often an older member's task branch with
    commits `origin` lacks. Without that ref it starts at the local
    target branch, and only without that at HEAD. It tracks nothing.
  - The worktree is a checkout of the channel's repository: same history,
    same `origin`, and the same common git dir, which is what the merge
    queue keys on, so `git_ship` from it lands in the channel's queue.
  - The member's `<channel>` block names the worktree as its checkout
    (`channels/prompt.rs`): its file, command and git tools run there,
    and the project folder is the user's shared checkout to leave alone.
    Without that line a member took the project folder for its own, hit
    the sandbox writing there, and took its worktree for a sandbox it
    couldn't ship from. The coordinator is told each member works in its
    own checkout, so briefs name files by their path inside the project.
  - Confined commands (`yolo`) may write the worktree's git dirs, which
    live outside it (`<repo>/.git/worktrees/<name>` and `<repo>/.git`;
    `aura-exec-tools/src/confine`), so `git add` and `git commit` from
    `run_command` work there as in a main checkout. Only a real worktree
    counts: its gitdir must point back at the `.git` file naming it.
  - Archiving a member removes its worktree if it holds no uncommitted
    work, and keeps it otherwise; startup does the same for archived
    members whose worktree is still there. The branch and its commits
    stay, and restoring the member adds the worktree back on its
    branch. The local git worker later deletes member branches no live
    member owns, but only those whose every commit another branch or
    tag holds, so no commit is lost (`local_git/sweep.rs`, see
    `repos/aura-harness/docs/local-git.md`).
  - A member folder is a worktree or nothing. A folder under
    `worktrees/` without a `.git` of its own is no checkout: git there
    walks up to whatever repository holds the data dir, which is the
    user's checkout when the app runs from it, on `main`. The app made
    such folders: viewing an archived member re-created its folder empty,
    a remove that failed halfway left one, and restoring only re-added a
    worktree whose folder was gone. Now every session open
    (`agents/worktrees.rs` `session_folder`) and every restore makes a
    member worktree without `.git` again first: an empty folder is
    removed, one with files is moved aside to `<id>.stray-<unix secs>`,
    stale registrations are pruned (`git worktree prune`), the worktree
    is added on the member's branch, and git must then find the worktree
    itself as its top. A session never opens in a member folder that
    can't be made a worktree again. Nothing creates a missing member
    folder any more.
  - A member a coordinator spawns with `task` gets its worktree when it
    joins the channel, and its first session opens only after that, in
    the worktree (`subagents/spawn.rs` `open_instance`). It used to open
    first, in the coordinator's folder, the user's checkout, and often
    worked there until the app restarted.
  - The git tools guard the user's checkout
    (`aura-exec-tools/src/git_tool/checkout.rs`). Every one of
    `git_commit`, `git_push`, `git_commit_push`, `git_ship` and
    `git_start_task` refuses a workspace without a `.git` of its own.
    For a channel agent (coordinators and subagents included) the hub
    also sets a `CheckoutGuard`: the tools refuse the repository top of
    any project folder, the user's own checkouts, and refuse to commit
    while `HEAD` is on `main`, `master` or the queue's target. Every
    refusal comes before anything is staged, and says what to do.
  - A project folder outside git, or a repository with no commit yet,
    keeps the old shared folder. There the hub still doesn't ask an
    agent to ship in a folder another member shares.
  - A member a coordinator adds with `manage_members` is not added when
    its worktree can't be made. One that joins through a `task` spawn
    shares the project folder then (logged), and the guard keeps its
    commits out of it.
  - A member that joined before worktrees existed keeps the project
    folder it was given; nothing moves it.

### Decisions (agent workspaces and one queue per repo)

The user can change these; each is the safe default chosen.

- **Strays are moved aside, never deleted.** A member folder that lost
  its `.git` but holds files goes to `<id>.stray-<unix secs>` next to it,
  with a warning, before the worktree is made again.
- **Channel agents never commit in the user's checkout.** That includes
  coordinators and members of older channels that still work in the
  project folder: they get a clear error and work from their own
  worktree. Agents outside channels, the dev loop and cloud nodes keep
  working as before; only the missing-`.git` refusal applies to them,
  and git failed there already.
- **A spawn that can't get a worktree still runs.** The `task` join path
  warns and shares the project folder, protected by the guard;
  `manage_members` refuses instead.
- **Clones are matched by `origin`.** A clone whose `origin` points at
  the user's checkout (not GitHub) gets another key and keeps its own
  queue, as before; that case starts no runner. When two clones both
  have queue files, the one opened first keeps landing and the other's
  file is left as it is.

## 8. Fewer conflicts between parallel agents

Parallel branches used to conflict in the same few places. Nearly every
merge conflicted in `CHANGELOG.md`, because each branch added its entry
at the top of `[Unreleased]`. Three things now keep that churn down.

### Changelog fragments

- A change adds its entry as its own file,
  `changelog.d/<last segment of its branch>.md`, and never edits
  `CHANGELOG.md`. No other branch writes that file, so entries can't
  conflict. The format is in [`changelog.d/README.md`](../repos/aura-harness/changelog.d/README.md).
- The fragments are put into `CHANGELOG.md` at release time, not by the
  queue: `aura changelog` shows the entries they make, newest first by
  when git added them, and `aura changelog --write` writes them under
  `## [Unreleased]` and deletes them. So what lands is always exactly
  the agent's merge, checked. Code:
  `aura-exec-merge-queue::changelog` (pure) and
  `aura-cli/src/changelog_commands.rs`.
- `git_ship` enforces it (`git_tool/fragments.rs`). After the pull it
  diffs the fetched target against `HEAD`. If the repo has
  `changelog.d/` and the branch edits `CHANGELOG.md` without deleting a
  fragment (a release), it stops before pushing with
  `ChangelogEdited`, naming the fragment to write. A repo without
  `changelog.d/` ships as before.
- `FACTORY_RULES` and the cloud agent's `<cloud_git>` note tell agents
  the same.

### The queue resolves generated files itself

When merging the target into an entry conflicts (`integrate.rs`,
`merge_commit`), `resolve::settle` looks at the conflicted files.
Generated files are matched by name at any depth:

| File | Resolution |
|---|---|
| `CHANGELOG.md` | Union of both sides (`git merge-file --union` on the three stages), so both new entries stay |
| `Cargo.lock` | The target's side, then `cargo metadata --format-version 1` in its folder brings it up to date with the merged manifests |
| `package-lock.json` | The target's side, then `npm install --package-lock-only --ignore-scripts` |
| A union file of the target | Union of both sides, as `CHANGELOG.md` |

Union files are lists every branch of a kind only adds lines to (the
Postgres stores' lists: `repos/aura-harness/docs/postgres-stores.md`).
They are the files the target's `.gitattributes` gives `merge=union`, or
that a pattern of `union = [...]` in the target's `.aura/merge-queue.toml`
names, both read from the target's commit, so a push can't mark its own
files (`union_files.rs`). `.gitattributes` also makes git union them in
agents' own merges of main, so they seldom conflict at all; prefer it.
Union keeps both versions of a line both sides changed, so the files hold
list lines only, and a broken result fails the build or tests like any
other.

- If every conflict is in one of them, they are resolved, added and
  committed with the queue's merge message, and the entry goes on to the
  checks as usual. The build and tests still run on exactly the commit
  that lands. The entry's detail says "resolved CHANGELOG.md mechanically".
- If any other file conflicts, the merge is aborted and the entry fails.
  The reason lists the real files first and says the generated ones would
  have been resolved. It goes back to the agent as before, which pulls
  main, resolves and ships again.
- A generated file that can't be resolved mechanically (deleted on one
  side, or its regenerate command fails) counts as a real conflict, and
  the reason says why.

### Overlap warnings

- When a push is queued, the hub records which files the entry changes
  (`MergeEntry::files`, from `git diff --name-only <target>...<head>`,
  `overlap::changed_files`). Generated files and the target's union files
  don't count.
- The work in flight is every queued or running entry, and every branch
  whose last entry failed and hasn't merged since: its agent is fixing
  it (`overlap::open_work`). Each local channel member's worktree on a
  branch other than the target counts too, with its committed and
  uncommitted changes. A cloud member's work counts once it is pushed.
- When the new entry shares files with any of them, both owning agents
  get a line in their chat naming the other agent, its entry or branch
  and the shared files. The line starts no turn and asks nothing: the
  queue lands one entry at a time, and an entry whose merge would
  conflict gets its own warning with the files to fix (§13). A pair is
  told once per process, so re-pushing the same overlap stays quiet.
  Code: `aura-app/src/event_loop/factory/overlap.rs`.
- The QUEUE tab lists an entry's overlaps under it ("Overlaps", one line
  per other piece of work: its entry or branch, its agent and the
  shared files).
- Nothing is blocked, and nobody needs to talk about it. Overlap
  heads-ups used to be notices that asked both agents to agree who
  lands first; on busy members they queued up as turns that only sent
  messages about landing order. A restart drops the ones an earlier
  build saved, and says how many in the agent's chat.

## 9. Commit credit: the agent and the user

Every commit aura makes credits two people: the agent that wrote it and
the user it works for. By default the agent is the **author**, as
`<CODE> (aura)` (`RUS207 (aura)`) with the GitHub App bot's noreply email
(`<bot-user-id>+<slug>[bot]@users.noreply.github.com`), so GitHub shows
the bot. The user is a **co-author**, through a `Co-authored-by:` trailer
with their GitHub noreply email (`<id>+<login>@users.noreply.github.com`).
GitHub always treats that address as verified for the account.

| Commit | Author | Co-author | Committer |
|---|---|---|---|
| `git_commit`, `git_commit_push`, `git_ship` on a cloud machine | `<CODE> (aura)`, the bot's email | the user | the bot (the machine's git config) |
| The same tools, run by a local agent | `<CODE> (aura)`, the bot's email, once the cloud hub knows the bot; otherwise git's own (the user) | the user | git's own config |
| The merge queue's merge commits | `<CODE> (aura)` of the entry's agent | the user | `aura merge queue` |

- **Where it comes from:** `aura-core-types::commit_credit` turns the
  agent's code, the bot's email, the user's GitHub account and their
  choice into a `CommitCredit` (an author and co-authors).
  `git_commit_credited` applies it with `--author` (the committer stays
  git's own) and appends the trailers. A trailer the message already
  has, in any case or spacing, isn't added again, and the author is
  never also a co-author.
- **The user's account** is read on the hub at each integrations
  refresh: `GET /user` with the GitHub token stored in the Integrations
  panel, else `gh api user`.
- **Cloud machines** never look it up, since their GitHub token is the
  App's and can't read the user. The hub puts the credit in each
  machine's claim (`GitClaim::credit`), and the node passes it to its
  git tools.
- **The setting:** GitHub's **Commit credit** in the Integrations
  panel. `agent-author` is the default; `user-author` makes the user
  the author and the agent the co-author; `no-trailer` keeps the agent
  as author with no co-author.
- **When something is missing,** nothing is made up. Without the
  user's account, commits go on as before, and the hub logs a WARN naming
  what to set: a GitHub token in the Integrations panel, or
  `gh auth login`. Without the App's bot, a local agent's commits keep
  git's own author, which is the user.
- **Not covered:** the hub's internal snapshot commits
  (`aura: hub working tree`, `aura <aura@localhost>`). They are machine
  bases and are never pushed. The queue's mechanically resolved merges
  keep the queue as author, though they carry the trailer.

### What GitHub counts

Per GitHub's contribution rules ("Why are my contributions not showing
up on my profile?"):
- A commit counts toward a user's graph when its author or a
  `Co-authored-by:` email belongs to the user. It must be in a standalone
  repository (not a fork) and on the default branch or `gh-pages`.
- A commit on a feature branch counts once that branch is merged into
  the default branch, under the commit's original date.
- A merge commit counts like any other commit on the default branch.

So with this change the user's graph counts aura's work: each agent
commit that reaches `main`, and each queue merge commit. Opening or
merging a pull request is not a commit; opening one counts as a
pull-request contribution for the account that opened it, here the App.

## 10. The queue finds PRs it never heard of

The queue used to learn about a push only from the agent's own push tool,
so two kinds of work could sit open on GitHub forever with no queue
status (see `## 9. Pushes the queue never sees` in
`docs/software-factory-review.md`):
- PRs pushed by hand with plain git or `gh` (#172, #175);
- pushes from old cloud machines whose `git_push` result names no commits
  (#164).

The hub now scans for them (`aura-exec-merge-queue::scan`, run by
`aura-app/src/event_loop/factory/scan.rs`).

- **When:** as soon as a repo's queue opens, then every 5 minutes, but
  only for a repo whose `origin` is on GitHub. Each scan is a single read,
  `gh pr list --base <target> --state open --limit 100` (`Forge::open_pulls`),
  so it stays well within GitHub's rate limits. The scan never writes
  through `gh`.
- **What it queues:** an open, non-draft PR from a branch of this
  repository (not a fork) named `aura/<slug>-<code>`, other than the
  target. Its head is queued as if its agent had shipped it, through
  `MergeQueue::enqueue`. One entry at a time and the broken-target
  parking apply as they do to any push.
- **What it leaves alone:** a PR whose head already has an entry of its
  branch, whether queued, running, merged or failed, including the newest
  1,000 finished entries archived to the history file. A failed head isn't
  retried until it moves. A head that moved is queued again, as a re-push
  is.
- **Who owns it:** the agent whose code ends the branch name, looked up
  in the registry (codes compared without case), so failure notices reach
  that agent. Each entry the scan adds gets the overlap scan a shipped
  push gets, so the QUEUE tab's "Overlaps" and the overlap notices include
  it. With no such
  agent, the PR is skipped and the hub logs a WARN. An owner is never
  guessed.
- **Visibility:** such entries carry `Origin::found_on_github`. The
  QUEUE tab shows a `Found  on GitHub` line under the entry's agent.
- **Sign-in problems:** a refused sign-in (401/403) gives the forge's
  message, which says to run `gh auth login` or store a token in the
  Integrations panel. It is logged once until a scan succeeds. An
  unreachable GitHub is logged at DEBUG. Neither holds the processor,
  which goes on with what is already queued.

## 11. What the coordinator sees

A channel's coordinator runs the channel and reports to the user, but
does none of the work: it has no files, git or `gh`. Two read-only tools
show it what the QUEUE tab and the to-do drawer show
(`aura-app/src/event_loop/coordinator_view/`):

- **`queue_status { since?, state?, limit? }`**: the merge queue of its
  channel's repo, newest first. Each entry has its id, PR, branch, owner
  code, state (`queued`, `testing`, `landed`, `failed`, `parked`), the
  times it was queued and finished, its merge commit, and why it failed
  (the reason, up to 3 failing tests, 400 characters of output). Also:
  the entries under test (`batch` when more than one), the broken main
  with its suspects, a hold such as GitHub being down, and the last 10
  landings. `limit` is 30 by default, at most 200, and `more` says how
  many were cut. With the cloud runner on it reads the hub's mirror of
  the runner's queue, like the tab.
- **`channel_tasks { limit? }`**: the channel's tasks as the drawer
  lists them (title, agent, state, plan, progress), and each member's
  factory stage (`assigned`, `planning`, `building`, `shipping` or
  `idle`) with the plan it builds and that plan's progress.

Only a coordinator's turns offer them (`COORDINATOR_TOOLS`), and each
reads the caller's own channel, found by the caller's id. They return
branch names, shas, PR addresses, task titles and cut test output, never
a token.

**Changing the queue.** The coordinator also steers it, with eight tools
offered only to it, for its own channel's queue (`coordinator_view/actions.rs`,
`coordinator_view/lease/`):

| Tool | Does | Refused when |
|---|---|---|
| `queue_requeue {id}` | a failed entry waits again, at the end | the entry isn't failed |
| `queue_cancel {id}` | a waiting entry won't run; its branch and PR stay | it is under test, or done |
| `queue_prioritize {id}` | a waiting entry runs next | it is under test, or done |
| `queue_unpark {id}` | a parked entry may run (it parks again if main still fails) | it isn't parked |
| `queue_hold {reason}` | no new run starts; one under way finishes | |
| `queue_resume` | runs start again | the queue isn't held |
| `queue_lease` | reads the landing lease: holder, renewed, expires, free from, live/stale/expired, releasable and why not, past releases (read-only, a lead's too) | |
| `queue_release_lease {reason}` | releases a stale landing lease; the waiting queue claims it at once, and the entries' owners are told | the holder renewed within 4 minutes, or the lease is free already |

Each is a `QueueAction` applied by `QueueState::act` under the queue
file's lock; each records who did it (the entry's detail, or the hold).
The entry's owner gets a notice when someone else changed its entry. To
ask an owner for a fix, the coordinator sends `send_to_agent` with the
failure from `queue_status`; no tool of its own does that.

The QUEUE tab has the same actions for the user, as links in each entry
(**Queue again** on a failed one; **Run next**, **Cancel**, and **Let it
run** when parked, on a waiting one) and under MERGES INTO (**Hold the
queue**, or **Resume the queue** with who held it and why). They go to
the same `QueueState` changes, as "the user".

With the cloud runner landing, a change to an entry goes to the runner
first (`POST /v1/queue/act`, `RunnerLink::act`). The runner finds the
entry by its branch and head, since ids differ between the two queues.
Only once it is made there is it made on the hub's queue too, so the tab
shows it before the next mirror. A runner that refuses, or can't be
reached, refuses the change: made on the hub alone it would be undone by
the next mirror or hand-back. While the hub lands (the runner off or
stopped, or the hub holding the lease), a change is made on the hub's
queue alone.

A hold and a resume are the hub's queue's to keep (`runner/link/pause.rs`).
They are saved in the hub's queue file first, then sent to the runner; a
runner out of reach doesn't refuse them. Every poll, and every hand-back
of the lease before the lease goes, makes the runner's hold match the
hub's, so a hold made while the hub landed, or a runner started on a new
machine with an empty queue file, still holds, and only `queue_resume`
ends it. `queue_status` reports it under `held` (`held by COO2: why`)
and `paused` (`by`, `reason`, `since`).

**Notices.** When an entry lands, fails or parks, the coordinators of
the channels on its repo get one line for it (`q160 landed: #226 RUS209
aura/x (merge 1a2b3c4d)`). Each `(entry, outcome)` is told once, however
often it is seen again. Lines gather for 2 minutes into one notice, so a
busy queue starts one turn, not one per merge. The queue's past at the
hub's start is not told. The notes are taken from the queue's entries
after each queue event, so they work the same when the cloud runner
lands.

## 12. A member's new task starts on a fresh conversation

When the coordinator gives a member it already has new, other work, the
member starts it on a fresh conversation, as the user's new session
does (`inbox/fresh.rs`). It doesn't carry the last task's conversation,
with its cost and its risk of mixing the two up, into the next.

- **The rule.** `assign`'s `fresh` decides. Unset, work on a subject
  other than the member's current title (its last assignment's subject,
  kept between runs) starts fresh; a follow-up on the same subject (case
  and spacing aside) carries on. A new member's first task has nothing to
  start over.
- **When.** The assignment is marked; the turn that takes it up resets
  the conversation first, so a member that is busy finishes its turn as
  it was. A queued fresh assignment stays fresh across a restart (saved
  with what the member owes).
- **What stays.** The member's memories, plans, workspace and code, and
  the old conversation itself, saved as a checkpoint it can be resumed
  from. The chat says "New task: this conversation starts fresh", the
  todos and plan view clear, and the old task's trace closes.
- **Cloud members** start a new session on their machine
  (`POST /v1/sync/session/{agent}/new`), as the user's new session does;
  if the machine doesn't, the turn carries on and says so in the log.

## 13. Superseded failures and early conflict warnings

Both fixes came from q172 (PR #238), a branch merged into main while
main moved under it:
- **First:** the entry failed at its turn on a conflict in
  `ui_events/places.rs`, which main had changed since the push.
- **Then:** the agent re-shipped and q174 merged. But the QUEUE tab
  still showed q172 as FAILED, with "Queue again", as if something
  were left to fix.

### A later merge supersedes a branch's failures

When an entry merges, every earlier failed entry of the same branch
gets `MergeEntry::superseded_by`, the id of the entry that merged
(`QueueState::finish`).
- **What stays:** the entry's own status stays `Failed`, and its reason
  and failing tests are kept as history.
- **QUEUE tab:** it shows SUPERSEDED with the shared dot's `Off`, and
  offers no "Queue again".
- **Coordinator view:** it lists the entry as `superseded`.
- **Overlap scan:** it no longer counts the entry as work in flight.
- **A later failure:** one after the merge is a new, open failure.
  `MergeEntry::is_open_failure` tells the two apart.

### The queue warns of a conflict before the entry's turn

`aura-exec-merge-queue::conflict_probe::probe` dry-runs the merge the
queue will make: `git merge-tree --write-tree` of the target's tip and
the entry's head. It needs no worktree and runs beside the processor.
For a pushed entry it fetches both into private refs, then deletes
them. aura-app (`factory/conflicts.rs`) runs it:
- **When an entry is queued:** by a ship or by the GitHub scan.
- **When an entry merges:** the target moved, so the probe runs again
  over every queued entry.

A probe that finds conflicts outside generated files (the queue
resolves `CHANGELOG.md` and lockfiles itself) sends the entry's agent a
notice with the files and the target's tip. The notice says to pull
the target, resolve and ship again.

It is only a warning:
- the entry stays queued;
- its real merge at its turn decides;
- nothing is blocked.

An entry is told once per head, target tip and file set, so the same
conflict found again stays quiet. The warning is urgent and on its
branch's topic (`merge-queue:<branch>`, §17), so an agent acts on one:
- **A newer warning** (the target moved again) takes the place of the
  one still waiting in the agent's queue.
- **The entry failing** takes its place too: the failure is the newer
  news, on the same topic.
- **A new push of the branch, or its landing or cancel,** drops what
  still waits on the topic, which is over.

## 14. The coordinator replaces a stuck cloud machine

A member whose machine's node refuses every claim ("Connection refused
(os error 111)") can't work until the machine is replaced. The user can
do it with `/cloud destroy` twice and `/cloud`; the channel's
coordinator can now do it itself (`coordinator_view/machines/`,
`cloud/replace.rs`).

- **`cloud_status { agent }`**: the member's machine, its state and any
  error, whether its shell can be reached, its free disk, whether the
  member is working, starting or moving, when it was last replaced, and
  the uncommitted files and unpushed commits on it. It changes nothing.
- **`cloud_replace { agent, reason, accept_loss? }`**: destroy the
  machine and start the member on a fresh one, in one step. It runs the
  same code as `/cloud destroy` then `/cloud` (`destroy_reported`,
  `place_reported`), so the member keeps its id, records, owed reports
  and project. The fresh machine starts clean, from what is shipped, as
  a member's first start does.

What a replace is refused for:

| Refused when | Why |
|---|---|
| the member isn't in the coordinator's own channel | scope: the caller is found by its id, never by an argument |
| it doesn't run on a cloud machine of its own, or another user's machine holds it | nothing of this app's to replace |
| it is working, starting or moving | a running turn or start isn't cut short |
| its machine was replaced less than an hour ago | rate limit, kept in memory, cleared by a restart |
| its machine holds uncommitted or unpushed work, or can't be read | unless `accept_loss: true`; the answer lists the files and commits |

The unsaved-work check reads the machine's shell over boxd's exec API
(`CloudHub::unsaved_work`): `git status --porcelain` and the commits on
no remote, within 60 s, without waking the machine or claiming its node,
so a machine whose node refuses connections is still read. A machine
that sleeps or doesn't answer counts as unread: only what the hub saved
at its last sleep is known, and the answer says so. The coordinator is
told to ask the user before it passes `accept_loss`.

Every replace shows "Machine replaced by COO2: <reason>" in the
member's chat, follows the start on its row, and posts to the channel
when it starts and when it ends. A fresh machine that fails to start
fails or holds the member as any failed member start does.

The tools are registered when the app starts: a build with them needs a
restart before coordinators get them.

## 15. The coordinator sees why a member is stuck, and acts on it

A member stopped by a plan limit used to look free to its coordinator:
its hold never reached the coordinator, `assign` said its work was
"starting now", and nothing showed why. Now a held member looks held,
the right party hears of it once, and the coordinator can read what a
member did and act on its members (`coordinator_view/troubles.rs`,
`member_log/`, `members/`, `agents/coordinated.rs`).

**Held members look held.** The `<channel>` block's member lines say
`held: sign-in`, `held: plan limit`, `held: cloud binary`,
`held: retrying`, `starting`, `stalled` or `failed` where they used to
say `free`; a working or free
member's line is as before. `get_agent_state` says `waiting on a plan
limit` with why, and `assign` to a held member says its work waits until
the limit resets, or, when its error names no reset, until a model call
works again. Another member's call working says nothing of a held
member's account, so it doesn't end a hold that names its reset; a
sign-in or a newly linked account ends any. Rows of `list_agents` and
`get_agent_state` add `update_failed`, `low_disk` and `plan_fallback`
only when they apply.

**Word of a held member, once.** A sign-in or plan-limit hold of a
member that owes work is diagnosed when it starts:

| Hold | Who hears | What it says |
|---|---|---|
| plan limit, on a cloud machine (through a cloud channel or moved there on its own), while another account of that plan has room | the coordinator, as a notice | its turn ran without that account: `retry` it; held again after a retry, `cloud_replace` it |
| plan limit otherwise | the channel, as a post | it waits; to go on sooner, link another account, or let it use zOS credits |
| sign-in, on a cloud machine | the coordinator, as a notice | its machine may hold a token from before a refresh: `refresh_sign_in` |
| sign-in, on a cloud machine, within 10 minutes of a `refresh_sign_in` | the channel, as a post | the accounts that fix found refused, which only the user's `/login` fixes |
| sign-in otherwise | the channel, as a post | it waits for the user to sign in again |

A post runs no model; the coordinator sees it as one line on its next
turn. Lines gather for 15 seconds, since a restart or an update holds
many members within seconds, and go out as soon as that is over.
Members whose lines read the same share one, and a member is told of
once until a model call of its own works or its coordinator retries it:
holds that come and go don't wake anyone again, but a hold after a
retry does.

**`member_log { member, source?, turn?, max_chars? }`** reads what a
member of the caller's channel did, without reading its work: `turns`
(default) one of its last 5 turns from its record (prompt, tool calls
and results, errors and reply, its thinking left out), `app` this app's
log lines about it, or `machine` the end of its cloud machine's node log,
read over the shell within 60 s without waking the machine or claiming
its node. What it returns is redacted and cut to 2,000 characters
(`max_chars` from 500 to 4,000), its first line and newest part kept.

**`manage_members { action, members, reason?, user_approved? }`** acts
on up to 20 members of the caller's channel at once, and answers one line
per outcome naming its members:

| Action | Does | Refused when |
|---|---|---|
| `archive` | moves a finished member to the Archive, as `/archive` does | it or its subagents work, start, move or have work queued; another user's machine holds it |
| `unarchive` | brings an archived member back, with its worktree | it isn't archived |
| `stop` | stops its turn, here or on its machine | it isn't in a turn |
| `retry` | lets its sign-in, plan-limit, retry or start hold go now; a cloud member's node first gets its plan routes again, its machine given every secret they name | it isn't held; it was retried less than 10 minutes ago |
| `fallback_zos` | at its Claude plan's limit it goes on with zOS credits; one held on that limit goes on at once | no `user_approved: true`; zOS isn't signed in |
| `fallback_off` | a plan limit stops it again | |

None of these wakes the coordinator: what it asked of a member it
archives or stops is taken back first, so nobody tells it what it did.
Others the member owed hear it was archived or stopped. Each member's
chat says what was done to it, and why when `reason` is given.

The two tools' definitions are at most 1,200 characters together. Like the
other coordinator tools they are registered when the app starts.

### Members held on a refused sign-in, fixed by the coordinator

A cloud machine never holds a plan token: boxd swaps a placeholder for
the owner's token, kept in a secret the hub sets again. A machine still
on a replaced token, a node that kept old routes, or a sign-in the
machines haven't got yet leaves members at "waiting for sign-in" while
the coordinator's own calls work. The app rechecks refused tokens and
pushes renewed ones by itself (`recover/renewal.rs`); this is the way to
make sure, at once (`recover/resync.rs`, `coordinator_view/sign_in.rs`).

**A renewed token reaches a machine while it works.** A node keeps its
connections to the provider open through boxd's proxy, so setting the
secret alone left a member mid-turn on the revoked token. Whenever a
plan secret holds another value (a refresh, a `/login`, or the 30-second
sync finding another process's refresh), the hub sends every awake
machine of the owner its routes again, at work or idle
(`hub/plan_push.rs`), on the tokens its node holds, so the turn goes on.
The node opens new connections for its next model call, and tries a
call refused with a 401 once more on a new connection before the
account counts as refused (`plan_pool/fresh.rs`).

**Held members go on a few at a time.** Due holds are let go in waves
of 3, 5 seconds apart, the longest due first, so neither boxd nor the
provider sees every member call at the same instant.

**`refresh_sign_in { reason? }`** is the coordinator's fix, and the
user's `/login` or a newly linked account runs it too:

1. Each linked plan account is asked of its provider (Claude's profile
   call); a refused token is renewed and asked again.
2. Every plan secret of the owner is set again, unchanged or not; each
   machine's secrets are read again and its routes renewed, sent at
   once to awake nodes, at work or idle, 4 at a time. A node being
   woken or updated is skipped: it gets them before its next work.
3. After 20 seconds, for boxd to serve them, the member waiting longest
   goes on first, as the canary. The others wait for one of its calls
   to work; another's call working (the coordinator's, which reads
   tokens itself) says nothing of the machines' token. Refused again,
   the canary is held as before, and after 5 minutes the others no
   longer wait on it.

It answers what each account said, how many machines were renewed, and
who goes first and how many follow. With no account working, or the
secrets not set, nobody goes on, and it names the accounts only `/login`
fixes. One fix runs at a time; a coordinator's at most once every 2
minutes after the last one a coordinator started (the user's sign-in
doesn't count).

## 16. The channel keeps going

A coordinator used to stop with work left. It waited for the user to pick
between the options a plan left open, and it started one piece at a time,
so independent todos sat behind one member's long job. Nothing woke it
while it was free. Now it decides, starts everything that can run at once,
and a sweep asks it to start the todos nobody is on
(`aura-app/src/event_loop/keep_going/`, `channels/open_todos.rs`,
`aura-exec-tools/src/todo/waits.rs`).

**It decides.** When a plan, a design or a report leaves a choice open, the
coordinator takes the option it recommends, or the safe, conventional one
when it names none, and has the next step built on it. It says the choice
in one line in the channel, so the user can change it. A member whose task
is a design, a doc or a shortlist settles its own open questions the same
way: each goes in a `Decisions` section as the option it recommends, and
its report ends with the next step to build, not a question. Nobody waits
for an approval, a pick or a go-ahead.

**Independent work runs side by side.** Every open todo that waits on
nothing starts now, each with its own member and its `todo_id`, whatever
else is running. A job in phases goes to one member, which lands each
phase before it starts the next. Two fields of `todo_write` say what a
todo waits on:

| Field | Means | Cleared by |
|---|---|---|
| `after: <id>` | it starts once todo `<id>` is closed | `""`; it waits no longer once `<id>` is closed |
| `needs_user: <what>` | only the user can move it, by doing `<what>` | `""`, closing it, or assigning it |

Work stops only for what nobody but the user can give: a credential or
sign-in nobody has, money they haven't agreed to spend, accepting lost
work, or something done on their own computer. The coordinator sets that
todo's `needs_user`, says it once, and keeps every other todo moving. The
to-do drawer shows the item as `… (needs you: <what>)`. The nudge at the
end of a turn with open todos skips the ones that wait, and says nothing
when all of them do.

**Who is on each todo.** Each coordinator turn's `<open_todos>` block marks
every open todo: `RUS232 on it` while that member owes its report for the
todo, `needs the user: …`, `after 3`, or `nobody on it`. The coordinator
doesn't end a turn with a todo marked `nobody on it`: it assigns it, sets
its `after` or `needs_user`, or closes it.

**When a todo is done.** A member's ok report closes the todo it was
handed as done. When the member pushed code for it, the proof is
`shipped` with those branches: the todo is done on the push, and landing
the code is the merge queue's own work. A landing records its merge
commit on the todo (`landed`). A real failure of the merge, not a cancel
and not one replaced by a later push of the branch, reopens it: the
coordinator's `failed` line carries `<queue_failed branch=… id=…/>`,
which sets the todo shipped with that branch back to pending, its proof
gone, for the coordinator to hand out again. A report saved before this
that names pushed branches reads as shipped. The merge shows in the
channel's to-do drawer as a row of its own, owned by MQ, after the todo
shipped with its branch, until it ends.

**The sweep.** Every minute, with the stall sweep, each channel's
coordinator is looked at. One that is in a turn, starting, moving, has work
queued, was stopped by the user, retries, or is held for a sign-in or a
plan limit is left alone. For a free one, the todos nobody is on are its
open todos that wait on nothing and that no member owes a report for:

| When | What happens |
|---|---|
| 3 sweeps in a row free, with todos nobody is on | it gets a notice listing them: start each now, side by side, and decide open choices itself |
| 3 more, nothing changed | a second notice |
| 3 more, nothing changed | the channel gets a post listing them (asking the coordinator twice didn't start them; say how they should go on, or cancel them) |
| after that | nothing, until something changes |

A change to the open todos (their text, state, `needs_user` or `after`) or
to who owes a report for them lets it be asked twice again. A sweep that
finds it working, or with nothing to start, begins the 3 again. Its todos
are read from its open session, or from the session it last saved when it
was let go of. A coordinator that last worked over a day ago is left
alone, since its channel was set aside, not stalled. `AURA_KEEP_GOING=0`
turns the sweep off.

## 17. A busy agent's queue

A busy member's queue used to fill with turns: overlap heads-ups, a
notice per merge-queue event, and replies from other members, each run
as a turn of its own in the order it arrived. A merge failure waited
behind chatter about landing order. Now what reaches a busy agent is
ordered, kept current, and folded into as few turns as fit
(`aura-app/src/event_loop/queue/`, `gather.rs`, `notices.rs`,
`inbox/parts.rs`).

**What starts a turn.** Only what the agent has to act on. A line in the
chat starts none: overlaps (§8), a landing, a cancel, and a change
someone made to its entry by hand.

**Order.** Urgent work waits ahead of the rest, in the order it came:

| Urgent | Not urgent |
|---|---|
| the user's own messages, commands and builds | replies, and requests from other members |
| the coordinator's requests | assignments (new tasks) |
| merge-queue notices: a conflict warning, a failure, a broken target | other harness notices |

The factory's next step (build, ship) goes to the very front. A queue
saved by an earlier build comes back in its own order.

**Topics.** A harness notice can name what it is about (`merge-queue:<branch>`,
`broken-target:<repo>:<target>`). A later notice on the same topic takes
the waiting one's place, keeping its place in the queue; a line on the
topic drops it (§13).

**Folding.** When a turn starts, the messages right behind the first
queued item go in with it, up to 20 messages or 24,000 characters; the
rest wait for the next turn. Only messages fold: inbox messages and
harness notices that carry on the agent's task. The user's messages,
commands, builds, assignments and the factory's own prompts start
alone, and a fold stops at one.
- **A member's fold** opens with a line saying how many messages it
  holds. When more than one sender asked something, it asks for one
  answer per sender, each starting on its own line with the sender's
  code (`RUS2: …`). Each sender then gets its own part as its reply; a
  sender whose code starts no line gets the whole answer.
- **A coordinator's fold** is the messages alone, and a message for an
  idle coordinator waits 20 seconds for others (§11).

**Mid-turn.** A harness notice for an agent whose turn is running goes
into that turn rather than the queue: its model reads it before its next
call. A cloud agent gets it the same way once its machine's `aura` takes
input mid-turn (`turn_input`, `event_loop/cloud/steer.rs`). When a cloud
turn ends, a notice its conversation doesn't show goes back to the front
of the queue. The user's own messages wait in the queue.

**Seeing the backlog.** `<members_now>` adds `N queued` to a busy
member's line, `list_agents` and `get_agent_state` give `queued`, and
`assign` to a busy member says how much waits ahead of the new task.
The coordinator gives separate work to a new member rather than one with
work queued, and nobody arranges landing order. In a chat's queued
panel, a notice reads as `notice` (it used to read as `your message`),
an urgent message or notice adds `· urgent`, and the header counts
`N notices`.

## Defaults chosen

| Question | Default |
|---|---|
| Straight into main, or GitHub PRs and GitHub's merge queue? | GitHub PRs, landed by aura's own queue (the user's choice, replacing an earlier "straight into main"): it opens or updates each branch's PR, tests it merged with main, and merges it with a normal merge commit pinned to the tested head. Not GitHub's merge queue, which needs Actions. Straight into the target (a non-forced push after green checks) stays as the opt-in `land = "push"`, and is how a repo with no GitHub remote lands. |
| One branch per what? | Per task: `git_start_task` makes `aura/<task>-<code>` off the latest target, never reused. A machine pushes only branches with its own agent's code, never another agent's or the target. |
| Is each entry gated on build and tests? | Yes. Configured or inferred build and test must pass on the exact commit that lands. A repo with nothing to check merges unchecked, and says so. |
| How many processors? | One per repo, enforced in the process and across processes, and on the repo's remote by the landing lease. |
| Where does the queue run? | On a cloud runner, one boxd machine per repo, for a repo on GitHub once a boxd key is set; merges wait for it rather than land on the user's machine, until the user stops it. `AURA_QUEUE_RUNNER=0`, or a repo off GitHub, keeps it on the user's machine. |
| Tested together or one at a time? | One at a time by default: each entry lands only once its own checks pass. `batch` in `.aura/merge-queue.toml` tests several together; this repo sets `batch = 4`, so up to four waiting entries are tested as one merge and land together, and a failing batch lands nothing and is halved until its culprit fails alone. |
| What happens on failure? | The entry is marked failed with its reason, and the reason goes to the owning agent, which is prompted to fix and re-ship. It also shows in the channel's QUEUE tab. |
| Which branches are protected? | `main` and `master`. Agents can never push them. |
| What does a new cloud machine start on? | The hub's HEAD, never its uncommitted changes, with GitHub's latest merge queue target (`main` by default) merged on top. If the merge isn't clean, it starts on the hub's commits alone and says why. |
| What does a coordinator do with a choice a plan or doc leaves open? | It takes the option recommended, or the safe, conventional one, has the next step built on it, and says the choice in one line so the user can change it. It never waits for an approval or a pick. |
| What does the channel's work stop for? | Only what nobody but the user can give: a credential or sign-in nobody has, money not agreed to, accepting lost work, or something done on the user's own computer. That todo waits (`needs_user`); every other todo keeps going, and independent ones run side by side. |

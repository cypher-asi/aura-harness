# Built-in permanent agents

AURA ships a set of permanent agents. Each is a Markdown file with YAML frontmatter, in
`crates/engine/aura-engine-registry/src/definitions/`, written once into the user's
agents folder (`<data dir>/agents/`). A user who edits or deletes one keeps their
version: a built-in is never added back or overwritten. A coordinator picks members from
these by their `description`.

## Coordinator questions

Answer from conversation first. A focused lookup uses the existing sandboxed `search_code`
(result ceiling 500) and `read_file` (bounded line range and output bytes), not a shell or
an explorer task. The coordinator sees its current project or channel workspace, not a
member's private branch. Assign broader investigation, changes and verification; `/plan`
still requests a member's plan for review. Leads retain their delegation-only role.

The local dispatcher drops host access and extra paths even at `yolo`. The same role list
sets the cloud turn's tool exclusions. Queue and checkout controls remain orchestration,
not general file editing. To activate, deploy the updated app to the local or cloud hub
and reload it. On load, an unchanged old coordinator seed upgrades automatically; reconcile
any conflicting instructions in a customized `agents/coordinator.md` by hand.

## The 3D specialists

| Agent | For | Skills |
|---|---|---|
| `3d-artist` | Modeling, UVs, texturing and baking, PBR materials | modeling-basics, uv-unwrapping, pbr-materials, texture-baking, blender-python-basics, scene-validation, asset-naming |
| `tech-artist` | Shaders and node materials, Geometry Nodes tools, LODs, pipelines and batch jobs, export to engines | geometry-nodes-python, shader-nodes-python, lod-generation, asset-pipeline, blender-python-basics, scene-validation, asset-naming, export-to-unreal |
| `rigger` | Armatures, skin weights, IK/FK and controls, shape keys, rig and animation export | armature-basics, skin-weights, ik-fk-controls, shape-keys, rig-export-unreal, blender-python-basics, scene-validation |
| `unreal-dev` | C++ and editor Python in Unreal, asset import, materials, packaging | ue-python-editor, ue-cpp-module, ue-asset-import, ue-materials, ue-packaging, asset-naming |
| `render` | Lighting and cameras, Cycles, EEVEE and Unreal rendering, color management, batch and GPU renders | blender-render-settings, color-management, lighting-and-cameras, batch-renders, unreal-rendering, blender-python-basics |

The coordinator's rules route 3D work to them, and split a job that spans several.

### Versions and testing

- The Blender skills target **Blender 4.2 LTS and later**. Every script under their
  `references/` runs headless; `scripts/test_blender_skills.sh` runs them all against a
  Blender binary. They pass on 4.2.9 LTS and 4.5.9 LTS on Linux (Cycles on the CPU).
  Not tested: GPU rendering, and EEVEE rendering, which needs a GPU or an OpenGL/EGL
  context even with `-b`.
- The Unreal skills target **UE 5.4 and later** and are **untested**: they were written
  against the UE 5.4 documentation without an engine to run them. Their scripts are only
  checked to parse. Each one says so, and `unreal-dev` is told to check API names against
  the project's engine version.
- GPU renders on RunPod use the project's RunPod integration and stay within its spending
  limits (`docs/integrations.md`).

## Leads

A coordinator follows at most a few dozen members well: each one is a line of its turn's
`<members_now>` and a report in its inbox. `lead` lets a channel grow past that. The
coordinator `assign`s a large part of the work (a crate, a module, a feature area, named by
its paths) to a new member started from `lead`, and the lead runs that part with members of
its own, as a coordinator does: with `assign`, its own todos and `<open_todos>`, and its
own `<members_now>`.

- **Who answers to whom.** A member's row in the channel names the agent that started it
  (`parent`). A member started by a lead answers to the lead, any other to the coordinator
  (`channels::Teams`). Its reports, its holds and stuck commands go to that boss, its
  `<channel>` block names the boss as its coordinator, and it reaches only the boss and the
  members beside it. A coordinator or a lead assigns to, and reaches, only the members it
  runs, so neither can hand work to the other's.
- **What the coordinator sees.** One line per member it runs. A lead's line says how many
  work under it and how many of them are working (`LEA1 (lead): working on "Backend",
  leads 24 member(s), 9 working`), so a channel of a thousand members still takes a
  coordinator a few dozen lines.
- **What a lead can do.** The coordinator's tools for its own members (`LEAD_TOOLS`), and
  reads of the channel's merge queue and tasks; the queue's entries and the user's checkout
  stay with the coordinator. A lead runs on the hub, with no checkout of its own, whatever
  the channel's placement, since it only runs members. It is never offered to `task`, and
  can't be started on its own.
- **How a lead reports.** Its first turn's last words answer the assignment, so it says
  there what it started. Once its whole part has landed it sends the coordinator one report
  with `send_to_agent`, rather than relaying each member's.

The coordinator's rules have it split work of more than about eight independent pieces
into leads, each running up to about thirty members.

### Todos that name their paths

A todo can list the files or folders it changes (`paths` in `todo_write`; a trailing `/**`
or a glob stands for its folder). A todo whose paths overlap those of a todo in progress
waits for it: it isn't startable, and `<open_todos>` marks it `waits: <id> changes the same
paths` instead of `nobody on it`, so the coordinator doesn't start two members on the same
files and leave the merge queue a conflict. The coordinator's and leads' rules ask for
`paths` on every todo.

A member splits its own todo list the same way, across subagents. A `task` call takes the
`paths` it lists, or else those of the todo its `todo_id` names, and subagents that edit
files run side by side when their paths share no file; one without paths has the workspace to
itself. This holds for members on cloud machines too, though there a `task` claims only the
`paths` it lists, not its todo's. The member's `<channel>` block tells it to send such pieces
out in one response with narrow checks, and to keep the piece that sets a shared type, the
full checks and `git_ship` for itself.

A member's TO-DO drawer marks the pending items that could start now `Ready to start` when
its list orders its items (one names what it comes after, or its paths): nothing it comes
after is open and nothing in progress changes its paths, so it could run beside the work
under way.

## What members post in the channel

A channel's main chat is its coordinator's chat. Members post there too, under their own
name and code, through the same post rows as the user's messages, so the user sees what
happened without the coordinator relaying it. The rule keeps that chat short
(`crates/surface/aura-app/src/event_loop/channels/surface/`):

- **Posted:** a task's result when it is done (one or two plain sentences), a blocker, a
  decision, something only the user can do, a finding that changes the plan or was
  unexpected, and the member's work landing in or failing the merge queue.
- **Not posted:** progress steps, tool output, logs, routine "starting" or "still working"
  status, and the back-and-forth between a member and its coordinator.
- **Style:** short and plain, like a teammate in Slack; at most one post per event, and never
  the same news twice.

Who posts what:

- **A task's result** is posted by the harness. When a member's turn answers an assignment,
  the opening one or two sentences of its report (headings, list markers and emphasis
  dropped, at most 300 characters) go to the channel under its name. The rest of the report
  goes only to its coordinator, whose reply opens with the exact text posted
  (`Posted in the channel under RUS385: "..." Don't repeat it there.`).
- **A merge outcome** is posted by the harness: `Landed in main: aura/x-rus385 (#12).`, or
  `Didn't land in main: aura/x-rus385 (#12): <first line of why>.`
- **A blocker, decision, needs-user item or finding** is posted by the member itself with
  `post_to_channel {kind, text}`, mid-task. `kind` is one of `blocker`, `decision`,
  `needs_user` or `finding`, so progress isn't an option. A cloud member calls it through its
  hub, as it calls the app's integrations.

The coordinator's rules tell it never to repeat what a member posted. It adds only what no
member said (choices it made across members, overall status, what only the user can do).

### Decisions

These are the choices made for this rule. Each can be changed.

- **Where it is enforced:** in both places. Members and the coordinator are told the rule in
  their `<channel>` blocks, and every member post goes through a filter in the harness
  (`surface::screen`). The filter refuses empty text, more than 300 characters, more than
  two sentences, code fences or more than two lines, an opener that reads as progress or
  status ("starting", "still working", "let me", "checking", "status:", ...), and a repeat of
  one of the member's last 32 posts. Each refusal tells the member why.
- **Which replies count as results:** only a finished reply to an **assignment**. Replies to
  plain requests between agents are never posted, and neither is a report whose opening
  breaks the rule (it reaches the coordinator as before).
- **Stopped or failed work** is not posted as a result: the held-member notes already tell
  the channel.
- **Merge outcomes:** landings and real failures only. Cancelled entries (a person did it)
  and entries a later push superseded are not posted. The line names the branch and the PR.
- **Leads are excluded:** a lead's words go to its boss. The members under a lead post like
  any other member.
- **`post_to_channel` changes no file**, so it is allowed in plan mode (its mode class is
  Invoke): a member planning its task can post a finding.
- **The coordinator's reply opens with the posted text**, so it knows exactly what the
  channel already has. Its channel activity digest lists member posts too.

## Members held on a plan limit

When a member's turn stops on a plan or credit limit that only the user can lift, the user
and the coordinator hear about it at once, once per account and limit window
(`coordinator_view/plan_holds.rs`). A limit only the user can lift means every linked account
of the plan is spent, or the member runs on this computer. A cloud member whose plan has
another account with room is the coordinator's to retry, and it still hears of that through
the held-member notice (`coordinator_view/troubles.rs`).

- **When it fires:** the first member a limit stops opens a hold for its channel, the account
  its error names and the limit's window (`weekly`, `5-hour`). At that moment the channel
  gets a post, and the coordinator gets a harness notice that steers into its running turn
  or waits for its next one. Nothing waits for a gather window.
- **What it says:** the account, the window, the members held, and those only stopped (they
  owed no report), when the limit resets, and the options: link another account of the plan,
  allow zOS credits for them, or wait.
- **Later members** the same limit stops join the open hold. No new post or notice goes out.
- **When it clears:** a hold whose error names a reset lasts until that reset, which the
  once-a-minute recovery tick checks. A hold naming no reset (a credit limit) clears once a
  model call of one of its members works. Clearing drops the coordinator's notice if it is
  still queued (the notices share a topic) and leaves a line in the coordinator's chat. The
  next limit on that account is a new alert.

### Decisions

- **Why it was late before:** these holds went only to a channel post gathered for 15 seconds
  per member, and the coordinator got nothing, by design ("trouble it can't fix wakes no
  model"). A member that owed no report was never reported at all: the first word came when
  later work sent to it hit the same limit, under an unrelated coordinator turn.
- **Members owing nothing count:** they aren't held (nothing waits on them), but they open or
  join the alert as "stopped", since the account is spent either way.
- **Signing in or linking an account doesn't clear a hold.** A member held again on the same
  account in the same window isn't news. Only the reset clears it.
- **The post is the coordinator's,** as the other harness posts are. Channel posts have no
  system author.
- **No channel post when the limit resets.** The held members carry on by themselves, and
  their rows show it.

## Long tasks

A member works a long or multi-part task through to the end in one turn. It is never told to
stop because its "budget" is low.

- **What the budget was.** A member once stopped halfway through a multi-batch task with
  "my budget is almost gone, so I'm stopping here". That budget was the agent loop's
  iteration cap, not context and not money: at most 300 model calls per turn
  (`aura_core_types::MAX_TURNS`). Members on the user's computer already ran without it
  (`LongRunSettings::apply`). Cloud members did not: the hub never sent `max_turns`, so the
  node kept 300. At 60% of it, `budget::check_budget_warning` told the model to "wrap up
  immediately ... and stop".
- **Cloud turns have no step limit.** The hub's `chat_request` sends `max_turns: u32::MAX`.
  The node then lifts the per-turn cap and both per-task caps (`Session::agent_loop_config`).
  Other node clients keep the 300 default.
- **Context is compacted, not a reason to stop.** Before each model call the loop compacts
  history once it passes `AURA_COMPACTION_TRIGGER` (default 70% of the model's window),
  summarizing older history when the window is nearly full (`compact_if_needed`,
  `aura-context-compaction`). The member's `<channel>` block says so and tells it never to
  stop or hand work back because context, tokens or budget seem low (`MEMBER_KEEP_GOING`).
- **No notice says stop.** Agents that keep a cap, such as `task` subagents with a
  `SubagentBudget`, still get warnings at 30%, 40% (no writes yet) and 60%. Each names the
  limit as a cap on model calls, says context is not the limit, and asks the agent to
  finish the change in hand. The hard stop at the cap is unchanged.
- **Spend limits stay.** The per-turn cost cap `AURA_TUI_MAX_TURN_COST_USD` (off by default)
  and a loop's `credit_budget` still stop a turn, and their stop messages name the limit. A
  member stopped by one reports it by name.
- **What still bounds a member's turn:** the hub's 6-hour turn timeout, the stall and
  no-progress guards, cancellation, and the cost cap when it is set.

Tests: `agent_loop/tests/long_turn.rs` in `aura-agent` (a member turn crosses the trigger,
is compacted and finishes; 320 calls with no budget notice), the node's
`unlimited_max_turns_lifts_every_step_limit`, and the hub's
`a_cloud_turn_asks_its_node_for_no_step_limit`.

## Built-in skills

The skills the built-in agents use live in `crates/engine/aura-engine-registry/skills/`,
one folder per skill (`SKILL.md` and `references/`). They are compiled in, through a table
generated by `scripts/gen_bundled_skills.py`, and written to `<data dir>/skills-bundled/`
at start-up. The hub's skill loader reads that folder as its bundled directory, which has
the lowest precedence. To change a built-in skill for yourself, put a skill with the same
name in `~/.aura/skills/` or the workspace's `skills/`; the folder in the data directory
belongs to the runtime and is rewritten each start.

An agent's prompt lists only its skills' names and descriptions. It loads a skill in full,
or one of its reference files, with `load_skill` when the task needs it. About 1,000 to
1,150 tokens of skill index per 3D agent, instead of 4,000 to 4,750 for every skill in full.

After adding, removing or renaming a file under `skills/`, run
`python3 scripts/gen_bundled_skills.py`. The registry's tests fail while the table and the
folder disagree.

## Coordinators stay on

A channel's coordinator stays on until the user puts it away: it takes its members'
reports, the merge queue's notices and the harness's asks whenever they come, and comes
back on its own after a restart (`event_loop/inbox/always_on.rs`).

What could stop a coordinator without the user asking, and what each does now:

| Mechanism | Setting and default | Coordinator |
|---|---|---|
| The user's Stop (Esc, the Stop button, the phone's stop) marks the agent stopped. For members that stop lasts until the user writes to it or it gets a new assignment: mail for it is dropped and the stop is saved across restarts. | `AURA_COORDINATOR_ALWAYS_ON`, on | Was the cause: a coordinator gets no assignments, so one Stop left it deaf to every report until the user typed to it. Now a Stop ends what it runs (turn, commands, queue) and no more. Mail that comes while the stopped turn winds down waits in its queue and runs after. |
| A stop saved by an earlier build | same | A coordinator is never restored as stopped. |
| Archive when done (`agents/finished.rs`) | always | Never: agents that run members are left out. |
| Idle sessions let go of past `IDLE_SESSIONS_KEPT` (16) | always | Memory only: the session reopens from its checkpoint with the next message. |
| Keep-going sweep (`AURA_KEEP_GOING`, on; leaves a coordinator idle for 24 hours alone) | on | Only stops nudging it; never stops it. |
| Stall sweep and recovery holds | always | Hold or fail one turn; the next message starts another. |
| App quit and restart | always | A coordinator lives in the app. A turn the quit cut short resumes, saved queues start again, and cloud members' mail is sent again. |
| A coordinator moved to a cloud machine sleeping | `AURA_CLOUD_IDLE_HIBERNATE_SECS` 300, `AURA_CLOUD_IDLE_STANDBY_SECS` 0, boxd's 30-minute backstop | The machine hibernates and wakes for the next message. |
| The node letting go of a chat run with no client (`CHAT_RUN_IDLE_RETENTION`, 300 s) | always | The next turn opens a new run. |

### Decisions

- **Stop on a coordinator stops its work, not the coordinator.** Archiving it, or archiving
  its channel, puts it away for good. Members keep the lasting stop, since their mail comes
  from the coordinator, which can take it back.
- **A setting, on by default.** `AURA_COORDINATOR_ALWAYS_ON=0` (or `off`, `false`, `no`)
  gives coordinators the lasting stop again. It is read when the app starts. There is no
  per-channel setting: no channel needs a coordinator that ignores its members.
- **Cloud coordinators keep sleeping when idle.** An awake machine bills compute while it
  waits; a hibernated one bills disk only and wakes in about 100 ms for the next message, so
  the user sees the same coordinator for less. Always-on adds no cost.
- **Nothing else changed.** The other mechanisms above already leave a coordinator able to
  take its next message.

Tests: `event_loop/tests/always_on_coordinators.rs` (a coordinator stopped while idle, mid
turn here and on its machine still gets its member's report; one saved as stopped comes back
after a restart; a member's stop lasts; with the setting off the stop lasts and drops mail;
`/archive` still archives a coordinator).

## Later

- A Blender MCP server (a live Blender session the agent drives through tool calls) would
  let these agents see the viewport and work interactively instead of through headless
  scripts. Not added yet.

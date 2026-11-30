---
name: Descriptive subagent titles
overview: Let `task` calls carry a short description that becomes the subagent's title, for local and cloud spawns. When there is none, build the title from the first meaningful sentence of the brief, skipping boilerplate.
todos:
- id: request-field
  content: Add `description` to both task schemas, TaskInput and SubagentDispatchRequest
  status: pending
- id: identity-row
  content: Carry description through ChildAgentSpec, the identity row, SpawnedAs and the engine ChildPlan
  status: pending
- id: use-it
  content: Use the description in name_subtask and adopt_machine_spawns
  status: pending
- id: fallback
  content: Rewrite fallback_subtitle to skip boilerplate; tune the title model prompt
  status: pending
- id: tests
  content: Tests for choice, fallback, truncation, identity round-trip and cloud adoption
  status: pending
- id: ship
  content: fmt, clippy, tests; push branch and open PR
  status: pending
---

# Descriptive subagent titles

Let `task` calls carry a short description that becomes the subagent's title, for local and cloud spawns. When there is none, build the title from the first meaningful sentence of the brief, skipping boilerplate.

## Todos

- [ ] Add `description` to both task schemas, TaskInput and SubagentDispatchRequest
- [ ] Carry description through ChildAgentSpec, the identity row, SpawnedAs and the engine ChildPlan
- [ ] Use the description in name_subtask and adopt_machine_spawns
- [ ] Rewrite fallback_subtitle to skip boilerplate; tune the title model prompt
- [ ] Tests for choice, fallback, truncation, identity round-trip and cloud adoption
- [ ] fmt, clippy, tests; push branch and open PR

<!-- end of generated header: edit below -->

## Where titles come from today

A subagent row reads `<code>: <subtitle>`. The subtitle has two sources:

- **Local spawns.** `AgentHub::name_subtask` in `aura-app/src/event_loop/subagents/lists.rs` asks the title model (`SUBTASK_TITLE_SYSTEM_PROMPT`) to label the prompt. When that call fails, it falls back to `fallback_subtitle`.
- **Cloud spawns.** These are listed by `cloud/spawns.rs::adopt_machine_spawns` (from `6a62e194`). The subtitle is always `fallback_subtitle(first_prompt)`, which takes the first line of the brief and drops one filler verb. Briefs usually open with "In the Rust workspace at /workspace, ..." or "You are working in ...", so every row reads "In the Rust workspace". RUS197's rows come from this path.

Neither `task` tool has a field for naming the work. One is the permanent-agent tool in `aura-app/.../subagents/task_tool.rs`. The other is the bundled-kind tool in `aura-exec-tools/src/agents/task.rs`, which cloud machines run.

## Phase 1: Carry an explicit description

- Add an optional `description` ("A few words naming what the subagent works on, shown as its title in the agents list, such as `Merge queue store tests`") to both `task` schemas, and to `TaskInput`.
- Add `description: Option<String>` (serde default, skipped when none) to `SubagentDispatchRequest` in `aura-core-types`. Set it in `TaskTool::build_request` and in aura-app's own parse of `task` arguments. Other constructors pass `None`.
- **Local:** `name_subtask` uses the description when it is present, cleaned with `sanitize` to `MAX_SUBTITLE_CHARS`, and skips the model call. The INBOX subject still comes from the model.
- **Cloud:** the machine's engine host has to record the description where the hub can read it. Add `description: Option<String>` to `ChildAgentSpec` (`aura-exec-traits`) and to the identity row `ChildIdentityPayload` (`aura-agent-kernel/src/spawn_hook.rs`), both serde-default, so old records still parse. `SpawnedAs` reads it back. The engine's `ChildPlan` takes it from the request. `adopt_machine_spawns` then prefers `spawned.description` and falls back to the brief.

## Phase 2: A better fallback

`fallback_subtitle` will pick the first meaningful sentence instead of the first line:

- It splits the brief into lines and then sentences, and strips markdown markers (`#`, `-`, `*`, numbering, bold).
- It strips a label such as `Task:` or `Goal:`, and skips bare section words ("Context", "Background", "Task").
- It skips boilerplate sentences that open with "You are", "You're", "Your job", "Work only", "Do not", "Note", "Context", "Repo rules" and similar.
- A leading location clause ("In the Rust workspace at /workspace, find ...") is cut at its comma. A sentence that is only a location is skipped.
- The existing filler-verb and article drop, the word-boundary cut and the dangling-word trim then apply. The fallback limit rises from 24 to the 28 characters a model title gets.

The title model's system prompt also gets the mail prompt's line about ignoring workspace paths and "You are working ..." boilerplate.

## Truncation

Titles stay cut at a word boundary to `MAX_SUBTITLE_CHARS` with dangling words trimmed, whatever their source. The terminal row keeps cutting with an ellipsis after the code, so the code prefix always shows.

## Tests

- **`titles/tests.rs`:** the fallback on the real cases ("In the Rust workspace ...", "You are working ...", labeled and markdown briefs, all-boilerplate input), and truncation of long descriptions and briefs.
- **`cloud/spawns_tests.rs`:** an adopted spawn whose identity row carries a description is titled with it, and one without is titled from its brief.
- **Local:** a `task` with a description names the subtask without a model call.
- **Kernel:** `spawned_as` round-trips the description and reads old rows without it.
- **`aura-exec-tools`:** the schema offers `description` and `build_request` carries it.

## What could go wrong

Cloud machines only write the description once they run this code. #56 makes them pull main before an agent starts. Existing rows keep their titles; renaming them isn't cheap, because the hub can't tell an old fallback title from a chosen one.

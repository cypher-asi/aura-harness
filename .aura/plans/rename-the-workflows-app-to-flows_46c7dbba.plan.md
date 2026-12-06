---
name: Rename the Workflows app to Flows
overview: Change every user-visible "Workflow(s)" string in the terminal UI and the desktop app (which draws the terminal crate's labels) to "Flow(s)". Leave all internal modules, types, files, IDs and stored keys alone, then bring the text and pixel goldens up to date.
created_at: 2026-12-06T03:14:38Z
author: c5f2aa75d2f9af7ce803e56b7f58c8ca1cbebaa1a9a58a982cb8d9af15ab3c1f
model: claude/claude-opus-5-5
machine: aura-rus556-c5f2
todos:
- id: branch
  content: Start the task branch with git_start_task
  status: pending
- id: terminal-strings
  content: Rename visible Workflow strings in aura-ui-terminal and record the decision in agents_tab.rs
  status: pending
- id: backend-strings
  content: Rename UI-bound messages in aura-app, aura-core-workflows validate.rs and aura-engine-workflows run.rs
  status: pending
- id: styleguide
  content: Update STYLEGUIDE.md's user-facing WORKFLOWS/WFL mentions
  status: pending
- id: tests
  content: Update test assertions quoting old text in aura-ui-terminal and aura-desktop
  status: pending
- id: goldens
  content: Re-record only failing text goldens (AURA_UPDATE_GOLDENS) and desktop PNGs (AURA_DESKTOP_BLESS), review diffs
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, tests and file-size check on touched crates
  status: pending
- id: ship
  content: Write changelog.d entry and git_ship
  status: pending
---

# Rename the Workflows app to Flows

Change every user-visible "Workflow(s)" string in the terminal UI and the desktop app (which draws the terminal crate's labels) to "Flow(s)". Leave all internal modules, types, files, IDs and stored keys alone, then bring the text and pixel goldens up to date.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Rename visible Workflow strings in aura-ui-terminal and record the decision in agents_tab.rs
- [ ] Rename UI-bound messages in aura-app, aura-core-workflows validate.rs and aura-engine-workflows run.rs
- [ ] Update STYLEGUIDE.md's user-facing WORKFLOWS/WFL mentions
- [ ] Update test assertions quoting old text in aura-ui-terminal and aura-desktop
- [ ] Re-record only failing text goldens (AURA_UPDATE_GOLDENS) and desktop PNGs (AURA_DESKTOP_BLESS), review diffs
- [ ] Run fmt, clippy -D warnings, tests and file-size check on touched crates
- [ ] Write changelog.d entry and git_ship

<!-- end of generated header: edit below -->

## Where the name comes from today

The desktop app (`crates/surface/aura-desktop`) has no Workflows strings of its own. Its agents bar, list placeholders and canvas text all come from `aura-ui-terminal`, through `AgentsTab::label()` and `short_label()` and the app's message functions. The dock only holds Home, Profile and Settings, so it has no Workflows entry to rename. Every visible string therefore lives in `crates/ui/aura-ui-terminal`, plus a few messages that `aura-app` and the workflow core send up to the UI.

**Decision:** this rename only changes what the user sees. Modules, types, enum variants such as `AgentsTab::Workflows`, file names (including everything under `canvas/workflow/`, where RUS549's drag change is in the merge queue), golden file names, store column families, table names, `wf-` IDs and env vars all keep the workflow name, so existing data still loads. The module doc of `agents_tab.rs` and the commit message will say this.

## Strings to change in aura-ui-terminal

- In `src/app/apps/agents_tab.rs`, the tab label `"WORKFLOWS"` becomes `"FLOWS"` and the short label `"WFL"` becomes `"FLW"`. Add the decision paragraph to the module doc and fix the variant's doc comment.
- In `src/app/apps/empty.rs`:
  - the placeholder becomes "A flow has no chat; / runs a command";
  - the empty-list text becomes "No flows yet. Make one with the + in the search row on the left.";
  - the pick prompt becomes "Pick a flow on the left to open it.";
  - `app_pick` returns "a flow";
  - the send refusal becomes "A flow has no chat".
- In `src/app/apps/workflows/mod.rs`, the notice "Workflow created" becomes "Flow created".
- In `src/app/form_modal/named.rs`, the dialog title "NEW WORKFLOW" becomes "NEW FLOW".
- In `src/app/list_search/mod.rs`, "Search workflows" becomes "Search flows".
- In `src/app/workflow/core_sync.rs`, the deleted notice becomes "This flow was deleted: your edits are not saved".
- In `src/renderer/agents/workflows.rs`, the empty list text becomes "No flows yet.".
- In `src/renderer/workflow_panel/history.rs`, the history text becomes "No runs yet. Each run of this flow is listed here, newest first; pick one to see how it went.".
- In `STYLEGUIDE.md`, the user-facing name is updated: `WORKFLOWS` becomes `FLOWS`, `WFL` becomes `FLW` in the bar diagram, and the prose mentions of the app follow. Module and type names stay as they are.

## Messages from below the UI

These strings reach the screen too: as refusals on the canvas, as notices, or as problem marks. Only their text changes.

- In `crates/surface/aura-app/src/event_loop/workflows/requests.rs`:
  - "Workflows need the agent database…" becomes "Flows need…";
  - "No workflow {id}" becomes "No flow {id}";
  - "A workflow needs a name" becomes "A flow needs a name" (it appears twice).
- In `crates/surface/aura-app/src/event_loop/workflows/runs.rs`, the notice shown to a node's agent, `"Workflow {}: {}"`, becomes `"Flow {}: {}"`.
- In `crates/core/aura-core-workflows/src/validate.rs`, the `GraphError` messages the canvas marks become "the flow has no ignition", "the flow has more than one ignition", "the flow has no agent node" and "…; flows are sequences for now".
- In `crates/engine/aura-engine-workflows/src/run.rs`, "the workflow can't run: …" becomes "the flow can't run: …".

Some strings are left alone on purpose. Tracing logs, the webhook HTTP responses for external callers in `webhooks.rs`, the store's `SaveError` texts (the UI gets a structured `SaveRejection`), the `AURA_GITHUB_APP_WORKFLOWS` env var (which is about GitHub Actions workflows), and test fixture data such as "Workflows app polish" all keep their wording.

## Tests and goldens

- Update the assertions that quote the old text:
  - in aura-ui-terminal: `apps/workflows/tests.rs`, `workflow/sync_tests.rs` (only where it quotes UI text, not the fake server message), `list_search/tests/mod.rs`, `tests/channel_groups.rs`, `tests/chat_switching_and_channels_tab.rs`, `renderer/tests/agents_tabs_only.rs`, `left_panel_design.rs`, `archive_icon.rs`, `bench_icon.rs`, `side_slide.rs` and `workflows_panel.rs`;
  - in aura-desktop: `shell/snapshot/agents_tabs.rs` and any chrome test that finds the label.
- The cell goldens under `aura-ui-terminal/src/app/tests/golden/` contain the agents bar and the changed texts. Run `cargo test -p aura-ui-terminal`, collect the tests that fail on golden diffs, and rerun only those with `AURA_UPDATE_GOLDENS=1 cargo test -p aura-ui-terminal -- --exact <names>`. This rewrites just their files. Then check `git diff --stat` and spot-check that each diff is only the rename and the bar's re-layout.
- Do the same for the desktop PNG goldens (`aura-desktop/src/golden/*.png`, for example `items-workflows*.png`). Run `cargo test -p aura-desktop`, then rerun only the failing golden tests with `AURA_DESKTOP_BLESS=1`.

## Checks and shipping

- Run `cargo fmt --all`.
- Run `cargo clippy -p aura-ui-terminal -p aura-desktop -p aura-app -p aura-core-workflows -p aura-engine-workflows --all-targets -- -D warnings` from `repos/aura-harness`.
- Run `cargo test` for each of those crates.
- Run `bash scripts/check_file_size.sh`.
- Add `repos/aura-harness/changelog.d/rename-workflows-app-to-flows-rus556.md` describing the user-facing rename and the decision to keep internal names.
- Ship with `git_ship`. The commit message records the decision.

## What could go wrong

The shorter label changes how the agents bar lays out at some widths, so goldens that only showed WORKFLOWS shift their columns. That is expected, but each regenerated golden should be read to be sure nothing else moved. Blessing the whole crate at once could rewrite goldens that differ only in ignored blank-cell colours, which is why only the failing tests are re-recorded.

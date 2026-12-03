---
name: Render Network R2 and R4 without a live key
overview: Build Render Network's transfers (R2) and its tools for cloud agents (R4) on the existing RenderApi seam, tested against an extended fake and a local HTTP stand-in. A missing key fails at once with "Render API key not set". R2 lands through the merge queue before R4 starts.
created_at: 2026-12-03T06:43:45Z
author: db43af7244fabb4fd94ba5775f98348cc63e6e7110f919908c9d590585412bbd
model: claude/claude-opus-5-5
machine: aura-rus275-db43
todos:
- id: r2-seam
  content: Add StartUpload/FinishUpload/JobOutputs to RenderApi, transfer/plan.rs types, UnpublishedApi
  status: pending
- id: r2-engine
  content: 'Build transfer/ module: limits, paths, archive (ZIP reader), mover, disk, run, Transfers table'
  status: pending
- id: r2-tools
  content: Add upload_scene, download_outputs, transfer_status tools and RenderSession fields
  status: pending
- id: r2-context
  content: Workspace root and from_cloud in IntegrationContext; Registry::call_at; IntegrationTool passes sandbox root
  status: pending
- id: r2-adapter
  content: 'Adapter: config split, transfer settings, BuiltinOptions transfers, ''Render API key not set'' status and hint'
  status: pending
- id: r2-app
  content: 'aura-app: own Transfers, set_transfer_notices, Notice notifier wired at event-loop start'
  status: pending
- id: r2-fake-tests
  content: Extend FakeRender (fake/ dir, job progression, outputs), MemoryMover, test HTTP server; flow and error tests
  status: pending
- id: r2-docs
  content: Update render-network-and-vault.md (R2 as built, untested-live list), integrations.md, batch-renders skill, changelog
  status: pending
- id: r2-ship
  content: fmt, clippy -D warnings, file-size, tests, hakari; git_ship R2
  status: pending
- id: r4-start
  content: git_start_task for R4 (from R2 branch if not merged)
  status: pending
- id: r4-protocol
  content: NodeTransfer on ToolSpec and HubTool; map in cloud_tools.rs; update literals
  status: pending
- id: r4-hub
  content: Render manifest OnHub; hub-side plan/finish node steps and older-node refusal
  status: pending
- id: r4-node
  content: aura-node NodeTransferTool (upload, download, status) and registration
  status: pending
- id: r4-tests-docs
  content: R4 tests (integrations, app, node, protocol); doc decision 4, R4 as built, changelog
  status: pending
- id: r4-ship
  content: fmt, clippy, file-size, tests; git_ship R4 and report to COO2
  status: pending
---

# Render Network R2 and R4 without a live key

Build Render Network's transfers (R2) and its tools for cloud agents (R4) on the existing RenderApi seam, tested against an extended fake and a local HTTP stand-in. A missing key fails at once with "Render API key not set". R2 lands through the merge queue before R4 starts.

## Todos

- [ ] Add StartUpload/FinishUpload/JobOutputs to RenderApi, transfer/plan.rs types, UnpublishedApi
- [ ] Build transfer/ module: limits, paths, archive (ZIP reader), mover, disk, run, Transfers table
- [ ] Add upload_scene, download_outputs, transfer_status tools and RenderSession fields
- [ ] Workspace root and from_cloud in IntegrationContext; Registry::call_at; IntegrationTool passes sandbox root
- [ ] Adapter: config split, transfer settings, BuiltinOptions transfers, 'Render API key not set' status and hint
- [ ] aura-app: own Transfers, set_transfer_notices, Notice notifier wired at event-loop start
- [ ] Extend FakeRender (fake/ dir, job progression, outputs), MemoryMover, test HTTP server; flow and error tests
- [ ] Update render-network-and-vault.md (R2 as built, untested-live list), integrations.md, batch-renders skill, changelog
- [ ] fmt, clippy -D warnings, file-size, tests, hakari; git_ship R2
- [ ] git_start_task for R4 (from R2 branch if not merged)
- [ ] NodeTransfer on ToolSpec and HubTool; map in cloud_tools.rs; update literals
- [ ] Render manifest OnHub; hub-side plan/finish node steps and older-node refusal
- [ ] aura-node NodeTransferTool (upload, download, status) and registration
- [ ] R4 tests (integrations, app, node, protocol); doc decision 4, R4 as built, changelog
- [ ] fmt, clippy, file-size, tests; git_ship R4 and report to COO2

<!-- end of generated header: edit below -->

## Where things stand

R1's control plane is on main: `aura-exec-tools/src/render_network/` has the `RenderApi` seam, `UnpublishedApi` (the shipped backend, which makes no call), `FakeRender`, limits, the ledger and the tools. The adapter is `aura-engine-integrations/src/builtin/render_network.rs`. C2 lets cloud agents call tools through the hub when a manifest says `CloudTools::OnHub`. Render Network is still `Never`.

One fact changes what "works once the key is added" can mean. The doc's blocker was never the key. Render publishes no API reference: no base URL, endpoints or shapes. Decision 1 in `docs/render-network-and-vault.md` (Chosen) rules out guessing endpoints or using the private `render-api.x.io`. A guessed client for spending calls could also spend real credits with misread parameters. So this work builds everything behind the seam and does not ship a guessed HTTP client for Render's control API. When the key arrives it goes into the vault and reaches every call with no code change. Live jobs then also need Render's reference, which plugs in as one `RenderApi` implementation. The doc and the report say this plainly.

## Phase R2: transfers for local agents

**The seam grows three calls.** In `api.rs`, `ApiCall` gains `StartUpload`, `FinishUpload` and `JobOutputs`. `RenderApi` gains `start_upload`, `finish_upload` and `job_outputs`. `UnpublishedApi` answers `NotPublished` to all three, and `FakeRender` implements them. The transfer types go in a new `transfer/plan.rs`, all serde types:

- `UploadRequest` holds the name, size, renderer and archive kind.
- `UploadPlan` holds the upload id and its presigned `UploadPart`s (number, url, offset, len).
- `PartReceipt` holds a part's number and ETag.
- `OutputFile` holds the name, the size if known, the url, the frame and whether it is approved.
- `DownloadPlan` holds the job id and its files.

Plans are checked, never guessed around. Parts must be contiguous, cover the file and be at most 64 MiB each. Output names must be one plain path component. A plan that breaks either rule is `BadResponse`.

**The transfer engine is a module directory, `render_network/transfer/`.** It is shared by the hub (local agents) and the node (cloud agents, R4), and every file stays under 500 lines:

- `limits.rs` holds `TransferLimits` (`max_upload_gb` 10, `max_download_gb` 20, read from config) and `TransferTimes`. The times are 120 s per chunk, 3 retries with 1/2/4 s backoff, 300 s per file and a 5 min stall. Tests override them.
- `paths.rs` resolves an upload path through `crate::Sandbox::resolve_existing` under the caller's workspace and refuses traversal and symlinks out. It makes `renders/<job id>/` and checks output names.
- `archive.rs` checks archives. It reads a ZIP's central directory itself, ZIP64 included and with bounded reads, so no `zip` dependency is added. A Cycles ZIP must hold a top-level `.blend`, Octane a `.orbx` and Redshift a `.c4d`. The renderer is inferred when not given. An `.orbx` must open and be non-empty. A size over the limit, or over Render's 100 GB, is refused.
- `mover.rs` defines a `ByteMover` trait and `HttpMover` on reqwest. `put_part` returns the ETag and `get_to_file` writes `<file>.part`, renames it when complete, and enforces the stall timer and a byte cap. Retries apply to 5xx and network errors, never to 4xx. An expired link (403) says so.
- `disk.rs` defines a `FreeSpace` trait, `SystemDisk` on `sysinfo` (already a workspace dependency, newly added to `aura-exec-tools`) and a fixed test version. A download needs its known size plus 10% free before it starts.
- `run.rs` holds `run_upload` and `run_download`. They report progress into the table. Downloads skip frames already on disk, which doubles as resume, and stop when `max_download_gb` would be passed even if sizes were unknown up front.
- `mod.rs` holds `Transfers`: the table of transfers by id and agent, at most 2 per agent and 4 per hub, a `TransferView` for status, and a late-set `TransferNotifier` told when a transfer ends. It is in memory only: a restart forgets transfers, and downloads resume by skipping existing frames.

**Three new tools go in `tools/transfer.rs`:**

- `upload_scene` (Write) checks its arguments and the archive, calls `start_upload`, spawns the transfer and returns a transfer id. When the bytes are done it calls `finish_upload` and reports the scene.
- `download_outputs` (Write) calls `job_outputs`, keeps approved frames (it says how many wait for approval), checks size and disk, and spawns the download into `renders/<job>/`.
- `transfer_status` (Read) shows the caller's own transfers.

`needs()` ties the two transfer tools to the new calls. `transfer_status` is offered only when one of them is. With `UnpublishedApi` none of the three are offered, as R1 does for its tools. `RenderSession` gains `workspace`, `from_cloud`, `transfers` and `transfer_limits`.

**The workspace root reaches the integration.** `IntegrationContext` gains `with_workspace`/`workspace()` and `from_cloud()`. `Registry` gets `call_at(.., workspace)`, while `call` stays as is. `IntegrationTool::execute` passes `ctx.sandbox.root()`. `call_from_cloud` marks the context as from the cloud.

**The adapter** gets the `max_upload_gb` and `max_download_gb` config fields (moved with the other field tables into `builtin/render_network/config.rs` to stay under 500 lines), the session's new fields, and an `Arc<Transfers>` from `BuiltinOptions` (new field `render_transfers`).

**No key fails fast and clearly.** `RenderNetwork::status` reports `NotConnected` with a hint that starts "Render API key not set", and `TOKEN_HINT` starts the same way. Every tool and Test without a token fails immediately with that message, locally and from the cloud, and never hangs.

**The inbox line.** `aura-app`'s `Integrations` creates the `Transfers` and gains `set_transfer_notices`. At event-loop start it is given a notifier over `state.hub.notices`, which sends a `Notice` with a chat line and a prompt, topic `render-transfer:<id>`.

**The stand-in.** `FakeRender` moves to `fake/mod.rs` plus `fake/transfers.rs`. It gains upload plans whose part URLs point at a base URL the test gives, Ready scenes on finish, job outputs, and jobs that advance by one step per poll (queued, rendering, awaiting approval, finished). A doc-hidden `MemoryMover` serves those URLs in memory for the integration crate's tests. `HttpMover` is tested against a small `#[cfg(test)]` HTTP/1.1 server on tokio that injects 500s, 403s and stalls.

**Tests (new files under `render_network/tests/`):**

- A full flow: upload, create a job, poll `job_status` until it finishes, approve frames, download the outputs, and check the files and the ledger.
- Errors: no key, a bad token (401), an unknown job, an expired link, retries that run out, a stall, an archive without its scene file, path traversal, a bad output name, the size limit, low disk, and the transfer caps.
- No error or result holds the token, and each transfer ends with a notice.
- At the registry level in `aura-engine-integrations`: transfers with a workspace, refusal without one, and the "Render API key not set" path within a time bound.

**Docs, then ship.** Update `render-network-and-vault.md` with the status line, an R2 "As built" with Decisions, and a new subsection "What is untested against Render's live API". Update the Render section of `docs/integrations.md` and the `batch-renders` skill (upload, download, `transfer_status`). Add the changelog fragment `changelog.d/render-r2-r4-without-a-live-key-rus275.md`. Then run the checks below and `git_ship`.

## Phase R4: Render for cloud agents

Start this after R2 is shipped, with `git_start_task` on a fresh branch. If R2 has not merged yet, start it from R2's branch.

**Control and spending calls go through the hub.** The manifest sets `cloud_tools = CloudTools::OnHub`, and C2 does the rest. Access and limits are checked on the hub, the ledger stays there, and the token never leaves it.

**Transfers run on the node with presigned URLs.** The decision is presigned URLs, so no token reaches the VM. The host-bound transfer token stays the documented fallback and is not built.

- `ToolSpec` gains `on_node: Option<NodeTransfer>` (`Upload`, `Download`, `Status`). The protocol's `HubTool` gains the same field as `node_transfer`, with serde default so older nodes ignore it. `cloud_tools.rs` maps one to the other.
- On the hub, a cloud call of `upload_scene` or `download_outputs` must carry a `node` step. `plan` returns the checked `UploadPlan` or `DownloadPlan` after the hub's limits pass. `finish` calls `finish_upload` with the part receipts. A cloud call without a step comes from an older node and is refused with "update this machine's aura". A local call with a step is refused.
- In `aura-node`, a new `hub_tools/transfer.rs` has `NodeTransferTool`. Upload checks the archive in its own sandbox, asks the hub for the plan, runs `run_upload` with `HttpMover`, then sends `finish`. Download asks for the plan, checks the VM's disk and runs `run_download` into `renders/<job>/`. Status reads the node's own `Transfers`, kept on `HubCalls`. `register_hub_tools` in `helpers/kernel.rs` picks this tool when `node_transfer` is set.
- No `NODE_PROTOCOL` bump is needed: an old node fails loudly through the refusal above. On a machine, a transfer's end shows in `transfer_status`, with no inbox line yet. The skill tells cloud agents to poll it.

**Tests:**

- In the integration crate: Render's tools are offered to cloud agents, `plan` and `finish` work against the fake, the older-node refusal, and no key from the cloud.
- In `cloud_tools.rs`: the field mapping.
- In `aura-node`: the node tool's upload and download against a stub `HubCalls` answer and a `MemoryMover`.
- In `aura-core-protocol`: the serde round-trip, including an old tool without the field.

**Docs, then ship.** Update decision 4 to Chosen as built, add an R4 "As built", and extend the untested-live list. Write the changelog fragment for R4's branch, run the checks and `git_ship`.

## Checks each phase runs (from `repos/aura-harness`)

- `cargo fmt --all -- --check`
- `cargo clippy -p <each crate touched> --all-targets -- -D warnings`. R2 touches `aura-exec-tools`, `aura-engine-integrations` and `aura-app`. R4 adds `aura-core-protocol`, `aura-node` and `aura-engine-cloud`.
- `cargo test -p <each crate touched>`
- `bash scripts/check_file_size.sh`
- `cargo install cargo-hakari --locked`, then `cargo hakari generate && cargo hakari manage-deps`, because `sysinfo` is added to `aura-exec-tools`.

## Decisions (changeable)

- No guessed client for Render's control API; decision 1 stands. The key plugs in with no code change. Live jobs need Render's reference and one `RenderApi` implementation.
- Transfers use presigned URLs. The host-bound transfer token is the fallback and is not built.
- Transfers are in memory only. Downloads resume by skipping frames already on disk.
- There is no cancel-transfer tool.
- Cloud agents get no inbox line for transfers; they poll `transfer_status`.
- There is no `NODE_PROTOCOL` bump. An older node is refused by the hub with an "update" message.
- The ZIP check is hand-written, not a new `zip` dependency.

## What could go wrong

- Render's real API may not use presigned URLs, or may use other part sizes or receipts. The plan checks refuse anything unexpected rather than guessing, and the doc's untested list names each assumption.
- `aura-app` and `aura-node` builds are slow. Only the touched crates are checked.

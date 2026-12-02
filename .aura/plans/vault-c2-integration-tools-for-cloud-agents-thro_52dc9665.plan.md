---
name: 'Vault C2: integration tools for cloud agents through the hub'
overview: Cloud agents get the hub's integration tools (Runpod first). The hub lists them in each turn's run request, the node sends every call to the hub over two new mesh frames, and the hub runs it with the token it keeps, checking access and limits and auditing it in the vault. NODE_PROTOCOL and MESH_PROTOCOL go to 2 so that a hub and node on mismatched versions fail with a clear error. The work ships as two queue entries on top of C1.
created_at: 2026-12-02T22:04:26Z
author: 654008e9f4d334a49f19e3bcb4c5a6932aa85fd1bffa938ae3e1eada490cc247
model: claude/claude-opus-5-5
machine: aura-rus245-6540
todos:
- id: base-c1
  content: Merge origin/aura/vault-c1-host-bound-rus240 into this branch
  status: pending
- id: p1-protocol
  content: 'Protocol: cloud/integration.rs types, MeshFrame variants, MESH/NODE_PROTOCOL 2, AgentCapabilities.hub_tools (ts skip), tests'
  status: pending
- id: p1-node-calls
  content: 'Node: hub_tools module (HubCalls, HubTool) wired into MeshNode uplink, hello and results'
  status: pending
- id: p1-node-session
  content: 'Node: Session.hub_tools, registration, tool classes, definitions; move populate_tool_definitions/turn_tools to chat/tools.rs'
  status: pending
- id: p1-tests-ship
  content: Part 1 tests, doc note, changelog, fmt/clippy/tests/file-size; ship once q769 is on main
  status: pending
- id: p2-vault
  content: 'Vault: cloud principal, UseContext::from_cloud, DenyReason::NotForCloud, Vault::refuse, tests'
  status: pending
- id: p2-integrations
  content: 'Integrations: Manifest::cloud_tools, Reader::CloudAgent, note_refused, Registry::call_from_cloud, tests'
  status: pending
- id: p2-hub
  content: 'Hub: HubIntegrations trait, tools in run request, IntegrationCall handling on links, tests'
  status: pending
- id: p2-app
  content: 'App: cloud_tools.rs implementing HubIntegrations, attach in attach_cloud_hub, tests'
  status: pending
- id: p2-docs-ship
  content: Docs (vault doc decisions, integrations.md, architecture.md), changelog, checks, ship part 2, report to COO2
  status: pending
---

# Vault C2: integration tools for cloud agents through the hub

Cloud agents get the hub's integration tools (Runpod first). The hub lists them in each turn's run request, the node sends every call to the hub over two new mesh frames, and the hub runs it with the token it keeps, checking access and limits and auditing it in the vault. NODE_PROTOCOL and MESH_PROTOCOL go to 2 so that a hub and node on mismatched versions fail with a clear error. The work ships as two queue entries on top of C1.

## Todos

- [ ] Merge origin/aura/vault-c1-host-bound-rus240 into this branch
- [ ] Protocol: cloud/integration.rs types, MeshFrame variants, MESH/NODE_PROTOCOL 2, AgentCapabilities.hub_tools (ts skip), tests
- [ ] Node: hub_tools module (HubCalls, HubTool) wired into MeshNode uplink, hello and results
- [ ] Node: Session.hub_tools, registration, tool classes, definitions; move populate_tool_definitions/turn_tools to chat/tools.rs
- [ ] Part 1 tests, doc note, changelog, fmt/clippy/tests/file-size; ship once q769 is on main
- [ ] Vault: cloud principal, UseContext::from_cloud, DenyReason::NotForCloud, Vault::refuse, tests
- [ ] Integrations: Manifest::cloud_tools, Reader::CloudAgent, note_refused, Registry::call_from_cloud, tests
- [ ] Hub: HubIntegrations trait, tools in run request, IntegrationCall handling on links, tests
- [ ] App: cloud_tools.rs implementing HubIntegrations, attach in attach_cloud_hub, tests
- [ ] Docs (vault doc decisions, integrations.md, architecture.md), changelog, checks, ship part 2, report to COO2

<!-- end of generated header: edit below -->

## Where things stand

`docs/render-network-and-vault.md` describes C2 as "tools run on the hub". The hub puts the integration tools an agent may use into its run request, the node offers them to the model, and each call goes to the hub as an `IntegrationCall` mesh frame, answered by an `IntegrationResult`. The account token, the limits and the ledger stay on the hub.

Today only `aura-app` registers integration tools (`integrations/mod.rs`, `Registry::tools_where` and `Registry::call` in `aura-engine-integrations`). A cloud turn's request (`aura-engine-cloud` `hub/request.rs`, `chat_request`) sends `AgentCapabilities::default()`. The mesh socket is opened by the hub, one link per placed agent (`hub/links.rs`, `LinkSocket::take_frame`). The node keeps its uplink in `MeshNode` (`aura-node` `gateway/handlers/cloud/mod.rs` and `mesh.rs`).

C1 (`aura/vault-c1-host-bound-rus240`, q769) is still in the queue. Both parts are built on it: first merge `origin/aura/vault-c1-host-bound-rus240` into this branch. Neither part ships until q769 is on main. If q769 fails, I tell COO2 and stop; I don't fix it.

## Part 1: protocol and node (this branch)

**Protocol (`aura-core-protocol`).**
- A new `cloud/integration.rs` holds three types:
  - `HubTool { name, description, input_schema, read_only, timeout_ms }`: what the model sees, plus what the node needs for its mode gate and its wait.
  - `IntegrationCall { call_id: u64, agent, tool, args }`.
  - `IntegrationResult { call_id, result: Option<Value>, error: Option<String> }`, with `done`, `failed` and `into_result` helpers.
  - Limits as constants: `MAX_CALL_ARGS_BYTES` (64 KiB) and `MAX_CALL_RESULT_BYTES` (256 KiB).
- `MeshFrame` gets `IntegrationCall(..)` and `IntegrationResult(..)`.
- `MESH_PROTOCOL` becomes 2. `NODE_PROTOCOL` becomes 2, with a doc bullet: "the node runs the hub tools of its run request through `integration_call`".
- `AgentCapabilities` gets `hub_tools: Vec<HubTool>` (`serde(default, skip_serializing_if = "Vec::is_empty")`, `#[cfg_attr(feature = "typescript", ts(skip))]`). The cloud module says its types carry no TS bindings, and aura-os never sends or reads this field, so the committed bindings and aura-os's mirror stay as they are.
- Tests: round-trips of both frames and of a request with hub tools, and an old request without the field.

**Node (`aura-node`).** A new `hub_tools/` module has three files.
- `HubCalls` in `mod.rs` holds the uplink sender, the hub's announced mesh protocol, a call counter, and pending calls as `call_id → oneshot`.
  - `attach(tx)` is called from `open_uplink`. `hub_said(protocol)` is called from `on_frame` when the hub's `Hello` arrives. `answered(result)` is called on `IntegrationResult`.
  - `detach(&tx)` runs when the socket ends. It fails every pending call with "the link to the app dropped while the call ran; it may have run on the hub, check before repeating it". A call is never retried.
  - `call(agent, tool, args, timeout)` waits up to 10 s for a link whose `Hello` has arrived. With none it fails with "no link to the app (hub): integration tools run only while the app is running". A hub speaking mesh protocol below 2 fails at once with "the app is older than this machine's aura (mesh protocol N, integration calls need 2); update the app". The call checks the args size, sends the frame, and waits for the tool's `timeout_ms` plus 15 s. A drop guard removes the pending entry when the tool future is cancelled.
- `HubTool` in `tool.rs` is an `aura_exec_tools::Tool` bound to the session's agent. It refuses a different `ctx.caller_agent_id`. It returns the result JSON as text, or `ToolError::ExternalToolError` with the hub's message.
- `MeshNode` gets `pub(crate) calls: Arc<HubCalls>`. `WsContext` gets `hub_calls: Option<Arc<HubCalls>>`, set only on a cloud node. The test literals that set `previews: None` get `hub_calls: None`.
- The session takes the tools from the request:
  - `Session` gets `hub_tools`, filled in `state/apply.rs` `apply_capabilities`.
  - `register_session_tools` (`helpers/kernel.rs`) registers a `HubTool` per entry, only when `ctx.hub_calls` is set.
  - `session_policy` adds tool classes: Invoke for read-only tools, Network for the rest.
  - Their definitions join the session's, skipping any per-tool Off. To keep `chat/turn.rs` (496 lines) under the limit, `populate_tool_definitions` and `turn_tools` move to a new `chat/tools.rs`.
- Subagents on the machine get no hub tools, because the hub runs calls only for the link's own agent. A node that isn't a cloud node ignores `hub_tools`.
- Tests in `hub_tools/tests.rs` use a fake uplink channel and paused tokio time, so nothing sleeps. They cover:
  - the frame sent;
  - an answer delivered;
  - a protocol-1 hello refused at once;
  - no link timing out with the clear message;
  - a detach failing pending calls;
  - a late result for an unknown id dropped;
  - non-cloud sessions registering nothing.

Part 1 ends with a doc update ("C2 part 1 built") and its changelog entry `changelog.d/vault-c2-integration-tool-calls-from-clo-rus245.md`. Then `git_ship`, after q769 has landed.

## Part 2: hub, integrations, vault and app (new task branch)

Start it with `git_start_task` ("vault c2 hub runs integration tools"). If part 1 hasn't landed yet, merge its branch in.

**Vault (`aura-store-vault`).**
- `Principal::Integration` gets `cloud: bool` (`serde(default, skip_serializing_if)`), so older rows still read. It displays as "… for agent X from its cloud machine". Cloud uses then merge into their own per-minute `use` rows.
- `UseContext` gets `cloud` and a `from_cloud()` builder.
- `DenyReason::NotForCloud` is added, as C1 added `NotDeliverable`.
- `Vault::refuse(name, &UseContext, DenyReason) -> VaultError` makes the private `deny` public, so a refusal decided outside the entry's policy is audited too.
- Tests cover the principal round-trip (old rows included), separate merging of cloud and local uses, and `refuse` writing a `deny` row.

**Integrations (`aura-engine-integrations`).**
- `Manifest::cloud_tools: CloudTools { Never (default), OnHub }`. Runpod is `OnHub`. Render Network stays `Never` until R4, as decision 4 says. GitHub and boxd have no tools.
- `Reader::CloudAgent { agent }` maps in `VaultSecrets` to `UseContext::for_agent(..).from_cloud()`.
- `SecretStore::note_refused(id, reader, Refusal)` defaults to doing nothing. `VaultSecrets` audits a `deny` on `integration.<id>`: `Refusal::Access` becomes `DenyReason::Agent`, and `Refusal::NotForCloud` becomes `NotForCloud`.
- `Registry::call` becomes a thin wrapper over a private `call_as(id, tool, args, reader)`. Its access refusal now calls `note_refused`, which keeps the doc's promise that a refusal is audited. The new `Registry::call_from_cloud(id, tool, args, agent)` refuses and audits an integration that isn't `OnHub`, then runs `call_as` with channel `None`, as local agents do today.
- Tests go in `tests/it/cloud_calls.rs`. They cover:
  - an on-hub call reading through the vault as a cloud `use`;
  - a `Never` integration refused and audited;
  - an Access refusal audited;
  - the env-credential path working without a vault row.

**Hub (`aura-engine-cloud`).**
- A new `hub/integration_calls.rs` holds the `HubIntegrations` trait:
  - `fn tools_for(&self, agent: &str) -> Vec<HubTool>`;
  - `async fn call(&self, agent, tool, args) -> Result<Value, String>`.
- The same file holds `CloudHub::set_integrations`, `integration_tools(hex, tools_off)` and `take_integration_call(self: &Arc<Self>, hex, call)`. The call handler:
  - refuses an `agent` other than the link's;
  - refuses args over the limit;
  - caps calls in flight at 8 per agent;
  - touches the machine;
  - spawns the call, swaps a result over 256 KiB for an error, and sends `IntegrationResult` on the link's outbox;
  - logs agent, tool, outcome and ms with `tracing`, never args or results.
- `hub/mod.rs` (494 lines) gets only the field and the `mod` line.
- In `hub/turn.rs` `run_turn`, `TurnPrompt` gets a `with_hub_tools` call after `hold_back_commit_tools`, so the tools go into `agent_capabilities.hub_tools`. `TurnAsk` stays `Eq`, because a `Value` can't be.
- `links.rs` `take_frame` gets the `IntegrationCall` arm.
- Tests in `hub/tests/integration_calls.rs` reuse the fake node socket from `hub/tests/mail.rs`. They cover:
  - the tools listed in the run request, minus `tools_off`;
  - a call answered on the link;
  - a wrong agent refused;
  - oversized args refused;
  - an oversized result replaced by an error;
  - no integrations set answering a clear error.

**App (`aura-app`).**
- A new `integrations/cloud_tools.rs` implements `HubIntegrations` over `Integrations`:
  - `tools_for` takes the connected snapshot, the agent's Access, and `OnHub` manifests only.
  - `call` finds the manifest and spec by agent-facing tool name and calls `Registry::call_from_cloud`.
- `attach_cloud_hub` in `credit.rs` calls `hub.set_integrations` next to C1's `set_vault_deliveries`.
- Tests: only on-hub tools are offered; a call routes and is audited as cloud; an unknown name is refused.

**Docs and changelog.**
- `docs/render-network-and-vault.md` is updated in several places:
  - the status list;
  - section 2's "Cloud agents get no integration tools" bullet;
  - an "As built (C2)" note under "Cloud agents";
  - the C2 row marked built;
  - the audit principal;
  - the decisions below, in the doc's style.
- `docs/integrations.md` "Cloud machines" and the `architecture.md` "Cloud agents" paragraph each get a short note.
- The changelog entry is named after the part 2 branch.

## Decisions to record in the doc

- **Opt-in per integration.** `Manifest::cloud_tools` decides which integrations run for cloud agents. Runpod does now; Render Network waits for R4.
- **Versions.** Each mismatch fails loudly:

| Hub | Node | What happens |
|---|---|---|
| new | old (protocol 1) | The hub updates the node before the turn; if it can't, the turn fails with `OutdatedNode`, as earlier bumps do |
| old | new | An old hub lists no hub tools, so nothing is called; a call made anyway fails at once because the hub's hello says mesh protocol 1 |
| new | new, app closed | The call fails after 10 s: "no link to the app" |

- **Who.** Only the placed agent's own turns get hub tools, with channel `None` as local agents have today. Subagents on the machine get none.
- **Approval.** Hub tools run without approval prompts, like every tool on a cloud machine (`cloud_policy`). The integration's limits, checked on the hub at every level, are the guard. Access narrows who gets them.
- **Dropped links.** A call cut off by a dropped link fails and is never retried, since it may already have spent.
- **Audit.** Every call that reads a vault credential is a `use` row whose principal says it came from a cloud machine. Every refusal is a `deny` row: Access, not offered to cloud agents, or the entry's policy. A credential taken from the hub's environment has no entry to audit, so the hub's `tracing` line is its only record.
- **Limits.** Args are capped at 64 KiB and results at 256 KiB. At most 8 calls per agent run at once. The node waits 10 s for a link, then the tool's timeout plus 15 s for the answer.

## Checks before each ship

- Run `cargo fmt --all -- --check`.
- Run `cargo clippy --workspace --all-targets -- -D warnings`.
- Run `cargo test` for each changed crate: part 1 is `aura-core-protocol` and `aura-node`; part 2 adds `aura-store-vault`, `aura-engine-integrations`, `aura-engine-cloud` and `aura-app`.
- Run `bash repos/aura-harness/scripts/check_file_size.sh`. Watch `hub/mod.rs`, `hub/turn.rs`, `runtime_request/mod.rs` and `chat/turn.rs`.
- No dependency changes are planned, so hakari isn't needed.
- All commands run from `repos/aura-harness`.

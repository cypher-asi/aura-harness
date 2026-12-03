---
name: Render Network integration and secrets vault design doc
overview: Write `repos/aura-harness/docs/render-network-and-vault.md`, a design doc covering what Render Network actually offers, a native Render Network integration, and a vault crate for credentials. It is stored in RocksDB locally and plugs into the existing Postgres shadow copy. The doc sets out phases, risks and decisions for the user, and lands through the merge queue as docs only.
created_at: 2026-12-02T07:08:50Z
author: 7d5aecd7bd1d5a8d85671889183e2fb38f126e04e382e820757b6f58cb2f8a1e
model: claude/claude-opus-5-5
machine: aura-rus227-7d5a
todos:
- id: branch
  content: Start a fresh branch with git_start_task (render-network-vault-design)
  status: pending
- id: doc-findings
  content: 'Write docs/render-network-and-vault.md sections 1-2: Render findings and existing secret storage'
  status: pending
- id: doc-render
  content: 'Write the Render Network integration design: tools, auth, limits, transfers, cloud agents'
  status: pending
- id: doc-vault
  content: 'Write the vault design: storage, keys, access, cloud delivery, rotation, audit, UI, Postgres asks'
  status: pending
- id: doc-phases
  content: Write phases with sizes and parallel tracks, risks, and decisions for the user
  status: pending
- id: pointer-changelog
  content: Add the pointer in docs/integrations.md and the changelog.d fragment
  status: pending
- id: ship
  content: Ship with git_ship and report the summary and decisions to COO2
  status: pending
---

# Render Network integration and secrets vault design doc

Write `repos/aura-harness/docs/render-network-and-vault.md`, a design doc covering what Render Network actually offers, a native Render Network integration, and a vault crate for credentials. It is stored in RocksDB locally and plugs into the existing Postgres shadow copy. The doc sets out phases, risks and decisions for the user, and lands through the merge queue as docs only.

## Todos

- [ ] Start a fresh branch with git_start_task (render-network-vault-design)
- [ ] Write docs/render-network-and-vault.md sections 1-2: Render findings and existing secret storage
- [ ] Write the Render Network integration design: tools, auth, limits, transfers, cloud agents
- [ ] Write the vault design: storage, keys, access, cloud delivery, rotation, audit, UI, Postgres asks
- [ ] Write phases with sizes and parallel tracks, risks, and decisions for the user
- [ ] Add the pointer in docs/integrations.md and the changelog.d fragment
- [ ] Ship with git_ship and report the summary and decisions to COO2

<!-- end of generated header: edit below -->

## What the research found

This is a docs-only task. The build writes one design doc, a changelog fragment and a one-line pointer from `docs/integrations.md`, then ships through the merge queue. The facts below were checked during planning (Render's GitBook at know.rendernetwork.com, its `llms.txt`, its docs-answer endpoint, the Manager app repo `nordskill/render-network-manager-app`, and this repo). The doc cites them with links.

**Render Network today**
- It renders with **Blender Cycles** (a ZIP holding the `.blend` and its assets), **Octane** (ORBX from Standalone, Blender, Houdini, Unreal and C4D) and **Redshift** (Cinema 4D only), plus generative-AI partners. It does not render EEVEE, Unreal Lumen, Arnold or V-Ray. Uploads are `.zip` or `.orbx`, up to 100 GB each, and an upload needs a balance of at least 5 credits.
- **There is an API, but it is gated and undocumented.** Docs say custom tools can "upload scenes, create jobs, follow rendering progress, and download outputs". Access has to be requested (Permissions tab, "Request API Access", whitelisting) or arranged through support. No endpoint reference, base URL, schemas or SDK is published. The web app calls `render-api.x.io` privately. The docs-answer endpoint confirms there is no published REST reference, and no cost or estimate endpoint is documented.
- **There is no SDK, CLI or job MCP.** The only MCP is GitBook's docs-search MCP (`know.rendernetwork.com/~gitbook/mcp`), which can read the docs but cannot run jobs. The Render Network Manager desktop app (closed source, Electron-style) has a "local API" that the C4D Wizard uses to submit jobs, and that API is undocumented too.
- **Auth:** personal access tokens with scopes (Scenes, Jobs, Frames, Frame Outputs, or All). They can be revoked, renamed and re-scoped in the web app, and "Last Used" isn't shown. The Manager also accepts an OTOY username and password. There is no OAuth.
- **Billing:** Render Credits are prepaid through Stripe or PayPal, cost €1 each, have no minimum beyond 1 and cannot be withdrawn. RENDER (SPL, Solana) is burned to issue credits, and the current app does not pay for a job straight from a wallet. Tiers are Economy (1–4 GPUs, VRAM up to 11 GB), Priority (1–8 GPUs, up to 32 GB) and Trusted Partners (by contract). Estimates come from OctaneBench score × time per frame × frames and are not quotes. Cancelled work that already rendered is billed. Frames need approval unless Auto Approve is on (the legacy docs say tokens are debited at approval, with auto-approve after 72 h). Auto-download requires Auto Approve.
- **Lifecycle:** upload → processing → Ready → create job (target, frames, resolution, passes, tier, VRAM, max GPUs, auto-approve) → rendering → review/approve → download through links that expire. Differential uploads reuse assets.

**What the repo already has for secrets**
- `aura-engine-integrations` `SealedSecrets` (`src/secret.rs`) keeps one string per integration in `<data_dir>/integrations/secrets.sealed`, sealed with the local store key (#93's `SealCipher`, key in the OS keychain or `AURA_STATE_KEY_FILE`), `0600` and written atomically. `Secret` is `Zeroizing` and redacted. It is copied to Postgres as one opaque row, `integration_secrets` (code 17, `aura-store-shadow/src/domains/stores/integrations.rs`), and is never opened there. It has no username/password, no metadata, no audit, no per-secret access (access is per integration through `Access`) and no rotation record.
- `aura-store-db` `SecretsVault` (`src/vault.rs`) is the node-only in-TEE vault in the `secrets` column family, reached over `/secrets` HTTP with `?reveal=true`. In plaintext/dev mode it writes values **in the clear**. Its Postgres table `secrets` is planned in `postgres-migration.md` §2.2 but has no code yet.
- `aura-auth`'s vault keeps sign-in tokens in the keychain or a sealed file. They stay out of Postgres (D9).
- `CloudDelivery::HostBound` is **declared but not implemented** for integrations: nothing reads it. Only plan tokens (`aura-engine-cloud/src/plans.rs`) and GitHub App tokens reach machines, as boxd host-bound secrets (`VmProvider::set_secret`, `HostSecret { domains, replace_in }`).
- **Cloud agents get no integration tools today.** `aura-node` doesn't use `aura-engine-integrations`, so Runpod is local-only too.
- The Runpod integration (`aura-exec-tools/src/runpod`, adapter `builtin/runpod.rs`) is the pattern to copy. It has spend limits checked before any request at every approval level, per-tool timeouts (45/90/30 s), results capped at 32 KiB, `Spends`/`Destroys` effects driving approval prompts, and the key used only in the `Authorization` header.
- `Dockerfile.render` is about render.com deployment and has nothing to do with this. The integration id will be `render-network` to avoid confusion.

## What the doc proposes

The doc is `repos/aura-harness/docs/render-network-and-vault.md`, in the house style of `docs/desktop-native-chat.md` (numbered sections, plain sentences, tables only where they compare, one or two mermaid diagrams).

**Render Network integration**
- **Build a native integration rather than wrap an MCP**, because no job MCP exists. It would be `aura-exec-tools/src/render_network/` with the adapter `aura-engine-integrations/src/builtin/render_network.rs`, and tools named `render_network_*`.
- **Phase 0 blocks the job tools.** The user requests API access and gets the endpoint reference and scope list from Render support. The doc says plainly that there is no self-serve public job API, and recommends against building on the private `render-api.x.io` or the Manager's local API: both are undocumented, could break without notice and may breach the terms. The fallbacks are an assisted mode (the agent packages the ZIP and an estimate, and the user uploads) and Cycles on Runpod, which already exists.
- **Auth uses a scoped access token only.** The OTOY password is never stored, because it opens the whole account, billing included. The token goes in through Integrations > Render Network > Connect… (masked, Ctrl+V), and Test makes one read call.
- **Tools:**
  - Read tools: `account` (balance), `list_scenes`, `list_jobs`, `job_status`, `estimate` (computed locally from OB score, rate and frames when the API offers no estimate), and `transfer_status`.
  - Write tools: `upload_scene` and `download_outputs`.
  - Spends tools: `create_job` and `approve_frames`.
  - `cancel_job` is Write and never limited, because it stops spending, the same way Runpod's stop is.
- **Cost control:**
  - Limits are checked before sending, at every level including yolo: `max_credits_per_job` (default 25), `max_credits_per_month` (100) using a local spend ledger, `max_frames_per_job` (250), `allowed_tiers` (economy), `max_gpus` (2), `max_vram_gb`, and `auto_approve` (off).
  - Creating a job is refused when the estimate is over the balance.
  - Approval prompts come from the effects.
  - Credits are prepaid, so the balance is the hard ceiling. Agents never buy credits and never touch wallets.
  - The render agent's definition and the `batch-renders` skill gain a rule: test small first.
- **Timeouts and size:**
  - Control calls time out at 30 s and their results are capped at 32 KiB.
  - Transfers run in the background and the tool returns a transfer id. Uploads go in 64 MiB chunks, with 120 s per chunk, 3 retries and a stall limit of 5 min. Downloads allow 300 s per file and are written to a temp file and renamed.
  - Defaults are `max_upload_gb` 10 (Render allows 100) and `max_download_gb` 20, with a free-disk check plus a 10% margin.
  - Paths must stay inside the agent's workspace (normalized, symlinks resolved). Downloads go to `renders/<job>/` and skip existing frames.
  - At most 2 transfers run per agent and 4 per hub.
- **Discovery:** the tools show once Render Network is connected and the agent's `Access` allows them, as with Runpod. `render.md` and its skills get updated. Optionally the docs MCP is added for reading the docs.
- **Cloud agents:** spending calls are proxied through the hub over the mesh socket, so the limits and the token stay on the hub. Transfers run from the VM with a second token that has only Scenes and Frame Outputs scopes, delivered as a boxd host-bound secret (headers only, bound to Render's API host). If Render's upload uses presigned URLs, the hub hands those out instead and no token reaches the VM.

**Vault: a new crate, `crates/store/aura-store-vault`**

Nothing that exists fits whole: the integration store has one string and no policy or audit, and the node vault can write plaintext. So the doc proposes one hub-side vault that absorbs `SealedSecrets` instead of adding a third parallel store. The node TEE vault stays as it is.

- **Storage:** new RocksDB column families `vault` (separate `meta/<name>` and `val/<name>` rows) and `vault_audit` (seq-keyed). They are added to `aura-store-db`'s `cf`, `open.rs`, `ALL_CFS` and `SEALED_VALUE_CFS`.
- **Encryption:** envelope encryption.
  - A random 32-byte vault key (VK) seals each value with AES-256-GCM.
  - The VK itself is sealed by the #93 store key (keychain, key file or TEE) and kept as a versioned row.
  - The plaintext embeds the entry's name and version, checked on open, so rows can't be swapped.
  - Values are `Zeroizing`, with redacted `Debug` and no `Serialize`.
- **Entry kinds:** `ApiKey`, `UsernamePassword`, `Token { expires_at }` and `Generic`. Values are at most 8 KiB, names are `[a-z0-9._-]{1,128}`, and there are at most 1000 entries.
- **Access:**
  - An entry's policy names which integrations may *use* it and which agents/channels may use it (reusing `Access`).
  - Agents never *reveal* a value: it is never a tool argument or result, so it never lands in the record, traces or Postgres.
  - Reveal is UI-only for the user, after a confirmation, and audited.
- **Cloud:** each entry is `Never` (default), `HostBound { env, hosts }` (finally implementing the integration flag, synced and rotated like `PlanSync`, and removed on delete) or `Proxy`. No secret is ever leased to a VM in clear: anything the VM holds, the agent on it can exfiltrate.
- **Rotation and deletion:**
  - Rotating a value runs the health check before storing.
  - Delete removes meta, value and the boxd secret in one batch.
  - `rekey` re-seals everything under a new VK and destroys the old one. That crypto-shreds old Postgres copies and backups.
- **Audit:** create, update, rotate, delete, use (coalesced per name, principal and minute), reveal, deliver and deny, each with principal and outcome but never a value. Kept 90 days.
- **Postgres:** a shadow `Domain` (`domains/stores/vault.rs`) copies the rows as stored, with values still VK-sealed and never opened, as `integrations.rs` does. The sync seals them again.
- **What the Postgres side needs, listed exactly for the migration agent:**
  - Two codes in `aura-db/src/codes.rs`, proposed 28 `vault_entries` and 29 `vault_audit`, taken from free codes at build time.
  - A row in `postgres-stores.md`.
  - No SQL migration (`keyed_rows`).
  - The VK re-wrapped under the per-org data key when that key exists. Until then the copy opens only on the device that wrote it.
  - Reads stay local until primary covers keyed stores.
  - Deletes reach the copy within one 30 s pass, and backups keep ciphertext, which is why `rekey` is the shred.
  - Row 17 `integration_secrets` disappears after the migration.
  - A note that §2.2's planned `secrets` table is the node vault's.
- **UI:** a VAULT view opens from the INTEGRATIONS header in the terminal and the desktop. It lists name, kind, users, cloud delivery and last use, and offers add, rotate, delete, access, audit and reveal. The Integrations panel's Connect gains a two-prompt username/password flow through a new `AuthKind::Login`. A CLI is deferred, because RocksDB has a single opener.

## Phases, parallel tracks and decisions

The doc sizes each phase S, M or L, and each lands on its own:

| Phase | Size | What |
|---|---|---|
| 0 | S | Get Render API access and the endpoint reference (user, no code) |
| V1 | M | The `aura-store-vault` crate and its column families, unwired, with tests |
| V2 | M | Integrations move onto the vault: `VaultSecrets: SecretStore`, a copy-verify-switch migration of `secrets.sealed`, and `AuthKind::Login` |
| V3 | S | The Postgres shadow domain and its codes, with the Postgres agent |
| V4 | M | The VAULT UI |
| C1 | M | `HostBound` delivery for integrations |
| C2 | L | Hub-proxied integration tools for cloud agents (helps Runpod too) |
| R1 | M | Render control plane and limits |
| R2 | M | Render transfers |
| R3 | S | The render agent definition, skills and docs |
| X | L | Optional: secrets injected as env into `run_command`, with output redaction |

There are two tracks. The vault track runs V1, then V2, V3 and V4 in parallel, then C1. The Render track runs 0, then R1, R2 and R3. R1 doesn't need the vault, since an API token fits today's store. Render for cloud agents needs C1 and C2.

The doc also lists risks:
- API access could be refused or slow.
- An undocumented API could change.
- Credits are non-refundable, so overspend is real money.
- A secret could leak into model context or the record.
- Losing the key loses every secret.
- Node dev mode writes plaintext.
- A host-bound token can be used by any process on the VM.
- Copies open only on the device that wrote them until the per-org key exists.
- RocksDB has a single opener.
- The 500-line file limit applies.

It ends with these decisions for the user:
- Request API access, and confirm that we don't reverse-engineer the private API.
- Use a token only, never the OTOY password.
- Build a new vault that absorbs integration secrets, rather than extending `SealedSecrets`.
- Choose how cloud agents get Render (the proxy plus a scoped token), or keep it local-only first.
- Set the default limits.
- Confirm agents can use secrets but never see them, and whether phase X is wanted.
- Set the audit retention.

## Shipping

- Run `git_start_task` with `render-network-vault-design` first.
- Write the fragment as `repos/aura-harness/changelog.d/<branch last part>.md`, with the title "Design doc for Render Network and a secrets vault" under `##### Added`.
- Add a pointer line in `docs/integrations.md` "Later".
- Ship with `git_ship`. Don't wait on PR checks, because Actions is billing-locked.
- Report to COO2: a plain-words summary and the decisions.

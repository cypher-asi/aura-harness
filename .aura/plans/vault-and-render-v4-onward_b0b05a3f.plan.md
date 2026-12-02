---
name: 'Vault and Render: V4 onward'
overview: 'Finish the vault track of docs/render-network-and-vault.md after RUS232''s V1-V3: the VAULT screen (V4), username-and-password Connect, C1 host-bound delivery, C2 hub-run integration tools for cloud agents, and R3''s Render docs and skills. Each step lands through the merge queue on its own branch before the next starts.'
created_at: 2026-12-02T20:20:31Z
author: 382565741895ba2c08c2efe500a75a8e82e6795a08269f02e988fda5b43b5c33
model: claude/claude-opus-5-5
machine: aura-rus240-3825
todos:
- id: v4-types
  content: 'V4: aura-ui vault view types, VaultAction, RevealedSecret, SetVault/CopySecret/UiEvent::Vault'
  status: pending
- id: v4-app
  content: 'V4: aura-app vault_ui module (list, add, rotate via connect, access, cloud, audit, reveal, delete, rekey)'
  status: pending
- id: v4-tui
  content: 'V4: terminal Vault mode in Integrations app: list, menus, prompts, audit list, copy'
  status: pending
- id: v4-tests-ship
  content: 'V4: tests (app, renderer, desktop snapshot), doc status, changelog, checks, git_ship'
  status: pending
- id: login
  content: 'Login: AuthKind::Login, two-prompt Connect, UsernamePassword entry; tests, doc, ship'
  status: pending
- id: c1
  content: 'C1: EntrySync host-bound delivery, attach by policy, removal, DeliveryFailing state; ship'
  status: pending
- id: c2
  content: 'C2: IntegrationCall/Result mesh frames, NODE_PROTOCOL 2, node offers hub tools; ship'
  status: pending
- id: r3
  content: 'R3: render.md, batch-renders and blender-render-settings skills, assisted mode, integrations.md; ship'
  status: pending
- id: report
  content: 'Report to COO2: what landed, what''s next, any collisions'
  status: pending
---

# Vault and Render: V4 onward

Finish the vault track of docs/render-network-and-vault.md after RUS232's V1-V3: the VAULT screen (V4), username-and-password Connect, C1 host-bound delivery, C2 hub-run integration tools for cloud agents, and R3's Render docs and skills. Each step lands through the merge queue on its own branch before the next starts.

## Todos

- [ ] V4: aura-ui vault view types, VaultAction, RevealedSecret, SetVault/CopySecret/UiEvent::Vault
- [ ] V4: aura-app vault_ui module (list, add, rotate via connect, access, cloud, audit, reveal, delete, rekey)
- [ ] V4: terminal Vault mode in Integrations app: list, menus, prompts, audit list, copy
- [ ] V4: tests (app, renderer, desktop snapshot), doc status, changelog, checks, git_ship
- [ ] Login: AuthKind::Login, two-prompt Connect, UsernamePassword entry; tests, doc, ship
- [ ] C1: EntrySync host-bound delivery, attach by policy, removal, DeliveryFailing state; ship
- [ ] C2: IntegrationCall/Result mesh frames, NODE_PROTOCOL 2, node offers hub tools; ship
- [ ] R3: render.md, batch-renders and blender-render-settings skills, assisted mode, integrations.md; ship
- [ ] Report to COO2: what landed, what's next, any collisions

<!-- end of generated header: edit below -->

## Where things stand

V1 (`crates/store/aura-store-vault`), V2 (integration keys in the vault via `VaultSecrets`, `secrets.sealed` migrated) and V3 (Postgres codes 28-30) are on main. Section 7's eight decisions are all marked Chosen: agents never see secrets, there is no phase X, and Render is for local agents first. R2, R4 and any live Render call stay blocked until Render publishes its API reference, so they are out of scope.

Each step below gets a fresh branch from `git_start_task`, a changelog entry in `repos/aura-harness/changelog.d/<branch tail>.md`, a status update in the doc (the Status list at the top and the phase table in section 5), and is shipped with `git_ship` before the next step starts. Before every ship, run from `repos/aura-harness`: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p` on each crate touched, `bash scripts/check_file_size.sh`, and `cargo hakari generate && cargo hakari manage-deps` whenever a dependency changes. If the budget runs low, I stop at a landed step and report what is on main and what comes next.

## Step 1 (V4): the VAULT screen, kept out of the app-shell files

The desktop app draws the terminal UI in a GPU window (`aura-desktop` depends on `aura-ui-terminal`), so one screen in the TUI covers both. RUS237 is restructuring the app shell (dock, Settings app, left-panel areas), so the VAULT screen is **a mode of the Integrations app, not a new tab**. That keeps it out of `AgentsTab`, `agents_tab.rs`, the header, the dock and the panel areas. If Integrations moves into the Settings app, the vault moves with it. I have messaged RUS237 to confirm, and I will tell COO2 if there is a collision. The doc's key button in INTEGRATIONS' header becomes a pinned "Vault ›" row at the bottom of the Integrations list, because the header belongs to the shell. I record this in the doc.

**Shared types (`aura-ui`).** A new `events/views/vault.rs` holds:

- `VaultView { persistent, entries, audit, note }`.
- `VaultEntryView { name, label, kind, state, integrations, access, cloud, last_used_ms, fingerprint, version }`, which holds no value.
- `VaultEntryState`, one of Ok, Expiring, Expired or Unused (no use in 90 days). DeliveryFailing is added in C1.
- `VaultAuditRow`, the audit rows as the screen shows them.
- `VaultAction`, one of Refresh, Add, Rotate, SetIntegrations, SetAccess, SetCloud, Audit, Reveal { name, typed }, Delete and Rekey. Its hand-written `Debug` hides every value, as `IntegrationAction` does.
- `RevealedSecret`, which wraps the value. It zeroizes on drop, prints `…`, and has no `Serialize`.

`UiCommand` gains `SetVault(VaultView)` and `CopySecret { name, value: RevealedSecret }`. `UiEvent` gains `Vault(VaultAction)`. Unit tests check that no `Debug` output shows a value.

**The session (`aura-app`).**

- `integrations/secrets.rs` returns the `Arc<Vault>` beside the `SecretStore`, so `Integrations` can keep `vault: Option<Arc<Vault>>`.
- A new `integrations/vault_ui/` module (`mod.rs`, `view.rs`, `tests.rs`) runs each action in `spawn_blocking` as `Principal::User`, then sends `SetVault` back. Errors become the view's note, which names the entry and never the value.
- Rotate on an `integration.<id>` entry goes through `Registry::connect`, so the health check passes before anything is stored, as the doc requires. Other entries call `Vault::rotate` directly.
- Reveal builds `RevealGrant::typed(typed)` and calls `Vault::reveal`, which checks the name and writes the audit row. The value goes out only as `CopySecret`.
- Without a sealed store the view says `persistent: false`, and the screen shows that values last for this session only.
- `event_loop/ui_events/places.rs` routes `UiEvent::Vault` to the new module.

**The screen (`aura-ui-terminal`).**

- New `app/apps/vault/{mod.rs, input.rs, menu.rs}` for the state, the prompts and the menu. `app/apps/integrations.rs` gains only the mode switch.
- New `renderer/agents/vault.rs` draws the list. Each row has a `StatusDot` and the entry's name. Its detail, muted, shows the kind, the integrations, the access, the cloud delivery and the fingerprint. The last use sits at the row's end. The list sits under the shared `ListHeading`, so RUS235's standard heading is reused.
- The pinned row offers "+ Add secret…". Its menu holds Add, Audit (all entries), Rekey vault… and "‹ Integrations".
- A row's menu holds Rotate…, Access, Cloud delivery, Audit, Copy value… and Delete.

The menu items run like this:

- **Add…** has a submenu of kinds (API key, Token, Username and password, Secret). It asks for the name in plain text, then the username in plain text for a login, then the value masked.
- **Access** has a submenu: "Integrations…" asks for comma-separated ids; then "All agents" and one entry per channel the UI knows, so nobody types hex ids.
- **Cloud delivery** has a submenu: Never, "Through the hub" (Proxy) and "Host-bound…", which asks for `ENV host,host`.
- **Copy value…** asks the user to type the entry's name, then sends Reveal. `CopySecret` goes through the existing copy-after-frame path (`copy_pending_text`), so the value is never drawn.
- **Delete** and **Rekey vault…** ask for `y` first, as Archive channel does.
- **Audit** turns the body into the audit list, with "‹ Vault" pinned at the bottom.

This adds new `MenuItem` and `MenuTarget::Vault*` variants in `app/context_menu/mod.rs`, their labels in the renderer, and `AppState::VaultInput`. These are small additive edits in files RUS235 is touching, so whichever of us lands second merges the other's lines.

**Tests.** App tests drive a `SetVault` through each menu path and check that the right `UiEvent::Vault` goes out, that masked prompts are masked, and that a `CopySecret` copies without drawing. Renderer tests cover the list, the heading and the audit mode. A desktop snapshot test in `shell/snapshot/panel_lists.rs` covers the vault list. `aura-app` tests run each action against an in-memory vault, including that Rotate on an integration entry runs the health check and that Reveal with a wrong name is refused and audited.

## Step 2: username-and-password Connect (`AuthKind::Login`)

- Add `AuthKind::Login { username_label, password_label, hint }` to `aura-engine-integrations/src/manifest.rs`, with `label()` returning "login".
- Add a credential that can hold either a single key or a username and a password, through the `SecretStore` seam, so a Login entry is stored as `SecretValue::login` in the vault. The sealed-file and memory stores refuse a login; they hold one string each.
- Add `Registry::connect_login`, which runs the health check before storing, and pass the login into `IntegrationContext` the same way the key is passed.
- `IntegrationView` gains `takes_login: Option<(String, String)>`. `IntegrationAction` gains `ConnectLogin { username, password }`, and `Debug` hides both fields.
- The Integrations screen asks twice: the username in plain text, then the password masked.
- Tests use a test-only Login integration, because no built-in needs one (decision 2 keeps Render on tokens).

## Step 3 (C1): host-bound delivery of vault entries

- Add `EntrySync` to `aura-engine-cloud`, on the `PlanSync` pattern in `plans.rs`. It reads entries through a trait (`VaultDeliveries`, implemented in `aura-app` over the `Vault`), so the cloud crate does not depend on the vault crate.
- It keeps one boxd secret per owner and entry. The secret name comes from a new helper in `names.rs` on the `plan_secret` pattern. The secret is bound to the entry's `hosts` and replaced in headers only, and it is rewritten only when the value's hash changes.
- At placement, attach the secret only to machines whose agent the policy allows, alongside `attach_plan_secrets` in `fleet/routes.rs`. The machine's environment variable `env` holds the placeholder. The research step checks how plan templates map secret names to environment variables, and the plan follows that.
- On delete, remove the secret, with a retry queue. Audit each delivery as `deliver` and each removal as `undeliver`, with principal Hub.
- `VaultEntryState::DeliveryFailing` reaches the VAULT screen.
- Tests use the fake provider in `fake/provider.rs`. They check that no value appears in logs or `Debug`, that a rotation rewrites the secret and keeps its placeholder, and that the policy filters which machines get the secret.

## Step 4 (C2): integration tools for cloud agents through the hub

- Add `MeshFrame::IntegrationCall { call_id, agent, tool, args }` and `IntegrationResult { call_id, ok, output }` in `aura-core-protocol/src/cloud/mesh.rs`, and raise `NODE_PROTOCOL` to 2 in `cloud/sync.rs`. The claim check in `fleet/claim.rs` already refuses older nodes.
- In the run request, the hub lists the tool definitions the agent may use, from `Registry` filtered by access.
- `aura-node` offers them to the model, and runs each call by sending the frame and waiting for the answer, with the tool's own timeout.
- The hub answers through `Registry::call_tool`, which checks access and limits and uses the token it holds, so the limits, the ledger and the account token never leave the hub.
- Render's tools stay off cloud agents (decision 4) until R4, so C2 brings Runpod and the other integrations to them first.
- This is the L phase. I split it into two landings if it grows: the protocol and the hub side first, then the node side. Tests use the existing mesh test harness, covering a round trip, a refusal, a timeout and an older node.

## Step 5 (R3): Render docs and skills, assisted mode

- Update `aura-engine-registry/src/definitions/render.md`: Render Network for final Cycles, Octane and Redshift renders; Runpod for EEVEE, Unreal and anything custom.
- Update the `batch-renders` and `blender-render-settings` skills: pack, test-render a frame locally, estimate, say the estimate, stop at the limits, approve and download.
- Add assisted mode: the agent writes a note naming the file, the job settings and the estimated cost, and the user submits in Render's web app.
- Bring `docs/integrations.md`'s Render Network section up to date.
- No code, apart from any test that checks the shipped skills parse.

## What could go wrong

- **RUS237's shell restructure moves the Integrations app.** If RUS237 answers that the vault should be a Settings area from the start, I keep the state and renderer modules as they are and move only the entry point. The rest of step 1 does not change.
- **The same files as RUS235 (`context_menu/mod.rs`) and RUS234 (`renderer/agents/mod.rs`).** My edits there are additive. When the merge queue reports a conflict, I agree with the other agent who lands first.
- **`event.rs` and `command.rs` are near 500 lines.** Each new variant is a few lines. If either file passes the limit, I move the vault variants' docs into `views/vault.rs`.
- **C2's size.** Stopping between steps leaves main working, and the report says exactly where things stopped.

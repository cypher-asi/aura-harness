---
name: 'P6a-3b: aura cloud activate'
overview: One command, `aura cloud activate`, that runs RUS849's P6a-3a activation steps in order on the device's own boxd key, puts the provider's cloud build on HUB1, gives the hub an org-kind key (minted with an admin key, or hand-minted), grants the hub's own key in aura-api (I3), and is safe to re-run.
created_at: 2026-12-12T07:56:03Z
author: e840af34135da01aca2063a3d8b5dfe7a7a15d9418557eb722ca399b70b446d1
model: claude/claude-opus-5-5
machine: aura-rus872-e840
todos:
- id: keys
  content: ApiKeys trait, boxd impl, fake impl with per-key reach views (KeyReach)
  status: pending
- id: run
  content: 'hub_host::activate::run orchestrator: machine, build, unit, checks, key+fence+handover, grant, restart; HubGrants trait'
  status: pending
- id: tests
  content: 'Fake-boxd tests: happy path, re-run, each failed check, mint refused, hand-minted key (good and member)'
  status: pending
- id: cli
  content: 'aura cloud activate in aura-cli: flags, sidecar, install id, DeviceApi grants, KeyReach over BoxdProvider'
  status: pending
- id: hubside
  content: Cloud hub reads its boxd credential only from boxd.key
  status: pending
- id: docs
  content: 'docs/aura-in-the-cloud.md: command, user steps, decisions; changelog.d entry'
  status: pending
- id: ship
  content: fmt, clippy, tests, file-size check, git_ship
  status: pending
---

# P6a-3b: aura cloud activate

One command, `aura cloud activate`, that runs RUS849's P6a-3a activation steps in order on the device's own boxd key, puts the provider's cloud build on HUB1, gives the hub an org-kind key (minted with an admin key, or hand-minted), grants the hub's own key in aura-api (I3), and is safe to re-run.

## Todos

- [ ] ApiKeys trait, boxd impl, fake impl with per-key reach views (KeyReach)
- [ ] hub_host::activate::run orchestrator: machine, build, unit, checks, key+fence+handover, grant, restart; HubGrants trait
- [ ] Fake-boxd tests: happy path, re-run, each failed check, mint refused, hand-minted key (good and member)
- [ ] aura cloud activate in aura-cli: flags, sidecar, install id, DeviceApi grants, KeyReach over BoxdProvider
- [ ] Cloud hub reads its boxd credential only from boxd.key
- [ ] docs/aura-in-the-cloud.md: command, user steps, decisions; changelog.d entry
- [ ] fmt, clippy, tests, file-size check, git_ship

<!-- end of generated header: edit below -->

## Where it lives

The orchestration goes in `aura-engine-cloud` (`hub_host/activate/run.rs`), so the fake boxd can test it. It reaches the outside through three small traits:

- `ApiKeys` (new, `api_keys.rs`): boxd's `CreateApiKey`, `ListApiKeys` and `DeleteApiKey`. `BoxdProvider` implements it over gRPC; `FakeProvider` keeps keys in memory, can refuse minting (as boxd does for a key that can't make keys) and can mint `member` keys (to test the fence).
- `KeyReach`: makes a provider that acts with a given key. For boxd, a `BoxdProvider` with that credential. For the fake, a view of the same machines as that key's kind sees them (an `org` key reaches only shared machines).
- `HubGrants`: register the cloud hub's `hubs` row and grant the hub's own Ed25519 key (I3). The CLI implements it with `aura-hub-client`'s `DeviceApi`. Tests use a fake.

## The steps, in order

1. Find this install's hub machine (`aura.role=hub`, `aura.install=<id>`), waking it if it sleeps. Without one, `create_hub_machine` makes it. Re-running never makes a second one.
2. Put the cloud build on it. The device reads its adopted build's sidecar (`AURA_HOME/cloud/bin/aura.cache.json`: build id, sha256, holder, capability). HUB1 then fetches the build from the build provider (or the runner's cache), with the capability on stdin. It checks the sha256 and installs the build. This is skipped when the installed build already has that sha256. No sidecar means no cloud build, and the command stops with the reason. Nothing is uploaded from the computer.
3. `install_hub_unit`.
4. `check_hub`: `--cloud`, `aura-hub`, no sudo, no `local-shell`, and boxd says isolated, private and labelled.
5. The hub's key. It is minted as an `org`-kind key named `aura-hub-<install>` with a 90-day expiry, using the admin key (`--admin-key-stdin`, else the device's own key). If boxd refuses to mint, the command stops and explains how to hand-mint one, which `--hub-key-stdin` then accepts. Then `check_fence` runs with the key. A minted key that fails the fence is deleted. Then `hand_over_fleet_key` runs. After a successful hand-over, older keys this user minted under the same name are deleted, so a re-run also rotates the key.
6. The grant (I3). The device registers the `hubs` row (kind `cloud`, state `activating`, machine, region, domain) or reuses it if it already names HUB1. It runs `aura hub key` as `aura-hub` on HUB1, grants that key with a fresh zID token, and runs `aura hub granted` there. No zID session and no `DATABASE_URL` ever reach HUB1.
7. Restart the unit, so the hub starts with its key and grant.

Each failure is an `ActivationError` naming the machine and the reason, and the CLI prints it and exits non-zero. The admin key exists only in the CLI process and the `ApiKeys` client. It never reaches an `Exec` command, an `Exec` stdin or a log.

## On the hub's side

A cloud hub (`hub serve --cloud`) takes its boxd credential only from `boxd.key` in its data folder, never from the environment or the panel. It refuses with a clear reason when the file is missing.

## Decisions

- Keys are named `aura-hub-<install>` rather than `<hub_id>`, because the name must stay stable across re-runs so the old key can be found and deleted.
- Each run hands over a new key, which makes a re-run the way to rotate. A hand-minted key is never deleted by the command.
- Each run restarts the hub.
- The org-members check (listing the org's other members and the user's non-isolated machines) stays for later and is recorded as not built.

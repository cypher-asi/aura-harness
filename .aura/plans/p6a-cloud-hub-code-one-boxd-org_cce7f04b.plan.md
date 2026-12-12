---
name: 'P6a: cloud hub code, one boxd org'
overview: 'Land P6a of docs/aura-in-the-cloud.md in three merge-queue entries: the one-org design and the hub''s own locked-down user and --cloud mode, then cloud-hub mode in the event loop (coordinators placed on machines, nothing runs in the hub), then activation and a live attempt on boxd that stops at the first thing only the user can give.'
created_at: 2026-12-11T22:56:53Z
author: 3da39e1b2bd787abc683ddc57182987e573d555c0d6793a69b06b096ebb5afbd
model: claude/claude-opus-5-5
machine: aura-rus849-3da3
todos:
- id: doc
  content: Rewrite docs/aura-in-the-cloud.md for one boxd org (private HUB1, org-kind fleet key), the fence-rules section, §13 steps, and the hubs keyed_rows note
  status: pending
  phase: P6a-1
- id: hubhost
  content: 'hub_host.rs: aura-hub system user, hardened unit with --cloud, install script, tests'
  status: pending
  phase: P6a-1
- id: cloudflag
  content: 'aura hub serve --cloud: HubMode in SessionOptions, local-shell refusal, tests'
  status: pending
  phase: P6a-1
- id: clonegit
  content: Harden the channel repo clone's git (hooks, fsmonitor, submodules off) with a hook test
  status: pending
  phase: P6a-1
- id: ship1
  content: Run fmt, clippy, tests and file-size check; changelog; git_ship P6a-1
  status: pending
  phase: P6a-1
- id: mode
  content: 'Cloud-hub mode in the event loop: coordinators placed, local runs refused, /local, local models, terminals and local landing refused, with tests'
  status: pending
  phase: P6a-2
- id: ship2
  content: Ship P6a-2
  status: pending
  phase: P6a-2
- id: activate
  content: Activation code against the fake provider, then the live attempt on boxd up to the first user-only step; clean up machines
  status: pending
  phase: P6a-3
---

# P6a: cloud hub code, one boxd org

Land P6a of docs/aura-in-the-cloud.md in three merge-queue entries: the one-org design and the hub's own locked-down user and --cloud mode, then cloud-hub mode in the event loop (coordinators placed on machines, nothing runs in the hub), then activation and a live attempt on boxd that stops at the first thing only the user can give.

## Todos

- [ ] Rewrite docs/aura-in-the-cloud.md for one boxd org (private HUB1, org-kind fleet key), the fence-rules section, §13 steps, and the hubs keyed_rows note
- [ ] hub_host.rs: aura-hub system user, hardened unit with --cloud, install script, tests
- [ ] aura hub serve --cloud: HubMode in SessionOptions, local-shell refusal, tests
- [ ] Harden the channel repo clone's git (hooks, fsmonitor, submodules off) with a hook test
- [ ] Run fmt, clippy, tests and file-size check; changelog; git_ship P6a-1
- [ ] Cloud-hub mode in the event loop: coordinators placed, local runs refused, /local, local models, terminals and local landing refused, with tests
- [ ] Ship P6a-2
- [ ] Activation code against the fake provider, then the live attempt on boxd up to the first user-only step; clean up machines

<!-- end of generated header: edit below -->

## Context

The user decided the cloud hub lives in the same boxd org as the members' machines, so the plan's second org (`BOXD_HUB_ORG`, `BOXD_HUB_API_KEY`, "the hub org") goes. P6a in `repos/aura-harness/docs/aura-in-the-cloud.md` is otherwise the brief. ENG186 confirmed aura-api already serves `/v1/hub` from `keyed_rows` table code 52, so no hubs migration exists or is needed. I never received the original split into entries, so I chose it below.

## The fence in one org (doc decision)

boxd keys are never narrower than an org, but within one org boxd separates a member's **private** machines from the org's **shared** machines: a `member` key acts as the user (their private machines plus shared ones), and an `org`-kind key reaches only the org's shared machines (`api.proto`, `CreateApiKeyRequest.kind`, `ForkVm.shared`). So the doc's new design:

- `HUB1` is created private (not shared) and isolated, by the desktop's own `BOXD_API_KEY`, labelled `aura.role=hub`. `BOXD_HUB_ORG` and `BOXD_HUB_API_KEY` are dropped: in one org a separate desktop key reaches nothing more or less than `BOXD_API_KEY`.
- From P6b the hub's fleet key is an `org`-kind key, which reaches shared machines only, so it can't reach private `HUB1`. Fleet machines the hub places are shared. This replaces the org fence, and P6b's first step checks it live (an org key can create, `Exec` on shared machines, and is refused on a private one). If boxd doesn't behave so, the fallback is a `member` key and the doc says plainly what is then lost.
- Rules that relied on the org fence get a section saying what keeps each now: no hub key reaches `HUB1` (private vs shared plus key kind), nothing on `HUB1` can mint a token (isolation, unchanged), no other member reaches `HUB1` (private), activation's "alone in the hub org" check (replaced by: `HUB1` private, isolated, labelled; non-isolated machines of the user's in the org named, since their in-machine token acts as the user), the hub never `Exec`s on itself (also a code guard: the hub's fleet code never acts on an `aura.role=hub` machine, and the orphan sweep skips it), backups the fleet key can't touch (private machine), and what is left if the `org`-key fence fails live.
- §4 and §13: hubs are a `keyed_rows` table (code 52) already served by aura-api; the "deploy the migration" to-do is reworded as done.

## Entry P6a-1: the doc, the hub's own user, `--cloud`

- Doc changes above, plus §2's diagram, §5, P6a, §10, §12 (C24, C27, C29, C30 rewritten, new rows) and §13's user steps.
- `hub_host.rs`: system user `aura-hub` (no sudo), unit with `User=aura-hub`, hardening lines, `ExecStart` with `--cloud`, `0700` data folder; tests for the unit and install script.
- `aura hub serve --cloud` (`HubMode::Cloud` in `SessionOptions`), refused in a build with `local-shell`.
- The channel repo clone (`event_loop/channels/repo_setup/git.rs`) runs git with hooks, fsmonitor and submodule recursion off.

## Entry P6a-2: cloud-hub mode in the event loop

- The mode reaches the event loop (`AgentHub`). In cloud mode: a new channel's coordinator is a cloud member, placed before its first turn through the existing `start_in_cloud` path; `start_work` refuses to run any agent here (the chokepoint), leaving it waiting with the reason; `/local`, `AURA_COORDINATOR_HOST=local`, `local/*` models, the local terminal and a local `!command` are refused with "This hub is in the cloud; it runs no agents itself"; no merge queue processor starts and the runner's Stop and `/local` on the queue are refused.
- Tests with the fake provider for each of the above.

## Entry P6a-3: activation and the live attempt

- Device-side activation code against the fake provider: create `HUB1` private, isolated, `aura.role=hub`; install the unit; read back the unit, `sudo -l -U aura-hub` and the build's features; refuse otherwise.
- Live on boxd: this machine has no boxd key (agents' machines never get one), so the live run stops there; the report names exactly what the user must give. Any test machine created is destroyed.

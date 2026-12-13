---
name: aura-api makes a cloud hub (private holders, keyless hub)
overview: Let aura-api accept a build from a private holder its own boxd account owns (aura-api's BOXD_API_KEY becomes that account's member key), and make the hub without a boxd key of its own, so the desktop's flip to cloud gets past HUB_BUILD_REFUSED and the CreateApiKey refusal.
created_at: 2026-12-13T03:58:55Z
author: f3b7ea6674bbe5d680c3e48d765deddc327e7ddef33203272bdb166e05f539e4
model: claude/claude-opus-5-5
machine: aura-rus915-f3b7
todos:
- id: admit
  content: Accept private holders of aura-api's account, refuse shared/foreign; update fake
  status: pending
- id: keyless
  content: 'Make the hub without a boxd key: Key step writes machine file only; drop rotation, key clean-up, trait key calls'
  status: pending
- id: harness
  content: Harness NO_HUB_KEY message + test
  status: pending
- id: tests
  content: Update and add aura-api tests; run cargo test/clippy for aura-api and aura-app
  status: pending
- id: docs
  content: Record C33/C34 in docs/aura-in-the-cloud.md, changelog entries
  status: pending
- id: ship
  content: git_ship
  status: pending
- id: vercel
  content: Settle the Vercel BOXD_API_KEY swap (do it or hand exact steps to the user)
  status: pending
---

# aura-api makes a cloud hub (private holders, keyless hub)

Let aura-api accept a build from a private holder its own boxd account owns (aura-api's BOXD_API_KEY becomes that account's member key), and make the hub without a boxd key of its own, so the desktop's flip to cloud gets past HUB_BUILD_REFUSED and the CreateApiKey refusal.

## Todos

- [ ] Accept private holders of aura-api's account, refuse shared/foreign; update fake
- [ ] Make the hub without a boxd key: Key step writes machine file only; drop rotation, key clean-up, trait key calls
- [ ] Harness NO_HUB_KEY message + test
- [ ] Update and add aura-api tests; run cargo test/clippy for aura-api and aura-app
- [ ] Record C33/C34 in docs/aura-in-the-cloud.md, changelog entries
- [ ] git_ship
- [ ] Settle the Vercel BOXD_API_KEY swap (do it or hand exact steps to the user)

<!-- end of generated header: edit below -->

## Context

RUS912's live run (`repos/aura-harness/docs/aura-in-the-cloud.md` §13) stopped at two boxd refusals. The coordinator decided both: aura-api's `BOXD_API_KEY` becomes a `member` key of the boxd account whose desktop holds the builds, and the hub is made without a boxd key of its own. Work starts on branch `aura/cloud-hub-flip-live-check-41dc607e` (q1636) merged in.

## Cause A: private holders of aura-api's own account

- `cloud_hubs/admit.rs`: a holder is accepted when aura-api's key sees it, it is **private** (boxd shows a private machine only to its owner, so seeing it proves the account owns it; an org admin sees only a billing line) and it carries `aura.role=build-provider` or `queue-runner`. A shared holder is refused: boxd's `GetVm` names no owner, so a shared machine may be any org member's. A holder the key can't see is refused, named as another account's.
- The build identity checks stay as they are: `CloudBuildSource::check`, the holder's domain read from boxd, sha256 on the machine.
- The fake (`cloud_hubs/fake.rs`) models the member key: it reaches its own private machines and the org's shared ones, and another account's private machines are refused. `FakeBoxd::holder` becomes private, as desktops make them.

## Cause B: no hub key

- `Step::Key` (kept on the wire as `key`) now only writes the hub's `machine` file; nothing is minted, fenced or written to `boxd.key`. `give_key`, the fence check, `mint_refusal` and `HUB_KEY_LIFETIME` go.
- Key rotation goes (`key_minted_at_ms`, `KEY_REFRESH_AFTER_MS`), so a keyless ready hub isn't refreshed and restarted on every flip.
- Clean-up no longer lists or deletes boxd keys (boxd refuses key management to API keys, which would leave clean-up stuck).
- The `Boxd` trait drops `mint_key`, `keys_named`, `delete_key`, `as_key`; gRPC client and fake follow.
- Harness: the hub's `NO_HUB_KEY` message (`aura-app` `cloud_mode/boxd_key.rs`) says the hub is made without a key of its own for now and places no machines, instead of pointing at `aura cloud activate`. That is the clear failure wherever a hub would need a key.
- User rules unchanged: the hub gets only a grant for its own key; no service key or `DATABASE_URL`.

## Tests (fail without the fix)

- A private build provider of the account is accepted and the hub is made.
- A shared holder and another account's private holder are refused, making nothing.
- A make mints no key and writes no `key-file`, but does write the `machine` file.
- A ready hub on the current build months later isn't touched.
- The harness message test.

## Docs and changelogs

- New decisions C33 (member key, private holders) and C34 (keyless hub) in §12; C28 and C32 marked as changed; §13 updated with the Vercel step.
- `repos/aura-api/changelog.d/` and `repos/aura-harness/changelog.d/` entries.

## Vercel key

No member found so far has Vercel access or the boxd key; replies from RUS916/RUS917 pending. If none, hand the exact dashboard steps to the user.

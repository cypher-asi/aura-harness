---
name: 'Hub serve loose ends: doc rows and door owner tests'
overview: 'Close the three leftovers from q1577: mark the §5 gap row fixed, correct the stale `session_id` wording, and test where the hub door''s owner comes from in each mode.'
created_at: 2026-12-12T07:57:59Z
author: c801be084327b864ee996b4b82abfea2c5638fcd192a4718309b21fe63f91e96
model: claude/claude-opus-5-5
machine: aura-rus876-c801
todos:
- id: docs
  content: Mark the cloud-isolation §5 row fixed by q1577 and correct the session_id wording in aura-in-the-cloud.md and aura-api README
  status: pending
- id: tests
  content: Extract door_owner in runner/hub.rs and add cloud/desktop owner tests
  status: pending
- id: ship
  content: Run tests, clippy, fmt, changelog entries, git_ship
  status: pending
---

# Hub serve loose ends: doc rows and door owner tests

Close the three leftovers from q1577: mark the §5 gap row fixed, correct the stale `session_id` wording, and test where the hub door's owner comes from in each mode.

## Todos

- [ ] Mark the cloud-isolation §5 row fixed by q1577 and correct the session_id wording in aura-in-the-cloud.md and aura-api README
- [ ] Extract door_owner in runner/hub.rs and add cloud/desktop owner tests
- [ ] Run tests, clippy, fmt, changelog entries, git_ship

<!-- end of generated header: edit below -->

## Docs

- In `repos/aura-harness/docs/cloud-isolation.md` §5.5, the row for `aura hub serve --listen` needing a zID session gets marked fixed by q1577 (commit 59f3f43f1). A cloud hub now takes its door owner from its grant.
- aura-api's `hubs::decide` stores the `session_id` from the token of whoever called `POST /v1/hub`, never the one in the body. `POST /v1/hub` only takes a user's zID token, so a cloud hub can't register itself: the device registers it (`aura-hub-client` `DeviceApi::register`) and the hub then beats with its hub token. In `repos/aura-harness/docs/aura-in-the-cloud.md`, around lines 269 and 273, the text becomes "the zID session that registered the row". The same stale phrase in `repos/aura-api/README.md` line 217 gets the same fix, plus a changelog entry for aura-api.

## Tests

- In `crates/surface/aura-cli/src/runner/hub.rs`, move the owner choice out of `hub_door` into a pure function, `door_owner(grant_user, zid_identity)`. The grant's user wins (cloud), otherwise the zID identity (desktop), otherwise an error telling the user to sign in.
- Unit tests in the same module cover each case: in cloud mode the owner comes from the grant even when a zID identity is present, in desktop mode it comes from the zID session, and a desktop hub with no session is refused.
- `aura cloud activate` and its files stay untouched (RUS872 is working there).

## Checks

Run `cargo test -p aura-cli runner::hub`, then clippy on aura-cli, fmt, and the file size script. Ship it through the merge queue.

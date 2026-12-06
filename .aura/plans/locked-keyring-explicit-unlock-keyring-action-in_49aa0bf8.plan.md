---
name: 'Locked keyring: explicit Unlock keyring action instead of a blocked startup'
overview: When the OS keyring is locked at startup, the app opens in a "keyring locked" state and doesn't fail. It makes no new key, and an explicit Unlock keyring action is the only thing that shows the OS unlock prompt. The prompt runs on the `aura-keyring` thread, and the sealed store and sessions then open without a restart.
created_at: 2026-12-05T20:42:36Z
author: f891fbe52bea135e89ffbab0411ff176adc3755da3b55ca4e8799af5f5a6371d
model: claude/claude-opus-5-5
machine: aura-rus490-f891
todos:
- id: base
  content: Merge origin/aura/keyring-reads-freeze-the-app-rus473 into the branch (or pull main if it landed)
  status: pending
- id: auth-unlock
  content: 'aura-auth: Job::Unlock, Backend::unlock per platform, UNLOCK_TIMEOUT, AuthError::KeyringLocked, unlock_keyring APIs, Vault::forget_kept, testing::FakeKeychain, tests'
  status: pending
- id: ui-event
  content: 'aura-ui: UiEvent::UnlockKeyring (make room in event.rs) and NoticeKind::Keyring'
  status: pending
- id: terminal-slash
  content: 'aura-ui-terminal: /unlock-keyring slash command, menu entry, test'
  status: pending
- id: store-locked
  content: 'aura-app local_store: KeyringLocked error, StoreOpening/LockedStore/try_open/open_or_locked, KeySource::unlock, tests'
  status: pending
- id: session-gate
  content: 'aura-app session: keyring_gate, SessionTask Running/Gated, start refactor into open_session, tests'
  status: pending
- id: loop-unlock
  content: 'aura-app event loop: route UnlockKeyring to a mid-session unlock handler'
  status: pending
- id: docs
  content: Docs (architecture, configuration, slash list) and changelog entry
  status: pending
- id: checks-ship
  content: fmt, clippy -D warnings, crate tests, check_file_size.sh, then git_ship
  status: pending
---

# Locked keyring: explicit Unlock keyring action instead of a blocked startup

When the OS keyring is locked at startup, the app opens in a "keyring locked" state and doesn't fail. It makes no new key, and an explicit Unlock keyring action is the only thing that shows the OS unlock prompt. The prompt runs on the `aura-keyring` thread, and the sealed store and sessions then open without a restart.

## Todos

- [ ] Merge origin/aura/keyring-reads-freeze-the-app-rus473 into the branch (or pull main if it landed)
- [ ] aura-auth: Job::Unlock, Backend::unlock per platform, UNLOCK_TIMEOUT, AuthError::KeyringLocked, unlock_keyring APIs, Vault::forget_kept, testing::FakeKeychain, tests
- [ ] aura-ui: UiEvent::UnlockKeyring (make room in event.rs) and NoticeKind::Keyring
- [ ] aura-ui-terminal: /unlock-keyring slash command, menu entry, test
- [ ] aura-app local_store: KeyringLocked error, StoreOpening/LockedStore/try_open/open_or_locked, KeySource::unlock, tests
- [ ] aura-app session: keyring_gate, SessionTask Running/Gated, start refactor into open_session, tests
- [ ] aura-app event loop: route UnlockKeyring to a mid-session unlock handler
- [ ] Docs (architecture, configuration, slash list) and changelog entry
- [ ] fmt, clippy -D warnings, crate tests, check_file_size.sh, then git_ship

<!-- end of generated header: edit below -->

## Where things stand

RUS473's branch `aura/keyring-reads-freeze-the-app-rus473` (commit `bd7eeb4976`, not on main yet) moves every keyring call onto one `aura-keyring` thread with a 5s limit. On Linux it uses a kept Secret Service session whose prompt limit is 0, so a locked keyring returns `KeyringError::Locked`. The local store's key is read through `KeychainSecret::read` → `SecretSlot::read_answered`, which turns that into `AuthError::CredentialKeyring(String)`. `KeySource::load` then flattens it into `LocalStoreError::Key`. For a sealed store, `local_store::open` fails, `session::start` fails, and the app exits.

I build on that branch. The first step merges `origin/aura/keyring-reads-freeze-the-app-rus473` into my branch, or pulls main if it has landed by then. I merge rather than rebase, so the history still lines up once it lands.

## aura-auth: one unlock path, everything else prompt-free

- `os_keyring/worker.rs` gets `Job::Unlock { deadline, limit, reply }`. The `Backend` trait gets `fn unlock(&mut self, limit: Duration)`. `Keyring::unlock()` uses the same thread, the same deadline and skip-if-abandoned rules, and the same `Reply::wait` (which uses `block_in_place` on a multi-thread runtime). Its limit is `UNLOCK_TIMEOUT` (60s). While the prompt is up, other callers get `Busy` after 5s and don't queue behind it.
- `secret_service.rs` unlocks over a **separate, short-lived** connection with a prompt limit of `limit` seconds. It unlocks the default collection if it is locked, then calls `unlock_all` on any locked items with `service=aura`. A dismissed or timed-out prompt maps to `Locked`. The kept session stays at prompt limit 0, so reads, saves and deletes still never prompt.
- `native.rs` (macOS, Windows) returns `Ok(())` from unlock. `none.rs` returns `NoStorage`.
- The fake keyring (`fake.rs`) records an `unlock` call, respects `hold`, and clears `locked` unless `refuse_unlock` is set. It is compiled in (not `cfg(test)`).
- New `AuthError::KeyringLocked(String)` and `AuthError::is_keyring_locked()`. `read_answered` maps `KeyringError::Locked` (with no fallback-file error) to it. The `Locked` message now names the Unlock keyring action.
- Public API:
  - `KeychainSecret::unlock_keyring()`, which unlocks the keyring that secret lives in.
  - `aura_auth::unlock_keyring()`, which unlocks the system keyring.
  - `Vault::forget_kept()`, which drops the kept zOS session and tokens and bumps `zos_generation`.
  - A `#[doc(hidden)] pub mod testing` with `FakeKeychain`: `new`, `secret(user, fallback)`, `lock`, `refuse_unlock`, `entry`, `calls`. aura-app tests use it to build a `KeySource::Keychain` over a fake keyring.
- Tests in `os_keyring/tests.rs` and `vault/tests/keyring.rs`:
  - Reads and saves while locked never call unlock.
  - Unlock runs on the keyring thread and is bounded by its limit (a held fake leads to `TimedOut`).
  - Calls during a long unlock get `Busy`.
  - After an unlock, reads succeed.
  - A locked read of a `KeychainSecret` is `is_keyring_locked()`, never `Ok(None)`.

## aura-ui and the terminal/desktop App: the visible action

The desktop paints the terminal App's cells and uses the same slash handling. So an action added to the App works in both UIs.

- `aura-ui` gets `UiEvent::UnlockKeyring`. `events/event.rs` is at the 500-line limit, so I make room by joining two-line doc comments that fit in 100 columns (for example `CycleApproval`'s). I don't split the enum.
- `NoticeKind::Keyring` gets the label `Keyring` and the prefix `Keyring: `, so the notices read clearly in both chats.
- `aura-ui-terminal`:
  - `/unlock-keyring` (alias `/unlock`) in `app/slash/session.rs` sends `UiEvent::UnlockKeyring`.
  - The slash menu gets the entry "Unlock keyring: show the OS keyring's unlock prompt".
  - A test in `app/tests/slash_commands.rs` covers it.
- I don't add a new `UiCommand`. The session uses the existing labelled system notices plus `SetStatus("Keyring locked")`.

## aura-app local store: locked is a state, not a failure

- New `LocalStoreError::KeyringLocked { db, location, detail }` (not fatal) and `is_keyring_locked()`. `KeySource::load` maps a locked `AuthError` to it. `KeySource` derives `Clone` and gains `unlock()`, which calls the keychain's `unlock_keyring`; the file source returns `Ok`.
- New `local_store/locked.rs`:
  - `enum StoreOpening { Open(Arc<RocksStore>), Locked(LockedStore) }`.
  - Blocking `try_open(data_dir, db_path, keys)` holds the preparation lock only for the attempt.
  - Async `open_or_locked(data_dir, db_path)`.
  - `LockedStore::{reason, unlock_and_open, unlock_and_open_blocking}`: unlock first, then take the lock and run `open_with` again.
- `open` keeps its signature for `aura -p` and the perf tests. A locked keyring is still an error there, now with the clearer message.
- The invariant holds: `open_sealed` returns at `keys.load()?`, so a locked keyring never reaches `keys.create()`. A store that isn't sealed yet keeps today's path (it opens unencrypted and sealing retries on the next start).
- Tests in `local_store/tests/locked.rs`, using `FakeKeychain`:
  - Seed a sealed store, then lock the keyring: `try_open` returns `Locked`, there is no `save` after the lock, no `.aura-store-key` exists, and the entry is unchanged.
  - `unlock_and_open_blocking` opens the store and the seeded data reads back.
  - A refused unlock stays `KeyringLocked`.
  - An unsealed store with a locked keyring opens unencrypted and no key is made.

## aura-app session: start now, open after the unlock

- `session::start` creates the channels and the data dir, then calls `open_or_locked`:
  - `Open(store)` runs `open_session(args, mode, store, ui_rx, cmd_tx)`, today's `open_workspace`, `agent_side`, `build_hub` and `launch` with the store passed in.
  - `Locked(locked)` returns a `UiSession` right away, with a gated task.
- New `session/keyring_gate.rs`, with `wait_for_unlock(&LockedStore, &mut events, &commands, &quit) -> Option<Arc<RocksStore>>`:
  - It sends the `Keyring:` notice and the status.
  - A `UserMessage` gets a warning to unlock first.
  - `UnlockKeyring` runs `unlock_and_open` (off the runtime, under `select!` with `quit`), and says "Unlocking…", then "Unlocked" or "Still locked: <reason>".
  - `Quit` or a closed channel returns `None`.
  - `PowerStop` replies `PowerProgress` with `Stopped { unfinished: 0, check: Skipped }` and returns `None`.
  - Other errors (wrong key and similar) are shown and the gate keeps waiting.
  - `spawn` chains the gate into `open_session`, clears the status, and reports a failed open with `ShowError`.
- `session/task.rs`: the existing fields become `Running`. `SessionTask` wraps `enum State { Running, Gated { quit, opening: JoinHandle<Result<Option<Running>>> } }`. `finish` on a gated task cancels `quit`, joins the task within `FINISH_GRACE` (and aborts it after), then finishes the `Running` it got back, if any. Callers only use `finish`, so the CLI and desktop don't change. I update the helper in `task/tests.rs`.
- Tests in `session/keyring_gate/tests.rs`, using `FakeKeychain` and a seeded sealed store:
  - The locked notice arrives, and a message gets a warning.
  - `UnlockKeyring` opens the store (the data reads back), the fake shows exactly one `unlock` and no new `save`, and events after that are still on the receiver.
  - A cancelled `quit` ends the gate with `None`, and a gated `SessionTask::finish` returns `Ok` promptly.

## aura-app event loop: unlocking mid-session

`domain_of` routes `UnlockKeyring` to `Domain::Account`. A new handler in `ui_events/keyring.rs` runs `aura_auth::unlock_keyring` on `spawn_blocking`. On success it calls `state.auth.vault().forget_kept()` and sends the account state again, the way sign-in does. It then says "Keyring: Unlocked". A failure is reported as still locked. This covers a store keyed from a file while sign-ins sit in a locked keyring. `event_loop/auth.rs` is at 493 lines, so it doesn't grow.

## Decisions

- **Unlock limit is 60s, not 5s.** The unlock uses the same thread, the same deadline and skip rules, and the same `Busy` guard, but a person has to type a password into the prompt, which 5s doesn't allow. Every other call keeps the 5s limit.
- **The action is `/unlock-keyring` plus a slash-menu entry named "Unlock keyring", announced by a `Keyring:` notice and the status line.** Both UIs share it. A clickable button inside the notice can follow; links with a custom scheme aren't clickable in the chat today.
- **`aura -p` and `aura db verify` never prompt.** They fail with the locked message that names the action.
- **A store not sealed yet, with a locked keyring, keeps today's path.** It opens unencrypted and seals on a later start. No key is ever made while the keyring is locked.

## Docs, changelog, checks

- `docs/architecture.md`, aura-auth paragraph: the keyring thread, and unlock as the only path that prompts.
- `docs/configuration.md`, `AURA_STATE_KEY_FILE` row: what happens when the keychain is locked at start.
- The slash-command list in the docs, wherever `/whoami` is listed: add `/unlock-keyring`.
- The decisions go in the module docs of `os_keyring/mod.rs` and `local_store/locked.rs` too.
- Changelog: `repos/aura-harness/changelog.d/locked-keyring-explicit-unlock-action-in-rus490.md`.
- Run from `repos/aura-harness`: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test -p aura-auth -p aura-ui -p aura-ui-terminal -p aura-app`, then `bash scripts/check_file_size.sh`. Then `git_ship`.

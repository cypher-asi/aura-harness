---
name: Keyring calls off the runtime, time-limited and prompt-free
overview: Move every OS keyring call in aura-auth onto one dedicated thread that keeps a single encrypted, prompt-free Secret Service session, give each call a 5s limit with a contextful error, coalesce concurrent reads, and make callers fall back instead of hanging.
created_at: 2026-12-05T20:16:26Z
author: a4ba242738a85097d4fabedb8719fa777f39540e27b6ae84c366b2fc92be3817
model: claude/claude-opus-5-5
machine: aura-rus473-a4ba
todos:
- id: deps
  content: Workspace and aura-auth Cargo changes (dbus-secret-service crypto-rust, target-specific keyring), install cargo-hakari, regenerate workspace-hack
  status: pending
- id: os-keyring
  content: 'Add vault/os_keyring: Keyring handle, worker thread, Reply wait with block_in_place, read coalescing, Busy fast-fail, expired-job skip'
  status: pending
- id: backends
  content: Secret Service backend (Dh, prompt timeout 0, one reused session, reconnect once, locked = Locked) and native keyring backend for macOS/Windows
  status: pending
- id: slot
  content: 'Rework SecretSlot on Keyring: file-first reads, Unanswered(reason), save fallback on unavailable, read_answered strict on Locked; split file helpers if needed'
  status: pending
- id: vault
  content: Vault keyring field, with_keyring for tests, stale-while-refresh zOS session with generation guard; KeychainSecret on Keyring::system
  status: pending
- id: tests
  content: 'Tests: hung keyring heartbeat + timeout, shared read, Busy and skipped save, locked not absent, manager Unavailable, stale zOS session'
  status: pending
- id: checks
  content: fmt, clippy -D warnings, aura-auth and aura-app local_store tests, check_file_size.sh
  status: pending
- id: ship
  content: Changelog fragment and git_ship
  status: pending
---

# Keyring calls off the runtime, time-limited and prompt-free

Move every OS keyring call in aura-auth onto one dedicated thread that keeps a single encrypted, prompt-free Secret Service session, give each call a 5s limit with a contextful error, coalesce concurrent reads, and make callers fall back instead of hanging.

## Todos

- [ ] Workspace and aura-auth Cargo changes (dbus-secret-service crypto-rust, target-specific keyring), install cargo-hakari, regenerate workspace-hack
- [ ] Add vault/os_keyring: Keyring handle, worker thread, Reply wait with block_in_place, read coalescing, Busy fast-fail, expired-job skip
- [ ] Secret Service backend (Dh, prompt timeout 0, one reused session, reconnect once, locked = Locked) and native keyring backend for macOS/Windows
- [ ] Rework SecretSlot on Keyring: file-first reads, Unanswered(reason), save fallback on unavailable, read_answered strict on Locked; split file helpers if needed
- [ ] Vault keyring field, with_keyring for tests, stale-while-refresh zOS session with generation guard; KeychainSecret on Keyring::system
- [ ] Tests: hung keyring heartbeat + timeout, shared read, Busy and skipped save, locked not absent, manager Unavailable, stale zOS session
- [ ] fmt, clippy -D warnings, aura-auth and aura-app local_store tests, check_file_size.sh
- [ ] Changelog fragment and git_ship

<!-- end of generated header: edit below -->

## What happens today

`aura-auth` reads and writes secrets through `SecretSlot` (`crates/auth/aura-auth/src/vault/slot/mod.rs`), which calls `keyring::Entry::get_password` / `set_password` / `delete_credential` straight on whatever thread asked. `AuthManager` calls it from async fns (`stored_tokens` inside `credential_when`, and `identity()`/`owner()` through `Vault::zos_session`, which re-reads every 30s), so the call runs on tokio worker threads.

The `keyring` 3.6 Secret Service backend (`sync-secret-service`, no crypto feature) opens a new D-Bus connection and a **plain** session for every call, and when a matching item is locked it calls `item.unlock()`, which goes through `dbus-secret-service`'s `SecretService::connect` with no prompt limit: it waits up to `ONE_YEAR_SECONDS` for the prompt. After a gnome-keyring-daemon restart the login keyring is locked, every reader parks on a worker thread, the runtime heartbeat stops and the watchdog exits with 75. `keyring` exposes no way to set the prompt limit or reuse a session, so the Linux backend has to talk to `dbus-secret-service` directly.

## The new keyring layer

A new module `crates/auth/aura-auth/src/vault/os_keyring/` (not named `keyring`, to avoid clashing with the crate path) owns every keyring call:

- `mod.rs`: the `Keyring` handle (cheap `Clone`, `Arc` inside), `KeyringError`, `KEYRING_TIMEOUT = 5s`, `Keyring::system()` (a `OnceLock` that lazily starts the platform backend) and `#[doc(hidden)] pub(crate) Keyring::spawn(make_backend, timeout)` for tests. Methods: `read(user) -> Result<Option<String>, KeyringError>`, `save(user, secret)`, `delete(user)`.
- `worker.rs`: one OS thread named `aura-keyring` that receives typed jobs (`Read`, `Save`, `Delete`) on an `mpsc` channel and runs them one at a time against a `Backend` built **on that thread** by a factory closure (so the D-Bus connection never needs `Send`). Each job carries its deadline; a job whose deadline has passed before the worker reaches it is completed with `TimedOut` and not run, so a save the caller already gave up on (and wrote to the file) never lands late. The worker records when its current job started.
- `reply.rs`: `Reply<T>`, a `Mutex<Option<Result<T, KeyringError>>>` plus `Condvar`, shared by every waiter. The wait helper waits until the deadline; when it is called on a multi-thread tokio runtime it wraps the wait in `tokio::task::block_in_place`, so the runtime moves its other tasks to another worker and the heartbeat keeps running. On a current-thread runtime or a plain thread it waits directly (still bounded by 5s).
- `secret_service.rs` (`cfg(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd"))`): the backend on `dbus-secret-service` with `crypto-rust`. It connects with `SecretService::connect_with_max_prompt_timeout(EncryptionType::Dh, 0)` — an encrypted session, and a prompt limit of 0 so any operation that would need a prompt fails at once with `Error::Prompt` before a prompt is shown. It keeps that one connection and session for the life of the process; on a D-Bus error from a reused connection (the daemon restarted) it reconnects and retries once. It searches with the attributes `keyring` 3 wrote (`service=aura`, `username=<user>`, `target=default`) and creates with those plus `application=rust-keyring`, so existing entries keep working. A match that exists only among the locked results is `Locked`; it never calls `unlock`. A locked default collection on save is `Locked`.
- `native.rs` (`cfg(any(target_os = "macos", target_os = "windows"))`): the existing `keyring::Entry` calls behind the same `Backend` trait, with `NoStorageAccess` mapped to `KeyringError::NoStorage` as today. Other targets get a backend that always answers `NoStorage`.
- `tests.rs`: the fake backends and tests listed below.

```rust
pub(crate) trait Backend {
    fn read(&mut self, user: &str) -> Result<Option<String>, KeyringError>;
    fn save(&mut self, user: &str, secret: &str) -> Result<(), KeyringError>;
    fn delete(&mut self, user: &str) -> Result<(), KeyringError>; // Ok when absent
}

#[derive(Debug, Clone, thiserror::Error)]
pub(crate) enum KeyringError {
    Locked,                       // needs an unlock prompt: unavailable for now
    Unavailable(String),          // no Secret Service / no D-Bus right now
    TimedOut { after: Duration }, // this call passed its limit
    Busy { for_: Duration },      // an earlier call has hung past the limit
    NoStorage(String),            // macOS/Windows: no keychain, as today
    Failed(String),               // anything else
}
```

**Shared reads.** `Keyring` keeps a map from entry name to the in-flight `Arc<Reply<Option<String>>>`. A read for an entry that is already in flight joins it instead of queueing another; the worker completes the reply and then removes the map entry. Saves and deletes are never merged.

**Fast failure while hung.** If the worker's current job started more than the limit ago, a new save, delete, or read of another entry returns `Busy` at once instead of queueing behind it for another 5s.

## How the slot and its callers handle the answers

`SecretSlot` holds `Option<(Keyring, String)>` instead of `Option<String>`, and the retry loops with `std::thread::sleep` go away (the backend does its own reconnect-and-retry on the keyring thread). `Read::Unanswered` carries a reason string so callers can say what failed, for example `keyring error: reading aura/claude:abc: the OS keyring did not answer within 5s`.

- **Reads look at the fallback file first when it exists.** Every keyring save deletes the file, so when the file exists it is the newest copy. This keeps a save that fell back to the file (keyring locked) from being shadowed by an older keyring entry once the keyring is unlocked again, so a rotated refresh token is never lost. A file that exists but can't be opened is logged and the keyring is asked.
- `read()`: file, then keyring; `Ok(None)` is `Absent`, any error is `Unanswered(reason)`.
- `read_answered()` (used by `KeychainSecret`, the local store's key): only `NoStorage` counts as "no keyring, so no file means no secret". `Locked`, `Unavailable`, `TimedOut`, `Busy` and `Failed` are errors. This matters: a locked keyring must never make the app think the store key is missing and create a new one.
- `save()`: on success delete the file (logging a failure instead of ignoring it). On `Locked`, `Unavailable`, `TimedOut`, `Busy` or `NoStorage`, warn and write the sealed fallback file, as the `NoStorageAccess` path does today. `Failed` stays an error.
- `clear()`: unchanged in shape: keyring delete errors are logged and the file is removed.

In `vault/mod.rs`, `Vault` replaces `use_keyring: bool` with `keyring: Option<Keyring>` (plus whether the seal key file may come from the environment, true only for `default_location`). `Vault::default_location` uses `Keyring::system()`; a `#[doc(hidden)] pub(crate) fn with_keyring(root, keyring)` exists for tests. `keychain.rs` builds its slot with `Keyring::system()`.

**The zOS session is served stale while it refreshes.** `zos_session()` is called on every `owner()`, from async tasks and the UI loop. When the kept value is older than `ZOS_SESSION_TTL` and the vault uses a keyring, it returns the kept value immediately and starts one background refresh on a short-lived thread (a `zos_refreshing` flag in `Kept` makes sure only one runs). A `zos_generation` counter bumped by `save_zos_session` and `clear_zos_session` stops a refresh that started before a sign-in or sign-out from writing back the old value. Only the very first read waits (at most 5s); an unanswered first read returns `None` without caching, as today. File-only vaults keep reading inline.

Callers already handle the errors: `AuthManager::stored_tokens` turns a vault error into `ProviderError::Unavailable("… try again")`, and `zos_session` keeps the previous value when the keyring does not answer. No change is needed in `aura-app` code; its store-key open now fails with a clear "the OS keyring is locked" message instead of waiting on a prompt.

## Dependencies

- In `repos/aura-harness/Cargo.toml`, drop `sync-secret-service` from the workspace `keyring` features and add `dbus-secret-service = { version = "4.1", features = ["crypto-rust"] }`. This is the equivalent of turning on `keyring`'s `crypto-rust`: it is the same flag on the same library `keyring` used underneath.
- In `crates/auth/aura-auth/Cargo.toml`, make `keyring` a dependency only for `cfg(any(target_os = "macos", target_os = "windows"))` and `dbus-secret-service` only for the Secret Service targets.
- Install `cargo-hakari` (`cargo install cargo-hakari --locked`; it is not on this machine) and run `cargo hakari generate && cargo hakari manage-deps` from `repos/aura-harness`.

## Tests

All in `aura-auth`, with fake backends built in `os_keyring/tests.rs`:

- **A hung keyring does not stop the runtime.** On `#[tokio::test(flavor = "multi_thread", worker_threads = 1)]`, a backend that blocks until the test releases it, a keyring with a short limit (around 300ms), a heartbeat task counting ticks and a spawned task calling `Vault::read_tokens`. The heartbeat keeps counting while the read waits (with one worker, it could only do so because the wait gave the worker up), and the read returns `AuthError::CredentialKeyring` saying the keyring did not answer in time.
- **Readers share one read.** Eight threads read the same entry while the backend is held. The test waits until all eight are waiting (a test-only waiter count on the reply, used only to synchronise), then releases. The backend saw one read and every thread got the same value.
- **Hung keyring fails fast, and stale saves don't land.** After one call times out with the backend still stuck, a save of another entry returns `Busy` and writes the fallback file. After release, the backend never saw that save.
- **Locked is unavailable, not absent.** A backend answering `Locked`: `read_answered` is an error (not `Ok(None)`), `save` writes the fallback file, and the next read returns the file's value without asking the keyring.
- **Manager callers get the timeout.** In `manager/tests/keyring_timeout.rs` (plus a `mod` line), `inference_credential_for` against a hung keyring returns `ProviderError::Unavailable` naming the timeout.
- **Stale zOS session is served while it refreshes.** With a hung backend, an aged kept session (a `#[cfg(test)]` helper that backdates it) is returned at once; after release a later read shows the new value.
- Existing slot and vault tests change `Read::Unanswered` equality checks to `matches!`.

## Checks and shipping

From `repos/aura-harness`: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-auth`, `cargo test -p aura-app local_store` (the store key reader), and `bash scripts/check_file_size.sh`. If `slot/mod.rs` nears 500 lines, move its file helpers (`save_to_path`, `load_from_path`, `atomic_write_private`, `open_private_for_write`, `tmp_path_for`) into `slot/file.rs`. The changelog entry goes in `repos/aura-harness/changelog.d/keyring-reads-freeze-the-app-rus473.md` under `Fixed` and `Security`. Work stays on the current branch `aura/keyring-reads-freeze-the-app-rus473` and lands with `git_ship`. No UI files are touched, so nothing overlaps with RUS471 or RUS472.

## Decisions

- **No unlock prompt anywhere, including the store key at startup.** Before, a locked keyring at startup showed a prompt. Now opening a sealed local store fails with a clear "the OS keyring is locked" error until the keyring is unlocked. This follows the assignment as written. It may matter for autologin desktops, where gnome-keyring starts locked. An explicit "unlock keyring" action is the follow-up if that hurts.
- **A save to an unavailable keyring falls back to the sealed file**, and reads look at that file first, instead of failing. That keeps rotated refresh tokens.
- **Daemon crash.** Sessions are now DH-encrypted, and the process holds one Secret Service session instead of opening a new connection and plain session on every call. That removes the churn the vault docs already blamed for gnome-keyring-daemon aborts. It is likely to address the crash, but not proven.

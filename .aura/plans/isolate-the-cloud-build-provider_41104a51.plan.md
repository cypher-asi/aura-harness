---
name: Isolate the cloud build provider
overview: Builds on the build provider and the merge queue runner run as a separate user in a systemd sandbox with a cleared environment, no network, no sudo and no access to the cache; the node fetches sources first, attests every record with a key the build can't reach, and the hub adopts only attested builds. The provider gets its own contents:read token, the source delta refuses secret-looking files, and the provider's git blocks repository hooks.
created_at: 2026-12-11T02:24:23Z
author: 6e8328bad67e37225319f6ee0f383cb18481ca1bdf2fb077db3368bd94b037a5
model: claude/claude-opus-5-5
machine: aura-rus837-6e83
todos:
- id: jail
  content: 'build_cache/jail.rs: Jail with Systemd and Unconfined launchers, provisioning, fetch and build steps, env allowlist, safe output read, toolchain parse; unit tests'
  status: pending
  phase: 'Phase 1: Isolation'
- id: publisher
  content: 'publish.rs and publish_request.rs: node source clone outside home, synthetic delta commit, lanes, run through the jail, L2 git flags; aura-node opens Publisher with Jail::system; tests'
  status: pending
  phase: 'Phase 1: Isolation'
- id: attest
  content: build_cache/attest.rs, attest-key in CacheStore, attestation on every kept record, CacheIndex::attested, node lookups; hub adopt.rs and adopt_provider.rs check it; tests
  status: pending
  phase: 'Phase 2: Attestation'
- id: read-token
  content: RepoTokens::mint_read (App and fake), repo_read_secret, RepoSync::reader and tick, provider plan and claim use it, detach_secrets on boxd and fake; tests
  status: pending
  phase: 'Phase 3: Read-only token'
- id: l1
  content: delta::is_secret_name; request_source refuses, delta_apply refuses; tests
  status: pending
  phase: 'Phase 4: L1'
- id: docs
  content: Module docs, docs/aura-in-the-cloud.md, docs/merge-queue-runner.md, changelog.d entry
  status: pending
  phase: 'Phase 5: Ship'
- id: ship
  content: Manual systemd jail check on this machine, fmt, clippy, tests, file-size and hakari checks; git_ship
  status: pending
  phase: 'Phase 5: Ship'
---

# Isolate the cloud build provider

Builds on the build provider and the merge queue runner run as a separate user in a systemd sandbox with a cleared environment, no network, no sudo and no access to the cache; the node fetches sources first, attests every record with a key the build can't reach, and the hub adopts only attested builds. The provider gets its own contents:read token, the source delta refuses secret-looking files, and the provider's git blocks repository hooks.

## Todos

- [ ] build_cache/jail.rs: Jail with Systemd and Unconfined launchers, provisioning, fetch and build steps, env allowlist, safe output read, toolchain parse; unit tests
- [ ] publish.rs and publish_request.rs: node source clone outside home, synthetic delta commit, lanes, run through the jail, L2 git flags; aura-node opens Publisher with Jail::system; tests
- [ ] build_cache/attest.rs, attest-key in CacheStore, attestation on every kept record, CacheIndex::attested, node lookups; hub adopt.rs and adopt_provider.rs check it; tests
- [ ] RepoTokens::mint_read (App and fake), repo_read_secret, RepoSync::reader and tick, provider plan and claim use it, detach_secrets on boxd and fake; tests
- [ ] delta::is_secret_name; request_source refuses, delta_apply refuses; tests
- [ ] Module docs, docs/aura-in-the-cloud.md, docs/merge-queue-runner.md, changelog.d entry
- [ ] Manual systemd jail check on this machine, fmt, clippy, tests, file-size and hakari checks; git_ship

<!-- end of generated header: edit below -->

## The gap (REV97 H1, L1, L2)

On current main the publisher (`build_cache/publish.rs`) runs `scripts/build-cloud-binary.sh` from the tree it builds, as the node's own user, with the node's whole environment. That user owns the cache folder (`index.json`, `key`, packed builds), its home holds git's credential store with the repository secret's `bxds_` placeholder, and it has passwordless sudo and the docker socket. A build can therefore use the agents' write token through boxd's proxy, write any `BuildRecord` into the index that `snapshots/adopt_provider.rs` and `adopt.rs` trust, or become root. The runner's own build of each landed tip is the same code.

Measured on a boxd machine (this one): boxd's egress proxy swaps a `bxds_` placeholder for the token; a request to `api.github.com` without one is anonymous (401). So the token is reachable only through the placeholder, which lives in the node user's 0600 files and its environment. Moving the build to another user, hiding `/home` and clearing the environment closes that path; taking the network away closes it twice.

## How a build runs now

Three steps, each in its own place:

1. **Sources (the node, trusted code only).** The node fetches origin into its mirror with the provider's read-only token (or the runner's clone, read-only), then makes the commit to build in its own **source** clone, outside its home and readable by the build user: `/var/lib/aura-build/<ns>/source`, `<ns>` the first 16 hex of the blake3 of the cache folder. A bundle is fetched into it; a delta is applied there with `delta_apply` and committed as a synthetic commit (fixed author and date), so the build only ever checks out a commit. The commit goes to `refs/aura/build`. All of this git runs with `-c core.hooksPath=/dev/null -c core.fsmonitor=false` (L2).
2. **Fetch (the build user, network on, no code from the tree).** `cargo fetch --locked --manifest-path <source>/<dir>/Cargo.toml` from `/`, with `RUSTUP_TOOLCHAIN` pinned to the channel the node read and validated from the tree's `rust-toolchain.toml` (so a `path =` toolchain in the tree never runs), after removing any `config.toml` or credentials a build left in its `CARGO_HOME`. The toolchain and its listed components are installed here into the build user's `RUSTUP_HOME`, the only step where it is writable.
3. **Build (the build user, no network).** In its **lane** (`/var/lib/aura-build/<ns>/tips` for target tips, `.../requests` for requested builds, each with its own clone, `CARGO_HOME` and warm `target/`) it fetches `refs/aura/build` from the source clone, checks the commit out, cleans it (keeping ignored `target/`) and runs the script with `CARGO_NET_OFFLINE=true`. Its output is `<lane>/out/aura`.

Steps 2 and 3 run through `sudo -n systemd-run --wait --pipe --collect` as the system user `aura-build` (made by the node with `useradd --system`, no sudo, no docker group, refused if it is in either), with:

- `NoNewPrivileges`, `RestrictSUIDSGID`, `PrivateTmp`, `PrivateDevices`, `ProtectHome=yes` (the node's home, cache, mirror and git credentials vanish), `ProtectSystem=strict` with only the lane (and `RUSTUP_HOME` in step 2) writable, `InaccessiblePaths` for the docker and containerd sockets, `ProtectProc=invisible`, kernel and cgroup protections;
- `PrivateNetwork=yes` in step 3;
- `Nice=19`, `RuntimeMaxSec`, and the node stops the unit on its own timeout;
- an environment built from nothing: `PATH`, `HOME`, `LANG`, `CARGO_HOME`, `RUSTUP_HOME`, `CARGO_BUILD_JOBS`, `CARGO_NET_OFFLINE`, the build's own `AURA_*` settings, and `RUSTFLAGS`, `LC_ALL` and `TZ` passed on from the node only when `child_env::is_inherited` lets them (never a name with `TOKEN`, `KEY` or `SECRET`).

The node then reads `<lane>/out/aura` only if its canonical path is exactly that path (no symlink anywhere), it is a regular file and at most 1 GiB, copies it into its own staging folder and publishes from there. Nothing of the build's runs any more by then: systemd stopped the unit's whole cgroup.

`build_cache/jail.rs` holds this: the `Jail` with its two launchers, `Systemd` (production) and `Unconfined` (`#[doc(hidden)]`, tests: the same scripts, `env_clear` plus the same allowlist, as the current user under a temp folder). A machine without `sudo` or `systemd-run` fails the build with that reason; nothing falls back to running unconfined.

## Attestation

Every record the node keeps carries `attestation`: the keyed blake3 of a canonical statement of the record (build id, commit, sha256, size, folder, origin, delta, toolchain) under a new 32-byte key, `attest-key`, mode 0600 in the cache folder, which the build can't reach (other user, `ProtectHome`). It is a new file, so no build from before this change could have read it.

- The node's own lookups (`known` for requests, the tip's "already built" check) count only attested records, so an old unattested record is rebuilt once.
- The hub downloads `attest-key` with its boxd key, as it does `key`, keeps only attested records when it looks a build up (`CacheIndex::attested`), and `take` checks the record again before installing. A record without a valid attestation is a miss: the hub tries the runner, then builds here, as before.

## The provider's own read-only token

- `RepoTokens::mint_read` mints an installation token with `{"contents": "read"}` from the same GitHub App, so no new credential is needed from the user.
- Its boxd secret is `AURA_GHR_<install>_<repo tag>` (`names::repo_read_secret`), bound to `github.com` and `api.github.com` like the agents'; `is_repo_secret` accepts both forms so the node takes it in a claim.
- `RepoSync::reader()` is a second sync of the same install and binding pins that mints read tokens; the hub's tick refreshes every repository it holds.
- The provider's plan lists the read secret, its claim names it, and `ensure_provider` attaches it to a provider made before this change and detaches the agents' secret (`VmProvider::detach_secrets`, new, boxd and fake).

## L1 and L2

- **L1.** `delta::is_secret_name` matches private keys and credential files by name (`id_rsa`, `id_ed25519`, `*.pem`, `*.key`, `*.p12`, `*.pfx`, `*.jks`, `*.keystore`, `.netrc`, `.npmrc`, `.pypirc`, `.git-credentials`, `credentials`, `credentials.json`, `secrets.*`, `.htpasswd` and the like). `request_source` refuses a delta that changes one, naming it, and the hub builds here instead; `delta_apply` refuses a delta that writes one.
- **L2.** Every git the publisher runs, on the mirror, the runner's clone and the source clone, has `core.hooksPath=/dev/null` and `core.fsmonitor=false`; the lane's git inside the sandbox has them too.

## Tests

- `jail`: the systemd command has the user, `NoNewPrivileges`, `ProtectHome`, `ProtectSystem=strict`, `PrivateNetwork` in the build step only, the writable paths, and an environment without the node's secrets; the unconfined run sees only the allowlist; an output that is a symlink, or under a symlinked folder, is refused; a toolchain name that isn't plain is refused.
- `publish` and `publish_request` tests run unchanged in substance through the unconfined jail; new: a build script that writes into the cache folder or index can't (the cache isn't writable from the lane in the unconfined test either: it checks the script's environment has no cache path), a hook in the source clone doesn't run (L2).
- `attest`: a record verifies, any changed field or another key doesn't; a hand-written index entry isn't adopted (`adopt_tests`, `adopt_provider_tests`), an attested one is.
- Read token: the App asks for `contents: read` only (mock server), the reader's secret name and mint, the provider plan lists the read secret and not the agents'.
- L1: `request_source` refuses `id_rsa` and `prod.pem`; `delta_apply` refuses them.
- A manual check on this boxd machine (not in CI): the real systemd jail runs a script as `aura-build`, which can't read `/home/boxd`, reach the network, or sudo.

## Decisions

- **systemd-run over unshare or bubblewrap.** Every boxd machine runs systemd 255 and the node has sudo; one transient unit gives the user switch, the network namespace, the read-only filesystem, the hidden home and sockets, the time limit and a cgroup that is killed whole.
- **A static `aura-build` user, not `DynamicUser`.** The lanes' warm caches persist under a fixed owner, and the node can read the output without root.
- **A symmetric attestation key (keyed blake3) rather than a signature.** The hub reads the key over boxd's authenticated file calls just as it reads `key`, so a public key would add a dependency and no protection; the property that matters, a key the build can't reach, holds either way.
- **Two lanes, tips and requests.** A requested build carries a hub's uncommitted or unlanded code; it can't change the warm `target/` or clone a target tip is built from. Within a lane a build can still influence the next one through the warm cache; that is the price of incremental builds and is recorded as a known limit.
- **Deltas become a synthetic commit in the node's source clone**, so the build user only ever fetches and checks out a commit, and never runs the Rust delta code.
- **L1 refuses rather than skips.** A skipped file would build a tree other than the hub's without saying so; a refusal names the file and the hub builds here.
- **Old providers keep their warm cache.** The node removes the old `builds/src` clone (it lived in the cache folder and the build could write it) and starts the new lanes cold once.

## Known limits and what only the user can do

- Nothing needs a new credential: the read-only token comes from the existing GitHub App.
- A machine where an earlier build already ran as the node user (with sudo) can't be proven clean by code; recreating the provider machine (Stop, then start) gives a fresh disk. The report says so.
- The real jail runs end to end only on a boxd machine; CI runs the unconfined launcher.

## Verification on a boxd machine

Run on this machine (systemd 255, the node user with passwordless sudo), with the ignored tests in `build_cache/publish_isolation_tests.rs` (`cargo test -p aura-engine-cloud --lib -- --ignored the_systemd_jail`):

- `the_systemd_jail_holds_a_hostile_build`: the build runs as `aura-build`; it can't list `/home/boxd`, read or write the cache folder, sudo, reach `github.com`, write `/usr/local/bin`, write the docker socket, or see a `bxds_` placeholder.
- `the_systemd_jail_fetches_then_builds_offline`: a crate with a dependency and a pinned `rust-toolchain.toml` (1.100.1 with `rustfmt`): the fetch step installs the toolchain into the build user's `RUSTUP_HOME` and fetches the crate, and the build step compiles it with no network and `RUSTUP_HOME` read-only.
- A one-off run of this repository's `main` in the real jail (not kept as a test): the toolchain install and `cargo fetch --locked` of the whole workspace passed, and the offline build compiled dependencies, build scripts included (`libsqlite3-sys`, `dbus`), until the 8-minute limit stopped the unit; no unit or process of the build user was left.
- boxd's egress proxy swaps a `bxds_` placeholder for the token: an anonymous `GET https://api.github.com/user` from this machine answers 401. The placeholder lives only in the node user's 0600 files and environment, which the jail hides.

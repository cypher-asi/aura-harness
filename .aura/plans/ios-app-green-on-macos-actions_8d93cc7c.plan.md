---
name: iOS app green on macOS Actions
overview: Make `.github/workflows/native-ios.yml` pass on a real Mac with the zID sign-in inside the app, and cover the sign-in and its Keychain `zid-session` item with UI tests the macOS runner runs, without changing the installed workflow file.
created_at: 2026-12-13T00:20:33Z
author: 66bee4637829a4b8ff7d3d2516519c6f83d4e31eccaf631c281bc054b779ee9d
model: claude/claude-opus-5-5
machine: aura-rus898-66be
todos:
- id: send-fix
  content: Scope UI-test queries to the app window so the keyboard's Send key doesn't match
  status: pending
- id: abi-zauth
  content: aura_create takes zauth's origin; Debug-only launch-environment override in App.swift; bridge tests
  status: pending
- id: stubs-crate
  content: 'platforms/ios/stubs: aura-ios-stubs static lib starting aura-mobile''s stub zauth and aura-api, with a unit test'
  status: pending
- id: xcode-wiring
  content: UI-test target builds and links the stubs (build-rust.sh package arg, bridging header, settings)
  status: pending
- id: zid-ui-test
  content: 'UI tests: zID sign-in kept in the Keychain across relaunch, sign-out forgets it, wrong password keeps nothing'
  status: pending
- id: tls-roots
  content: webpki roots for reqwest on iOS in aura-ios; Cargo.lock
  status: pending
- id: ci-paths
  content: ci-workflows/native-ios.yml paths include the zID crates; changelog entry; docs
  status: pending
- id: verify
  content: cargo fmt/clippy/test locally, dispatch native-ios on the branch, iterate until green, ship, confirm main run green
  status: pending
---

# iOS app green on macOS Actions

Make `.github/workflows/native-ios.yml` pass on a real Mac with the zID sign-in inside the app, and cover the sign-in and its Keychain `zid-session` item with UI tests the macOS runner runs, without changing the installed workflow file.

## Todos

- [ ] Scope UI-test queries to the app window so the keyboard's Send key doesn't match
- [ ] aura_create takes zauth's origin; Debug-only launch-environment override in App.swift; bridge tests
- [ ] platforms/ios/stubs: aura-ios-stubs static lib starting aura-mobile's stub zauth and aura-api, with a unit test
- [ ] UI-test target builds and links the stubs (build-rust.sh package arg, bridging header, settings)
- [ ] UI tests: zID sign-in kept in the Keychain across relaunch, sign-out forgets it, wrong password keeps nothing
- [ ] webpki roots for reqwest on iOS in aura-ios; Cargo.lock
- [ ] ci-workflows/native-ios.yml paths include the zID crates; changelog entry; docs
- [ ] cargo fmt/clippy/test locally, dispatch native-ios on the branch, iterate until green, ship, confirm main run green

<!-- end of generated header: edit below -->

## Where it stands

The workflow already runs on macOS: the last main run (49029173723) built the device app green, with `aura-auth-zid`, `opaque-ke`, `ring`, `blake3` and `keyring` all cross-compiled for `aarch64-apple-ios` and `aarch64-apple-ios-sim`. One UI test fails: `testDemoChannelFlow` taps `app.buttons["Send"]`, and with the keyboard up its return key (`returnKeyType = .send`) is a second button named "Send".

Nothing on the runner checks the zID sign-in or the Keychain yet: the UI tests cover the sign-in screen's fields and the demo only.

## Constraint: the workflow file stays as it is

Agents' GitHub tokens have no `workflows` permission (cloud-isolation I8), so `.github/workflows/native-ios.yml` can't change from a branch; only a person installs `.github/ci-workflows/` with `scripts/install-ci-workflows.sh`. Everything below works with the installed workflow: the new tests run inside its existing `xcodebuild test` step.

## Changes

- **Send ambiguity.** The UI tests query the app's own window (`app.windows.element(boundBy: 0)`), not the whole app, so keyboard keys never match a control's name.
- **Stub zauth and aura-api inside the UI-test runner.** A new crate `platforms/ios/stubs` (`aura-ios-stubs`, a static library) starts aura-mobile's own test stubs on `127.0.0.1:0` in the XCUITest runner process: zauth with real OPAQUE over zauth's suite, rotating refresh tokens and revocation, and aura-api's device relay keyed by zID identity. It reuses `crates/surface/aura-mobile/tests/it/zauth.rs` and `api.rs` with `#[path]`, so there is one stub. It registers a user and publishes that user's desktop, then hands the origins and the credentials to Swift as JSON (`aura_stubs_start`). The UI-test target builds it with `build-rust.sh aura-ios-stubs` and links it; the app never contains it.
- **The app takes stub origins in Debug only.** `aura_create` takes zauth's origin next to aura-api's (empty is `https://zauth.zero.tech`). `App.swift` reads `AURA_API_URL` and `AURA_ZAUTH_URL` from its launch environment under `#if DEBUG` only (the Debug configuration gets `SWIFT_ACTIVE_COMPILATION_CONDITIONS = DEBUG`); a Release build uses Info.plist and the production origins only.
- **The sign-in UI test** (`testZidSignInIsKeptInTheKeychain`): type the email and password, tap Sign in, see the desktop's channel; terminate and relaunch, and the app opens signed in (only the Keychain `zid-session` item survives a relaunch); sign out, relaunch, and the sign-in screen is back (the item is deleted). A wrong password is left to aura-mobile's Rust tests (`sign_in.rs`): the UI can't see the drawn refusal text, so a UI test of it would have to guess when the attempt ended.
- **TLS roots on a phone.** reqwest uses `rustls-tls-native-roots`, and `rustls-native-certs` has no iOS store: on iOS it probes OpenSSL paths that a phone doesn't have, so every HTTPS call to zauth and aura-api would fail on a device with an unknown issuer. A simulator hides this, since it reads the Mac's `/etc/ssl/cert.pem`. `aura-ios` turns on reqwest's `rustls-tls-webpki-roots` for `target_os = "ios"` only, which adds Mozilla's roots (the `webpki-roots` crate). Desktop builds are unchanged.
- **Workflow source, not installed.** `.github/ci-workflows/native-ios.yml` gets the zID crates in its `paths`, so a change to the sign-in client reruns the iOS build. A person installs it later; nothing depends on it.

## Decisions

- The stubs run inside the UI-test runner, not as a host process, because the installed workflow can't start one and the runner can't be changed from a branch. Both processes share the Mac's loopback.
- The stub files are shared with `#[path]` rather than moved into a new library crate. That keeps aura-mobile's tests unchanged and avoids a second copy.
- The origin override is Debug-only and comes from the launch environment, which only Xcode and XCTest can set.
- `webpki-roots` is licensed CDLA-Permissive-2.0, which isn't on `deny.toml`'s allow list. It's an iOS-only dependency, and cargo-deny's targets don't include iOS, so `deny.toml` is left alone and the choice is recorded here.
- Agent tokens can't dispatch workflows (HTTP 403), so branch runs come from the branch's PR (`pull_request` on the iOS paths): push only when a fix set is ready, never per small edit, so macOS minutes aren't spent on every push.

## What the runner proves and what's left for a phone

The runner proves the device build links, the simulator app draws with Metal, and the zID sign-in works in the real app: OPAQUE through `aura-auth-zid` against a zauth that runs real OPAQUE, the bearer accepted by an aura-api relay, the session kept in and read back from the iOS Keychain across launches, and deleted on sign-out. It doesn't prove sign-in against the real zauth (`https://zauth.zero.tech`) and api.aura.ai over TLS, a signed build, or a real phone's Keychain and Metal. Those need a device run.

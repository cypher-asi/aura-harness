---
name: iPhone install and zID sign-in
overview: Give a Linux user a real route to Aura's iOS app on their iPhone (TestFlight from macOS Actions), build everything that doesn't need Apple credentials, and document the steps and what only they can provide.
created_at: 2026-12-13T01:35:49Z
author: 4d326d08c9c8e28772b7fe9a1fa745b1c83eba34070d0a2f0588deee3d063eac
model: claude/claude-opus-5-5
machine: aura-eng218-4d32
todos:
- id: icon
  content: Add AppIcon asset catalog to the Xcode project
  status: pending
- id: script
  content: Write platforms/ios/distribute.sh (testflight, unsigned-ipa)
  status: pending
- id: workflow
  content: Add .github/ci-workflows/ios-testflight.yml
  status: pending
- id: doc
  content: Write docs/ios-device-testing.md, link it, changelog
  status: pending
- id: ship
  content: Check (bash -n, shellcheck, file sizes), ship, watch the native-ios run
  status: pending
---

# iPhone install and zID sign-in

Give a Linux user a real route to Aura's iOS app on their iPhone (TestFlight from macOS Actions), build everything that doesn't need Apple credentials, and document the steps and what only they can provide.

## Todos

- [ ] Add AppIcon asset catalog to the Xcode project
- [ ] Write platforms/ios/distribute.sh (testflight, unsigned-ipa)
- [ ] Add .github/ci-workflows/ios-testflight.yml
- [ ] Write docs/ios-device-testing.md, link it, changelog
- [ ] Check (bash -n, shellcheck, file sizes), ship, watch the native-ios run

<!-- end of generated header: edit below -->

## What exists today

- `repos/aura-harness/platforms/ios`: hand-written Xcode project, bundle id `ai.aura.mobile` (`Aura.xcconfig`), `CODE_SIGN_STYLE = Automatic`, no `DEVELOPMENT_TEAM`, version 0.1.0 build 1, no app icon or asset catalog.
- `.github/workflows/native-ios.yml` builds an unsigned Debug device app and runs the UI tests on a simulator. Nothing signs, archives, exports an .ipa or uploads to TestFlight.
- Sign-in is zID email and password only (OPAQUE at zauth `/v1/auth/login/email/*`). Identities without an email and password credential (wallet-only) can't sign in. Release builds always use https://zauth.zero.tech and https://api.aura.ai; the session goes in Keychain service `ai.aura.mobile`, account `zid-session`.

## Route

TestFlight from macOS GitHub Actions, using Xcode cloud signing with an App Store Connect API key, so the user needs no Mac, no certificate and no UDID. There's an optional manual-signing path (.p12 plus profile) in case cloud signing is refused. If they have no paid account, the fallback is an unsigned .ipa artifact they sign with a sideloading tool.

## Build

- `platforms/ios/distribute.sh`: `testflight` (checks the secrets first and names any that are missing, archives Release unsigned, exports signed and uploads with `xcodebuild -exportArchive`) and `unsigned-ipa`.
- `.github/ci-workflows/ios-testflight.yml` (workflow_dispatch only). Agents can't write `.github/workflows/`, so the user installs it with `scripts/install-ci-workflows.sh`.
- An app icon asset catalog. App Store uploads refuse apps without one. The icon is a placeholder rendered from the website favicon.
- `docs/ios-device-testing.md` with the user's steps, plus a link from `docs/native-app.md` and a changelog entry.

## Decisions

- Leave `ITSAppUsesNonExemptEncryption` unset. The app ships its own TLS (rustls), so the export-compliance answer is the company's call. The user answers it in App Store Connect.
- Build number `run_number.run_attempt` in CI and a UTC timestamp locally.
- Bundle id can be overridden with the repo variable `AURA_IOS_BUNDLE_ID` in case `ai.aura.mobile` is taken.

---
name: iOS app from PR 791 on current main, through aura-api
overview: 'Rebuild the native iPhone app from PR #791 on current main in three phases that land one after another: an aura-api device relay, the desktop''s link to it, and the phone app itself (zui views, a wgpu renderer, the iOS host and its CI workflow).'
created_at: 2026-12-09T07:29:48Z
author: d2cc88f695484d89cc690fd7b8a64af4b4f41ce508bd0b0dc8dc51b75b7326a7
model: claude/claude-opus-5-5
machine: aura-rus773-d2cc
todos:
- id: p1-relay
  content: 'Phase 1: aura-api device relay (devices store over keyed_rows, routes, tests, README, changelog, aura-db codes) and ship'
  status: pending
  phase: Phase 1
- id: p2-wire
  content: 'Phase 2: aura-relay wire types + HTTP client crate'
  status: pending
  phase: Phase 2
- id: p2-link
  content: 'Phase 2: aura_app::phone_link projection + command mapping + desktop wiring, hakari, layer test, docs; ship'
  status: pending
  phase: Phase 2
- id: p3-renderer
  content: 'Phase 3: aura-ui-wgpu zui display-list renderer with offscreen test'
  status: pending
  phase: Phase 3
- id: p3-mobile
  content: 'Phase 3: aura-mobile app state, worker, zui views, preview binary'
  status: pending
  phase: Phase 3
- id: p3-ios
  content: 'Phase 3: platforms/ios bridge, Xcode project, Swift host, UI test, CI workflow template, docs; ship'
  status: pending
  phase: Phase 3
---

# iOS app from PR 791 on current main, through aura-api

Rebuild the native iPhone app from PR #791 on current main in three phases that land one after another: an aura-api device relay, the desktop's link to it, and the phone app itself (zui views, a wgpu renderer, the iOS host and its CI workflow).

## Todos

- [ ] Phase 1: aura-api device relay (devices store over keyed_rows, routes, tests, README, changelog, aura-db codes) and ship
- [ ] Phase 2: aura-relay wire types + HTTP client crate
- [ ] Phase 2: aura_app::phone_link projection + command mapping + desktop wiring, hakari, layer test, docs; ship
- [ ] Phase 3: aura-ui-wgpu zui display-list renderer with offscreen test
- [ ] Phase 3: aura-mobile app state, worker, zui views, preview binary
- [ ] Phase 3: platforms/ios bridge, Xcode project, Swift host, UI test, CI workflow template, docs; ship

<!-- end of generated header: edit below -->

## Where things stand

PR #791 had four parts: an owner hub (`aura-account`) that served a harness session over HTTP, a client crate (`aura-client`), the phone app (`aura-mobile` plus `platforms/ios`) drawn by a renderer split out of the desktop (`aura-ui-wgpu`), and a "Phone view" inside the desktop. Since then #908 replaced the owner hub with `repos/aura-api`, which only checks a sign-in and finds the caller's personal org. The desktop moved onto zui, and its renderer is now tied to its terminal grid (`zui_paint` paints zui through cell metrics and the tab bar's palette), so splitting it out again would be a large refactor of a crate many members edit.

Postgres rows are sealed per device until the per-org data key exists (postgres-migration.md section 6), so the phone can't read the desktop's synced data. The desktop has to publish what the phone shows.

## Design

```mermaid
flowchart LR
  phone[iPhone: aura-mobile] -- "GET /v1/devices, POST commands" --> api[aura-api]
  desktop[desktop: aura-app phone link] -- "PUT state, GET/DELETE commands" --> api
  api --> pg[(Postgres keyed_rows)]
```

- **aura-api: a device relay.** The desktop publishes a snapshot of its channels and their chats. The phone reads every published desktop and posts commands to one, and the desktop takes them and deletes each one after applying it. The relay stores everything in the existing `keyed_rows` table under two new table codes (`device_states`, `device_commands`), so no migration is needed. Bodies are JSON that aura-api checks for size and shape but doesn't interpret. aura-api's changes stay in new files (`devices/`, `routes/devices.rs`), plus one field in `AppState` and a few router lines, apart from the uploads work.
- **Harness: a shared wire crate and the desktop link.** `aura-relay` holds the wire types (device state, channel, message, approval, command) and the HTTP client. It depends on no aura crate, so the phone can use it. `aura_app::phone_link` sits between the session and the window. It tees the session's `UiCommand`s into a projection (channels, each coordinator's recent chat, live streaming text, pending approvals), publishes it every couple of seconds when it changes, and turns phone commands into `UiEvent`s (`UserMessage` with `shown: false`, `Approve`, `Deny`). It runs only when `AURA_API_URL` is set and the desktop is signed in with zOS. The desktop wires it in with one call.
- **The phone app.** `aura-mobile` is renderer-free. It holds the app state (sign-in, channel list, channel chat, composer), a worker thread for zOS sign-in and the aura-api calls, and zui views built from `zui::kit` with a phone theme, tested on display lists. `aura-ui-wgpu` is a small, new renderer from a zui display list to wgpu: rounded-rect quads and a cosmic-text glyph atlas. It runs offscreen on Linux through lavapipe for tests, and on Metal on iOS. `aura-mobile-preview` is a desktop window running the same app (`--demo` for a fixture). `platforms/ios` has the staticlib bridge with a C ABI, the Xcode project, the UIKit host (CAMetalLayer view, a hidden text field for the keyboard, Keychain for the session) and an XCTest UI test. `.github/ci-workflows/native-ios.yml` builds the app and runs the test on macOS.

## Phases

Each phase ships through the merge queue and lands before the next starts.

1. aura-api device relay, with route tests on an in-memory store and the two table codes in aura-db's `ASSIGNED`.
2. `aura-relay` and the desktop link, with projection and command tests. Hakari, the layer-boundary test and the docs are updated.
3. `aura-mobile`, `aura-ui-wgpu`, the preview binary, `platforms/ios` and the CI workflow template, with `docs/native-app.md`.

## Decisions

- **Relay bodies are JSON in the clear,** under TLS, row-level security and the database's encryption at rest. They are kept short: the last 40 messages of each chat, each cut at 4 KB, and a command is deleted once taken. Once the per-org data key exists, devices seal the bodies, and aura-api stays the same. The link is off unless `AURA_API_URL` is set.
- **No owner hub and no cloud placement control.** The desktop stays the coordinator's host. The phone sees and drives it through aura-api.
- **No "Phone view" inside the desktop window.** The desktop's renderer is tied to its cell grid. The preview is its own window (`aura-mobile-preview`) instead.
- **Left out of #791:** drafts synced between devices with conflict resolution, uploads from the phone, plan review and editing, queue edits, the model picker, creating channels from the phone, and account switching. Each can come later over the same relay.
- **Polling, not push.** The phone polls every 2 s in the foreground and the desktop every 2 s. Push and long polling can come later.

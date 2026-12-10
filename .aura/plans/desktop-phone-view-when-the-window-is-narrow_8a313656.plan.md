---
name: 'Desktop: phone view when the window is narrow'
overview: 'Main never had a narrow-window mode: the phone layout lives only in aura-mobile (iPhone and aura-mobile-preview), and docs/native-app.md lists the in-window "Phone view" as left out of PR #791. Build it: under 670 logical px the desktop window draws aura-mobile''s own App, fed locally from the session''s command stream.'
created_at: 2026-12-09T21:38:48Z
author: 29e0f974c26f455f0067bfaa65c6d183137326695bebf780a3e81df010113a24
model: claude/claude-opus-5-5
machine: aura-rus799-29e0
todos:
- id: projection
  content: 'aura-app: make Projection public with Projection::command, refactor link::apply onto it, tests'
  status: pending
- id: mobile-local
  content: 'aura-mobile: local mode (App::local, set_local_state, take_commands, open_channel), tests'
  status: pending
- id: desktop-phone
  content: 'aura-desktop: phone view module (breakpoint, frame, input routing, bar), Tabs hooks, tests at several scales'
  status: pending
- id: docs
  content: 'Docs: native-app.md and desktop-overview.md; changelog entry'
  status: pending
- id: ship
  content: fmt, clippy -D warnings, tests for touched crates; git_ship
  status: pending
---

# Desktop: phone view when the window is narrow

Main never had a narrow-window mode: the phone layout lives only in aura-mobile (iPhone and aura-mobile-preview), and docs/native-app.md lists the in-window "Phone view" as left out of PR #791. Build it: under 670 logical px the desktop window draws aura-mobile's own App, fed locally from the session's command stream.

## Todos

- [ ] aura-app: make Projection public with Projection::command, refactor link::apply onto it, tests
- [ ] aura-mobile: local mode (App::local, set_local_state, take_commands, open_channel), tests
- [ ] aura-desktop: phone view module (breakpoint, frame, input routing, bar), Tabs hooks, tests at several scales
- [ ] Docs: native-app.md and desktop-overview.md; changelog entry
- [ ] fmt, clippy -D warnings, tests for touched crates; git_ship

<!-- end of generated header: edit below -->

## Findings

- Main has no responsive mode in `aura-desktop`. The phone UI is `crates/surface/aura-mobile` (state, zui views), drawn by `aura-ui-wgpu` in the iPhone host and `aura-mobile-preview`.
- PR #791 (`codex/cloud-coordinator-mobile`, never merged) replaced the desktop with an aura-mobile window that switched to the phone layout under 670 logical px (`width / scale < 670`). RUS773's rebuild (e7b8d7bb02) left that out on purpose: `docs/native-app.md` lists "The Phone view inside the desktop window" under "What #791 had that this leaves out". The user probably saw #791 or expected it.

## Design

- **Breakpoint**: 670 logical px (physical width / scale factor), as #791 had, so it behaves the same at every display scale. Narrow when below, desktop at or above it; checked on every `Resized` and `ScaleFactorChanged`.
- **Reuse**: the desktop holds an `aura_mobile::App` in a new local mode (no sign-in, no network, one desktop: this one) and draws its zui frame through the desktop's own zui painter, scaled from points to pixels. Nothing in the view code is duplicated.
- **Data**: `aura_app::phone_link::Projection` (made public) takes every command the window gets, as the phone link does. The phone view's commands (send, allow, deny, stop) turn into the same `UiEvent`s the phone link sends (`Projection::command`, shared with the link).
- **Chrome**: the desktop's tab bar stays on top, so the frameless window can still be moved, maximized, minimized and resized from its edges. Boxes that open UI the phone view can't show (overview, `+`, hamburger, power) do nothing while narrow.
- Opening a channel in the phone view opens it in the front tab too (loads its chat); going narrow starts on the channel open in the front tab, if any.

## Tests

- aura-mobile: local mode lists the fed channels, opens one, queues Send/Approve/Stop commands, Back stays on this desktop.
- aura-app: `Projection::command` maps each command as the link does.
- aura-desktop: resizing below and above 670 logical px at scales 1, 1.5 and 2 switches views both ways; a channel tapped and a message typed in the phone view reaches the session as `UserMessage`.

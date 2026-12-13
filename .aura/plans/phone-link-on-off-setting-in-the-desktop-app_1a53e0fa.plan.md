---
name: Phone link on/off setting in the desktop app
overview: Add a saved, live "Share with my phone" switch under Settings › Account that starts and stops the phone link without a restart, keep AURA_PHONE_LINK as a startup override, and point the iPhone's empty state and the docs at the setting.
created_at: 2026-12-13T02:36:24Z
author: eb9da3cd37c026835ea1482b32de24cd89c455451733a244c9c678ed8f104ba6
model: claude/claude-opus-5-5
machine: aura-rus909-eb9d
todos:
- id: events
  content: Add UiEvent::SetPhoneLink and UiCommand::SetPhoneLink; route in event loop, refused_on_hub, desktop router
  status: pending
- id: link
  content: 'aura-app phone_link: setting file, env override, always-attach tees, switchable relay task, tests'
  status: pending
- id: ui
  content: 'aura-ui-terminal: account.phone_link state, Settings › Account row, tests'
  status: pending
- id: mobile
  content: iPhone empty-state message
  status: pending
- id: docs
  content: Docs, .env.example, changelog
  status: pending
- id: verify
  content: fmt, clippy, tests; ship
  status: pending
---

# Phone link on/off setting in the desktop app

Add a saved, live "Share with my phone" switch under Settings › Account that starts and stops the phone link without a restart, keep AURA_PHONE_LINK as a startup override, and point the iPhone's empty state and the docs at the setting.

## Todos

- [ ] Add UiEvent::SetPhoneLink and UiCommand::SetPhoneLink; route in event loop, refused_on_hub, desktop router
- [ ] aura-app phone_link: setting file, env override, always-attach tees, switchable relay task, tests
- [ ] aura-ui-terminal: account.phone_link state, Settings › Account row, tests
- [ ] iPhone empty-state message
- [ ] Docs, .env.example, changelog
- [ ] fmt, clippy, tests; ship

<!-- end of generated header: edit below -->

## How it works

The phone link (`aura_app::phone_link`) is now attached to every local session, not just when `AURA_PHONE_LINK` is on. Its tees and projection always run, so a link turned on partway through a session already knows the channels. Only the relay task depends on the switch: a `tokio::sync::watch<bool>` that it waits on while off. When the switch turns on, the task publishes. When it turns off, the task forgets this device on aura-api and goes back to waiting.

- `UiEvent::SetPhoneLink(bool)` comes from the UI. The events tee takes it in and does not pass it to the session. It saves the choice to `<data dir>/phone-link` (`on` or `off`), flips the watch, and confirms with `UiCommand::SetPhoneLink(bool)`.
- At attach, the UI is sent `UiCommand::SetPhoneLink(start)`. The starting state comes from `AURA_PHONE_LINK` when it is set (on or off), else the saved file, else off.
- The desktop router sends `SetPhoneLink` to every tab and keeps it for tabs opened later, in the same way as `SetDbSync`.
- `aura-ui-terminal` keeps `account.phone_link: Option<bool>`. Settings › Account shows a "Phone link" heading with an on/off row, "Share with my phone", only once the session has reported a state. A desktop attached to a remote hub has no link, so it shows no row. Working the row sends `SetPhoneLink(!on)`.
- In the session's event loop, `SetPhoneLink` is routed to the Account domain and ignored with a debug log. It only gets there when no link is attached. In `aura-ui-wire`, `refused_on_hub` allows it, since it runs nothing.

## User-facing text

- The iPhone's empty state becomes: "No desktop is sharing yet. In AURA on your computer, signed in to this account, open Settings › Account and turn on Share with my phone."
- `docs/ios-device-testing.md`, `docs/native-app.md`, `docs/configuration.md` and `.env.example` describe the setting in app terms. They record that it defaults to off, and that `AURA_PHONE_LINK` is a dev/CI override.

## Decisions

- **Default off.** Turning it on sends the channels' recent chat to aura-api, in the clear until the per-org data key exists.
- **The setting lives in Settings › Account.** It needs the zID sign-in, so it sits next to it. A new area would have shifted every area index.
- **It is saved in the data directory, next to `phone-link-device`.** The device id it shares under lives there too.
- **`AURA_PHONE_LINK` decides only the starting state when set.** The switch still works during the session and saves what the user picks.

## Tests

- `aura-app`: how the starting state is worked out from the env and the saved value (table test), and the saved file round trip. A tee test checks that `SetPhoneLink(true/false)` flips the watch, writes the file, is confirmed to the UI and never reaches the session. A test checks that attach tells the UI the starting state.
- `aura-ui-terminal`: the row is hidden until the state is known, shows on/off, and working it sends `SetPhoneLink(true)`.
- `aura-desktop`: a tab opened after `SetPhoneLink` still gets it.

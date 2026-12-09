### The AURA phone app

An iPhone app that shows the channels your desktop shares (`AURA_PHONE_LINK`) and drives their coordinators, rebuilt from PR #791 on aura-api's device relay.

##### Added

- `aura-mobile`: sign in with zOS, see the desktops sharing with your account, their channels, each channel's timeline, the reply being written and the approvals waiting; send a message, allow or deny a tool call, stop the coordinator. Drawn with `zui::kit` in Aura's palette.
- `aura-ui-wgpu`: a small wgpu renderer of zui display lists (Metal on the iPhone), with offscreen drawing for tests and screenshots.
- `platforms/ios`: the Xcode project, the UIKit host (a Metal layer with real controls over it for VoiceOver, typing and UI tests, the Keychain for the sign-in), the `aura-ios` C ABI crate, and UI tests. `.github/workflows/native-ios.yml` builds it and runs the tests on macOS.
- `aura-mobile-preview`: the phone app in a window on a computer (`--demo` for a fixture, `--screenshot` for PNGs). See `docs/native-app.md`.

##### Fixed

- The Docker builds copy zui's `src/` (zui is one crate now) and the iPhone bridge's crate, a member of the workspace.

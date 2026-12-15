### The desktop shows the phone view when narrow

Making the desktop window narrower than 670 logical pixels now shows the phone app in place of the desktop, and widening it brings the desktop back. Main never had this before: the phone layout lived only in the iPhone app and `aura-mobile-preview`.

##### Added

- `aura-desktop`: the phone view (`shell/phone`). Under 670 logical px (at any display scale) the window draws `aura-mobile`'s own app under its tab bar, fed from the session's commands as the phone link is. Messages, Allow, Deny and Stop reach the session as the phone link's events do. Opening a channel there opens it in the tab in front too. See `docs/native-app.md`, "The phone view in the desktop window".
- `aura-mobile`: a local mode (`App::local`) for the desktop that draws it: no sign-in or network, one desktop, commands left for the host to take.
- `aura-app`: `phone_link::Projection` is public, with `Projection::command`, which turns a phone's command into the event the UI would send.

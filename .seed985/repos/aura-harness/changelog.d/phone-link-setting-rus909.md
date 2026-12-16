### Phone link on or off from the app's settings

A desktop-app user can let their iPhone see their desktop without a terminal: Settings › Account › Phone link › Share with my phone.

##### Added

- Settings › Account has a **Share with my phone** switch for the phone link. It turns sharing on or off at once, with no restart: turned off, the desktop forgets itself on aura-api. The choice is kept in the data directory (`phone-link`). It is off by default, since it sends the channels' recent chat to aura-api.
- `UiEvent::SetPhoneLink` and `UiCommand::SetPhoneLink` carry the switch and its state. The desktop gives the state to every tab.

##### Changed

- The phone link is attached to every local session and only its relay task waits on the switch. `AURA_PHONE_LINK` now overrides how each start begins (`1` on, `0` off) for dev and CI, instead of being the only way to turn it on.
- The iPhone app's "No desktop is sharing yet" tells the user to turn on Share with my phone in the desktop app's Settings › Account, not to set `AURA_PHONE_LINK=1`. `docs/ios-device-testing.md`, `docs/native-app.md` and `docs/configuration.md` describe the setting.

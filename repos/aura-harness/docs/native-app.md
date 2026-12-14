# The phone app

The AURA phone app shows the channels a desktop runs and drives their
coordinators from an iPhone. It never runs agents itself. The desktop
stays the coordinator's host, and the two share state through aura-api's
device relay (`repos/aura-api/README.md`, "The device relay").

```mermaid
flowchart LR
  phone[iPhone: aura-mobile] -- "GET /v1/devices, PUT commands" --> api[aura-api]
  desktop[desktop: aura-app phone_link] -- "PUT state, GET/DELETE commands" --> api
  api --> pg[(Postgres keyed_rows)]
```

It came from PR #791, rebuilt on current main. That PR's per-account
owner hub is gone, and aura-api took its place.

## The desktop's side: the phone link

`aura_app::phone_link` sits between a session and its UI. It is the same
for the desktop window and the terminal. It shares only while the user
has it on, in **Settings › Account › Phone link › Share with my phone**,
and only while the app is signed in with ZID (Settings › Account › Sign
in, or `aura login`; each call carries the ZID access token, renewed
before it expires). It reaches aura-api at `https://api.aura.ai`, or at
`AURA_API_URL` for another deployment.

- **The switch.** Off by default: turning it on sends the channels'
  recent chat to aura-api, in the clear until the per-org data key
  exists. The switch takes effect at once: turned on, the app publishes
  its channels within 2 s; turned off, it forgets this device on
  aura-api, and the phone stops listing it. The choice is kept in the
  data directory (`phone-link`, `on` or `off`) for the next start. The
  projection runs whether it is on or off, so it has the channels ready
  when it's turned on. `AURA_PHONE_LINK` (`1`/`true`/`on`/`yes`, or any
  other word for off) decides how each start begins instead of the saved
  choice, for dev and CI. A desktop driving a hub elsewhere (`--hub`)
  has no phone link of its own and shows no switch.
- **What it shares.** Every command the session sends its UI passes
  through a projection: the channels that aren't archived, and for each
  one the newest 40 entries of its coordinator's chat and posts (as the
  desktop orders them), the reply being written, whether its coordinator
  is in a turn, and the tool calls waiting for approval. Text is cut at
  4 KB. System rows, thinking and tool arguments and output never leave
  the device; a tool call shows only its name.
- **When.** It publishes every 2 s while something changed, and at least
  every minute so a phone can tell it is on. Each pass also takes the
  commands phones left for it. When the app quits, the device is
  forgotten.
- **What a phone can do.** Send a message to a channel's coordinator (as
  if typed here: the chat shows it), allow or refuse a waiting tool call
  (its card closes here too), and stop the coordinator's turn.
- **Who it is.** A device id in the data directory
  (`phone-link-device`), and the name `AURA on <hostname>`.
- **What it sees.** Only what the session sends the UI: a channel's
  timeline holds what this app has loaded (the channels whose chat it
  opened) and every turn since it started.

The wire types and the aura-api client are `aura-ui-relay`, which
depends on no aura crate so the phone app can build on it for iOS.

## The phone app

![The demo's channels](native-app/channels.png) ![A channel](native-app/channel.png)

- **Sign in** with ZID: an email and password, through zauth
  (`https://zauth.zero.tech`) with OPAQUE, so the password never leaves
  the phone. It is the desktop's own client (`aura-auth-zid`), and the
  same ZID account the desktop signs in with: aura-api checks each
  zauth token itself and lists a phone only the desktops signed in as
  the same ZID identity. The phone keeps the whole zauth session (the
  iPhone in the Keychain, item `zid-session`; the preview only in
  memory), renews its 15-minute access token before each call that
  finds it under a minute from expiry, and once more when aura-api
  refuses it, and keeps each renewal, since refresh tokens rotate. A
  renewal zauth refuses (the session was revoked or ran out) signs out
  with "Your sign-in ended"; one that can't reach zauth keeps the
  session while its token lasts. Sign out revokes the session at zauth.
  There is no zOS sign-in: a zOS token an earlier build kept is deleted,
  never used.
- **Where.** aura-api at `https://api.aura.ai`, or another deployment
  named at build time (`AURA_API_URL` in `platforms/ios/Aura.xcconfig`,
  or `xcodebuild AURA_API_URL=...`; the preview's `--api` or
  `AURA_API_URL`).
- **Desktops**: every desktop sharing with the account, with how many
  channels it has and whether it published in the last three minutes.
  With one desktop the app goes straight to its channels.
- **Channels**: each channel with its newest entry, and `working` or
  `N waiting` when its coordinator is in a turn or waits for approvals.
- **A channel**: its timeline (the coordinator's chat and the channel's
  posts, newest at the bottom, scrolled by dragging), the reply being
  written, each approval with Allow and Deny, Stop while the
  coordinator works, and the composer. A sent message shows at once and
  is replaced by the desktop's own copy on its next publish (2 s).
- It reads the relay every 2 s while in front, and stops in the back.

### How it is built

| Piece | What it is |
|---|---|
| `crates/surface/aura-mobile` | The app: state, input, the network thread, the zui views (`zui::kit` buttons, list rows and text inputs over Aura's palette from `repos/zui/docs/styleguide.md`, in points for touch) and the demo fixture. Of the harness it depends only on the ZID sign-in (`aura-auth-zid`, `aura-core-auth`). |
| `crates/ui/aura-ui-wgpu` | A small renderer of zui display lists with wgpu: rounded boxes and borders in one shader, text shaped with cosmic-text in the bundled Inter and Geist Mono and drawn from a glyph atlas, clips as scissor rectangles. Metal on the iPhone. It is not the desktop's renderer, which is built around its terminal cell grid. |
| `crates/ui/aura-ui-relay` | The relay's wire types and its aura-api client, shared with the desktop's link. |
| `platforms/ios/bridge` (`aura-ios`) | The C ABI Swift calls (`Aura/Bridge.h`): create, attach the Metal layer, frame, controls, tap, activate, set a field, focus, scroll, foreground. Unsafe code is allowed only on those functions and the Metal surface, each with its invariant; the rest is the safe `Host`. |
| `platforms/ios/Aura` | The UIKit host: a `CAMetalLayer` view the app draws into each display-link tick when a frame is due, the safe area and keyboard as insets, and real controls over the drawn ones (clear buttons, and text fields with the native keyboard), so VoiceOver, typing and UI tests work as in any app. |
| `platforms/ios/AuraUITests` | The UI tests: the sign-in screen; signing in with ZID against a stub zauth and aura-api, kept in the Keychain across a relaunch and deleted on sign-out; and the demo's channel flow (open, Allow, send, Stop, Back). Queries are made in the app's window, so the keyboard's keys never match a control. |
| `platforms/ios/stubs` (`aura-ios-stubs`) | What the UI tests sign in against: aura-mobile's stub zauth (real OPAQUE) and stub aura-api (`crates/surface/aura-mobile/tests/it/`, shared by path), started on `127.0.0.1` in the XCUITest runner's process and described to Swift as JSON (`AuraUITests/Stubs.h`). The UI-test target links it; the app never does. A Debug app takes the stubs' origins from its launch environment (`AURA_API_URL`, `AURA_ZAUTH_URL`); a Release app uses only Info.plist and the production origins. |

### Running it

On a computer, the same app in a phone-sized window:

```sh
cargo run -p aura-mobile --bin aura-mobile-preview -- --demo
cargo run -p aura-mobile --bin aura-mobile-preview
cargo run -p aura-mobile --bin aura-mobile-preview -- --api http://127.0.0.1:8080
cargo run -p aura-mobile --bin aura-mobile-preview -- --demo --screenshot phone.png
```

`--screenshot` draws the demo offscreen at an iPhone's size into PNGs, so
it runs without a display (the pictures above came from it).

On a Mac with Xcode and an iOS simulator runtime, from `repos/aura-harness`:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
xcodebuild -project platforms/ios/Aura.xcodeproj -scheme Aura \
  -configuration Debug -destination 'generic/platform=iOS Simulator' \
  CODE_SIGNING_ALLOWED=NO build
```

The Xcode project's "Build Rust" phase (`platforms/ios/build-rust.sh`)
builds `aura-ios` for the platform and links it; the UI-test target's
"Build Rust stubs" phase builds `aura-ios-stubs` the same way. On iOS,
`aura-ios` adds Mozilla's TLS roots (`webpki-roots`) to reqwest, since
`rustls-native-certs` has no iOS store. To put it on a real iPhone
without a Mac, through TestFlight from GitHub's macOS runners, see
[ios-device-testing.md](ios-device-testing.md); with a Mac, set your
team under Signing & Capabilities. Launching with `--demo`
shows the fixture with no network. `.github/workflows/native-ios.yml`
builds the unsigned device app and runs the UI tests on macOS. To run
the UI tests yourself:

```sh
xcodebuild -project platforms/ios/Aura.xcodeproj -scheme Aura \
  -configuration Debug -destination 'platform=iOS Simulator,name=iPhone 16' test
```

### What only a Mac checks

Linux builds and tests everything but the iPhone itself: the renderer
runs its tests on Mesa's software Vulkan, the app's tests drive it
through taps and keys against a stub zauth (real OPAQUE, rotating
refresh tokens, revocation) and a stub aura-api keyed by ZID identity,
and the bridge's tests call the C ABI as Swift does. The Swift host, the Xcode project, the Metal
surface, the Keychain and the UI tests are checked only by the macOS
workflow. It signs in through the real app against the stubs, so it
proves OPAQUE and the Keychain's `zid-session` item on iOS; signing in
at the real zauth (`https://zauth.zero.tech`) and api.aura.ai over TLS,
a signed build and a real phone's Keychain and Metal take a device run
([ios-device-testing.md](ios-device-testing.md)).

## The phone view in the desktop window

Make the desktop window narrow and it shows the phone app in place of
the desktop; make it wide again and the desktop comes back. Nothing is
turned on for it and it needs no aura-api: it is local to the window.

- **When.** Under 670 logical pixels across (`BREAKPOINT` in
  `crates/surface/aura-desktop/src/shell/phone/mod.rs`): the window's
  pixels over the display's scale, so a 1300 px window on a 2x display
  is narrow and a 1400 px one is not. The desktop's three columns stop
  fitting about there, and it is the width PR #791 switched at. It is
  checked on every resize and scale change.
- **What it is.** The phone app itself (`aura_mobile::App::local`), not
  a copy: no sign-in and no desktop list, it opens on this desktop's
  channels. It is fed what the phone link would publish (the same
  `aura_app::phone_link::Projection`, kept from every command the
  session sends the window, whether the view shows or not), and what
  it asks for (a message, Allow or Deny, Stop) reaches the session as
  the phone link's events do (`Projection::command`). It is laid out in
  points and painted through the window's own zui painter at the
  display's scale, so it is as sharp as the rest of the window.
- **What moves where.** The tab bar stays across the top, so the
  frameless window can still be dragged, maximized, minimized and
  resized from its edges; the phone app fills the rest. The bar's
  overview, `+`, hamburger and power boxes do nothing while narrow,
  because what they open isn't drawn there: widen the window to use
  them. Keys, text (and an input method's), the wheel and clicks under
  the bar go to the phone app; Ctrl+V (Cmd+V) pastes into its message
  field, and other chords do nothing.
- **Continuity.** Turning narrow opens the channel open in the tab in
  front, if one is. A channel opened in the phone view opens in that tab
  too (which also loads its chat), so widening shows it.
- **What it shows** is what the phone sees: each channel's newest 40
  entries of chat and posts, the reply being written and the approvals
  waiting. Approvals answered in the desktop leave it too.
- **Not yet.** It is drawn in the phone app's dark palette whatever the
  desktop's theme, and the desktop's font zoom doesn't size it.

## What #791 had that this leaves out

- **The owner hub** (`aura-account`): replaced by aura-api's relay; the
  desktop stays the coordinator's host.
- **#791's desktop replaced by the phone app's window**: the desktop
  stays the terminal UI in a window, and shows the phone app only while
  it is narrow (see "The phone view in the desktop window").
- **Drafts shared between devices** with conflict resolution, **uploads
  from the phone**, **plan review**, **queue edits**, the **model picker**,
  **making channels**, **cloud placement** and **account switching**:
  each can come later as a relay command.
- **Link previews** and **rich text** in the timeline: entries are plain
  wrapped text.

## Privacy

Until the per-org data key exists (postgres-migration.md, section 6),
the relay's bodies are JSON in the clear: protected by TLS, row-level
security and the database's encryption at rest, but not sealed like the
rest of the data. That is why the link is off by default. Once the key
exists, both devices seal the bodies with it and aura-api doesn't
change.

# Native AURA app

## Desktop and account service

The default desktop window attaches to one always-on account. Its coordinator keeps working when a client exits. Set the same HTTPS origin on each device and sign in with the same ZOS identity. The app sends passwords directly to ZOS. The account service verifies access tokens against the immutable ZOS user ID. Choose an endpoint you control because it receives that bearer token.

Provision a separate process, OS account or isolated container, working directory, persistent data volume and AURA home for each owner. The working directory is where the coordinator can use tools. Configure the usual harness model/provider credentials there. A production deployment needs HTTPS, account-to-origin routing and backups of both data and encryption keys. The owner-scoped API and app are in this repository. Automatic account provisioning is separate.

From the Cargo workspace on the account machine, with persistent paths owned by the service user, run:

```sh
export AURA_ACCOUNT_OWNER='<immutable ZOS user ID>'
export AURA_HOME=/srv/aura/user/home
export AURA_DATA_DIR=/srv/aura/user/data
export AURA_STATE_KEY_FILE=/srv/aura/user/keys/store.key
cargo run --locked -p aura-account
```

The same service is available as an image build target. From the repository root, build and run it with a persistent named volume. Publish the loopback port through your HTTPS proxy.

```sh
docker build --target account -f repos/aura-harness/Dockerfile -t aura-account .
docker run -d --name aura-account --restart unless-stopped \
  -p 127.0.0.1:8787:8787 -v aura-account-data:/data \
  -e AURA_ACCOUNT_OWNER aura-account
```

The service listens on 127.0.0.1:8787 by default. Forward HTTPS to it and allow a long poll to wait 20 seconds. A fresh cloud deployment runs the coordinator on that host. It does not need a desktop or a terminal process. Protect the account volume, including the owner-only draft and receipt journal. A lost command response can be retried with its original UUID. After a server restart an ambiguous execution returns a conflict so the user can inspect history before sending again.

For existing data, stop the previous writer, back up the home, data directory and sealing key, and open the same store under its owner. Preserve worktree paths and provider credentials or restore them on the destination. On first attach the service anchors the registry's opening agent as the coordinator. Subsequent device selections do not change its identity. Fresh registries call that agent Coordinator.

```sh
export AURA_ACCOUNT_URL=https://your-account.example
cargo run --locked
cargo run --locked -- desktop --mobile-preview
cargo run --locked -p aura-mobile --bin aura-mobile-preview -- --demo
```

Choose **Phone view** in the running desktop app to constrain the same screen to phone width. **Desktop view** expands it again. The live preview shares the connected session. Demo opens a searchable, full-screen channel list with two example channels. Open Engineering, then use the upper-left Chats button to switch between channel and member conversations. Settings opens Members, Queue, Tasks, Info, Usage and History in a right-hand tab rail. The wide desktop window adds an agent sidebar around the same channel screens and composer used by the preview and iOS.

[Channel picker](native-app-preview.png) · [Conversation](native-app-chat.png) · [Channel settings](native-app-settings.png)

The **+** beside the composer opens message tools. On iOS, choose **Add photo or file** to open Photos or Files. You can also paste a photo, write a multiline message, or send with Command-Return on a hardware keyboard. The desktop phone preview uses the system file picker and accepts file drops in a conversation. Photos accepts an ordered selection of up to five images. Each attachment has an inline chip. Removing a chip drops that file from the draft. Text and attachments autosave together, so another signed-in client can resume a draft or send it. For cloud delivery, configure the owner hub’s private attachment storage as described in [Attachments](attachments.md). The account reports the harness’s storage result for each batch. Message tools also list attached files, previous prompts, agent commands and queued messages. HTTP and HTTPS links have preview cards in drafts and conversations. iOS uses Link Presentation for rich previews when the destination supplies metadata.

The account publishes the agent roster, transcripts, streaming replies, approvals, draft revisions and work summaries. Drafts autosave after typing pauses. A concurrent edit presents **Use shared** and **Keep mine**. Navigation, keyboard focus and scroll position belong to each window. The original workstation panels and terminal interface are available with `aura desktop --standalone` and `aura --terminal`. Those standalone sessions use the workstation store.

### One sign-in origin for multiple accounts

Run one directory process in front of the owner hubs. Set `AURA_ACCOUNT_DIRECTORY` to an operator-owned JSON file, `DATABASE_URL` to the migrated harness database, and `AURA_ACCOUNT_LISTEN` to its listen address. A route file associates each existing personal organization with its private hub origin, for example:

```json
{"49242bb7-ee8a-43f6-b295-b17d18b0c762":"https://account-a.internal.example"}
```

Build or configure the native clients with the directory's public HTTPS origin as `AURA_ACCOUNT_URL`. A device signs in with ZOS. The directory verifies the token, looks up the immutable user ID's personal organization in Postgres, then forwards the request to the registered hub. The hub also verifies the owner. Requests, draft revisions and command IDs pass through both hops. Restart the directory after an operator changes the routes. A personal organization without a provisioned hub has no route.

For Postgres-backed record reads, set `DATABASE_URL` and `AURA_DB_MODE=read` on the owner hub. It uses `AURA_ACCOUNT_OWNER` for tenant selection. An existing workspace needs its original hub data, home and sealing key. A fresh client device only needs the service origin and its own sign-in. See [Postgres migration](postgres-migration.md) for which data lives in Postgres.

`AURA_IDENTITY_ORIGIN` configures the identity provider on the directory and hubs, and at native client build time. The default is the existing ZOS service. The adapter currently uses the ZOS login, current-user and logout endpoints. The new Zero Auth service must implement that contract or supply an adapter before production sign-in can switch.

In chat, **Message tools** includes model and thinking pickers that preserve the draft. Type `/cost` to see session usage. The native composer uses the desktop inline `/plan` syntax, supports `/rewind`, `/compare`, `/diff`, `/resume` and new sessions, and lets the coordinator review, edit, build or decline a returned channel plan.

### Explicit workstation execution

For a workstation-owned account hub, set `AURA_ACCOUNT_HOST=workstation`, configure the existing Boxd integration, then start the service. The hub requests cloud placement on startup. Run `AURA_ACCOUNT_URL=http://127.0.0.1:8787 aura desktop --local` on that same workstation with the same `AURA_DATA_DIR` to select local execution. In the loopback desktop client **Run in cloud** moves it back. Other clients attach to the hub through its HTTPS endpoint and see the same coordinator. Mobile has no placement control. A sleeping workstation hub is unreachable. A separately hosted cloud account does not yet enroll remote workstation executors.

## iOS

The native target embeds the same Rust state, layout, font atlas and wgpu renderer in a UIKit view backed by CAMetalLayer. UIKit supplies text entry, safe areas, keyboard geometry, accessibility elements and lifecycle. iOS uses Keychain for the account's ZOS session. App suspension pauses drawing. Reopening refreshes state from the account.

On an Apple Silicon Mac with Xcode and its iOS simulator runtime installed, from the Cargo workspace:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
open platforms/ios/Aura.xcodeproj
xcodebuild -project platforms/ios/Aura.xcodeproj -scheme Aura \
  -configuration Debug -destination 'generic/platform=iOS Simulator' \
  CODE_SIGNING_ALLOWED=NO build
```

Select the Aura scheme and an iPhone simulator to run it. Enter the account URL on first launch or supply the `AURA_ACCOUNT_URL` Xcode build setting. A real iPhone needs a reachable HTTPS origin and your development team and bundle ID. Choose the team under Signing & Capabilities before archiving for TestFlight.

## Acceptance

1. Open the same account on two desktops or a desktop and an iPhone. A saved draft appears in both. Edit concurrently and verify that resolving the conflict is explicit.
2. Send once from either device and verify both see the same reply and approval. Decide on one device. The pending approval disappears on both.
3. Close both clients during a turn, reopen, and check the transcript on the same coordinator. Restart the service with its original volume and verify coordinator identity and drafts.
4. Switch the desktop between wide and phone views mid-conversation. On iPhone, exercise typing, rotation, background/foreground and VoiceOver on real controls.
5. Run `cargo test -p aura-account -p aura-client -p aura-mobile -p aura-ui-wgpu`. On a graphics-enabled runner run `cargo test -p aura-mobile --lib render_phone_frame -- --ignored`. The Native iOS pull request workflow builds an unsigned device app and runs the phone UI tests on macOS. Its debug simulator launches with a two-channel fixture when passed `--demo`.

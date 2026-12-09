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
for the desktop window and the terminal, and it runs only when
`AURA_PHONE_LINK` is on, `AURA_API_URL` names aura-api, and the app is
signed in with zOS:

```sh
AURA_API_URL=https://<aura-api deployment> AURA_PHONE_LINK=1 aura
```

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

## Privacy

Until the per-org data key exists (postgres-migration.md, section 6),
the relay's bodies are JSON in the clear: protected by TLS, row-level
security and the database's encryption at rest, but not sealed like the
rest of the data. That is why the link is off by default. Once the key
exists, both devices seal the bodies with it and aura-api doesn't
change.

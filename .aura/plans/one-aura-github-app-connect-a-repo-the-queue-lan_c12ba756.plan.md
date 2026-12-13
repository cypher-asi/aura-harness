---
name: 'One Aura GitHub App: connect a repo, the queue lands with it'
overview: Aura keeps one GitHub App, the one members already push as. aura-api holds its key and mints every installation token. A user connects a repo from inside Aura (`/github connect`). The merge queue lands with the same App's runner-only token, and main is protected by a required `aura/merge-queue` status that only the runner's token can post.
created_at: 2026-12-13T01:21:50Z
author: c64fad5416a6268cf7325b21dd714273624f4ab60d875bfd29be27f7beeb2a8d
model: claude/claude-opus-5-5
machine: aura-rus902-c64f
todos:
- id: contract
  content: 'Wire contract: aura-hub-client github module (types, DeviceApi and HubApi calls) and hub:github scope'
  status: pending
  phase: 'Phase 1: aura-api'
- id: api
  content: 'aura-api: App JWT (ring RS256), GitHub client trait with reqwest and fake implementations, config, github_links store (code 57), the connect, callback, confirm, connections, token, protect and app routes, plus tests'
  status: pending
  phase: 'Phase 1: aura-api'
- id: engine
  content: 'aura-engine-cloud and aura-config: ApiRepoTokens and TokenBroker, remove the runner App, land statuses permission, tests'
  status: pending
  phase: 'Phase 2: harness'
- id: queue
  content: 'aura-exec-merge-queue: stage the tested merge before the status when the target requires aura/merge-queue, tests'
  status: pending
  phase: 'Phase 2: harness'
- id: app
  content: 'aura-app and aura-ui-terminal: broker wiring (zID or hub token), /github connect, status and protect, tests'
  status: pending
  phase: 'Phase 2: harness'
- id: docs
  content: 'Docs: configuration, cloud-isolation, merge-queue-runner, aura-in-the-cloud, aura-api README and .env.example, changelogs'
  status: pending
  phase: 'Phase 3: docs and ship'
- id: ship
  content: Run fmt, clippy and tests per project, then git_ship
  status: pending
  phase: 'Phase 3: docs and ship'
---

# One Aura GitHub App: connect a repo, the queue lands with it

Aura keeps one GitHub App, the one members already push as. aura-api holds its key and mints every installation token. A user connects a repo from inside Aura (`/github connect`). The merge queue lands with the same App's runner-only token, and main is protected by a required `aura/merge-queue` status that only the runner's token can post.

## Todos

- [ ] Wire contract: aura-hub-client github module (types, DeviceApi and HubApi calls) and hub:github scope
- [ ] aura-api: App JWT (ring RS256), GitHub client trait with reqwest and fake implementations, config, github_links store (code 57), the connect, callback, confirm, connections, token, protect and app routes, plus tests
- [ ] aura-engine-cloud and aura-config: ApiRepoTokens and TokenBroker, remove the runner App, land statuses permission, tests
- [ ] aura-exec-merge-queue: stage the tested merge before the status when the target requires aura/merge-queue, tests
- [ ] aura-app and aura-ui-terminal: broker wiring (zID or hub token), /github connect, status and protect, tests
- [ ] Docs: configuration, cloud-isolation, merge-queue-runner, aura-in-the-cloud, aura-api README and .env.example, changelogs
- [ ] Run fmt, clippy and tests per project, then git_ship

<!-- end of generated header: edit below -->

## Where the App's key lives

The existing Aura App (`cypher-asi-aura`) belongs to Aura, so its private key can't ship to users. **aura-api** (the hosted backend, which already holds Aura's server-side secrets) holds the key and the App's OAuth client secret. Hubs never get them. A hub (local, signed in with zID; or cloud, with its hub token) asks aura-api for a one-repository installation token, and aura-api mints it only when:

- the Aura user has linked their GitHub account through the App's OAuth (the connect flow below), and
- that GitHub user has push access to the repository right now. aura-api checks this live on every mint (`GET /repos/{o}/{r}/collaborators/{login}/permission` with the minted token), so access someone lost on GitHub stops working at once.

The env-var App (`AURA_GITHUB_APP_ID` / `_PRIVATE_KEY_PATH`) stays as a self-hosting override only. The runner App (`AURA_GITHUB_RUNNER_APP_*`, a0aa01c8) and its code are removed.

## Connecting a repo

`/github connect` (terminal and desktop, both on `aura-ui-terminal`) asks aura-api `POST /v1/github/connect`. It gets back the App's install URL (`https://github.com/apps/<slug>/installations/new?state=…`) and its authorize URL for an App that's already installed, and posts both in chat as clickable links (this works from a cloud hub too). GitHub installs the App and, with "Request user authorization (OAuth) during installation" on, sends the browser to aura-api's `GET /v1/github/callback` with `code`, `state` and `installation_id`.

- aura-api checks the HMAC-signed `state` (Aura user and tenant, 15 min) and exchanges `code` for a user token. It reads `/user`, `/user/installations` and each installation's repositories, then shows a confirm page: "Connect GitHub @login to this Aura account". A Connect button posts `/v1/github/confirm`. The confirm step stops a link-CSRF where someone else's state ends up on your GitHub identity.
- The link is kept as one `keyed_rows` row per user (new table code 57 `github_links`, aura-db `codes.rs`). The row holds the GitHub user id and login, plus the installations and repos for display. The user token isn't kept.
- The app polls `GET /v1/github/connections` until the channel's repo shows, then says "Connected owner/repo" and offers `/github protect`. `/github` alone lists what's connected.

## Only the merge queue lands, with one App

A ruleset's bypass list names an App, so members and the runner can't be told apart that way. Instead, main requires a status that only the runner's token can post:

- **Ruleset on main:** require status check `aura/merge-queue`, its source pinned to the Aura App (`integration_id`). Also block force pushes and restrict deletions. Nobody is on the bypass list.
- **Token kinds:** a member's token is `contents` + `pull_requests` write, never `statuses` or `checks`. The runner's (`land`) token also gets `statuses` and `workflows` write, each dropped (logged) when the installation hasn't granted it. Only the hub mints a land token, and it goes into the runner machine's boxd secret. Agents' machines never see it.
- **What that enforces:** a member's `git push origin HEAD:main`, or a PR merge through `gh api`, makes a commit without the queue's status, so GitHub refuses it. Statuses from people or Actions don't count, because of the App pin.
- **Runner change:** a status needs its commit on GitHub. When the target requires `aura/merge-queue`, the queue pushes its tested merge to `aura-merge-queue/<target>` first, then posts success, then fast-forwards the target. The repo's workflows run on pushes to main only, so the staging push starts no CI.
- **Aura sets it up:** `/github protect` calls aura-api `POST /v1/github/protect`. When the user is an admin on the repo and the installation grants Administration write and Commit statuses write, aura-api creates or updates the ruleset "Aura merge queue" itself, with a one-off token it then revokes. Without Administration write, it answers with the one manual step (the ruleset settings and the link).

## Wire contract (aura-hub-client `github` module, shared by aura-api and the harness)

| Route | Auth | What |
|---|---|---|
| `POST /v1/github/connect` | bearer | `{install_url, authorize_url}` |
| `GET /v1/github/callback` | browser, signed state | the confirm page |
| `POST /v1/github/confirm` | form, signed pending | stores the link, done page |
| `GET /v1/github/connections` | bearer or hub (`hub:github`) | `{app, account, repos}` |
| `DELETE /v1/github/connections` | bearer | unlink |
| `POST /v1/github/token` | bearer or hub (`hub:github`) | `{repo, repository_id?, access: member, land or read}` gives `{token, expires_at_ms, repository_id, full_name, workflows, statuses}` |
| `POST /v1/github/protect` | bearer | `{repo, branch}` gives `{ruleset_id, url}`, or 409 `GITHUB_MANUAL_STEP` |
| `GET /v1/github/app` | none | `{slug, bot_id}` |

## Harness

- `aura-engine-cloud`: `ApiRepoTokens: RepoTokens` over a small `TokenBroker` trait, with `identify` straight to GitHub using the token. Remove `runner_app`, `with_land_tokens`, `set_runner_tokens` and the own-App start check. Land permissions gain `statuses: write`, with the same drop-and-retry as workflows.
- `aura-config`: drop `AURA_GITHUB_RUNNER_APP_ID` and `_PRIVATE_KEY_PATH`.
- `aura-app`: when no env App is set, install `ApiRepoTokens`, brokered by the zID session (local hub) or the hub token (cloud hub). Add the `/github` handler: connect, status and protect.
- `aura-exec-merge-queue`: stage-then-status-then-push when the target requires the queue's status.

## Decisions

- **Key in aura-api, not on hubs.** This is the only way "nobody creates a key or env vars" holds for users. The env override stays for self-hosting.
- **Required status over a second App.** It keeps one App and needs no bypass actor. The cost is one extra push per landing.
- **Live permission check on every mint**, rather than stored repo lists. Lost GitHub access stops at once.
- **Confirm page** on connect, against link CSRF.
- **Existing cloud hubs** get the `hub:github` scope on their next grant. Until then they use the zID path or fail with a clear message.

## User-only steps (the App's settings on GitHub)

1. Permissions: add **Commit statuses: Read and write** and **Administration: Read and write** (Contents, Pull requests and Workflows stay).
2. Callback URL `https://api.aura.ai/v1/github/callback`, and turn on **Request user authorization (OAuth) during installation**. Generate a client secret.
3. Put the App's id, private key, client id and client secret into aura-api's Vercel env (`AURA_API_GITHUB_APP_ID`, `AURA_API_GITHUB_APP_PRIVATE_KEY`, `AURA_API_GITHUB_CLIENT_ID`, `AURA_API_GITHUB_CLIENT_SECRET`).
4. Accept the new permissions on the cypher-asi installation.

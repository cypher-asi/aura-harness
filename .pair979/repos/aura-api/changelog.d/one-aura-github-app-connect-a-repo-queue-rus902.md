### One Aura GitHub App: connect a repo, mint its tokens, protect its branch

##### Added

- `/v1/github/*`: aura-api holds Aura's one GitHub App (its private key
  and OAuth client secret) and mints every installation token.
  `POST /v1/github/connect` gives the install and authorize links with an
  HMAC-signed state; `GET /v1/github/callback` exchanges GitHub's code and
  shows a confirm page (CSP, no framing, no caching); `POST
  /v1/github/confirm` keeps the link; `GET` and `DELETE
  /v1/github/connections` show and forget it; `GET /v1/github/app` names
  the App.
- `POST /v1/github/token`: a one-repository token (`member`, `land` or
  `read`) for the linked GitHub account, checked live with the minted
  token (the linked user id, push access) and revoked when refused. A
  land token adds workflows and commit statuses write, each dropped when
  the installation wasn't granted it.
- `POST /v1/github/protect`: the "Aura merge queue" ruleset (required
  status `aura/merge-queue` pinned to the App, no force pushes, no
  deletion, no bypass), made or updated for a repository admin; 409
  `GITHUB_MANUAL_STEP` with the one step when the installation lacks
  Administration or Commit statuses.
- The hub-token scope `hub:github`, granted to new hub grants, for
  `/v1/github/token` and `/v1/github/connections`.
- Each user's link in `keyed_rows` (table code 57, `github_links`).
- New variables, all four or none: `AURA_API_GITHUB_APP_ID`,
  `AURA_API_GITHUB_APP_PRIVATE_KEY`, `AURA_API_GITHUB_CLIENT_ID`,
  `AURA_API_GITHUB_CLIENT_SECRET`. The App's JWT is RS256 with `ring`
  (already in the lockfile).
- `aura-hub-client`: the `github` wire module and `DeviceApi` /
  `HubApi` calls for these routes.

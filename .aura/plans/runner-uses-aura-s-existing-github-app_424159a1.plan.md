---
name: Runner uses Aura's existing GitHub App?
overview: 'Checked whether the merge queue runner can push with, and be the ruleset''s only bypass actor as, the GitHub App Aura already has. It can''t safely: keep the separate runner App, and write the reason into the docs.'
created_at: 2026-12-13T00:14:53Z
author: 390c3d0c5607c6d0969de684856efde1579f3a16cdd2ec1ae4f2d8ae959104b7
model: claude/claude-opus-5-5
machine: aura-rus899-390c
todos:
- id: research
  content: Find every GitHub App in code and config, its key location, permissions and installs
  status: pending
- id: decide
  content: Decide whether the runner can use the existing App as push identity and bypass actor
  status: pending
- id: docs
  content: Add the reason to docs/configuration.md and ship it through the merge queue
  status: pending
---

# Runner uses Aura's existing GitHub App?

Checked whether the merge queue runner can push with, and be the ruleset's only bypass actor as, the GitHub App Aura already has. It can't safely: keep the separate runner App, and write the reason into the docs.

## Todos

- [ ] Find every GitHub App in code and config, its key location, permissions and installs
- [ ] Decide whether the runner can use the existing App as push identity and bypass actor
- [ ] Add the reason to docs/configuration.md and ship it through the merge queue

<!-- end of generated header: edit below -->

## What Aura already has

There is exactly one GitHub App in the code and config: the members' App, set with `AURA_GITHUB_APP_ID` and `AURA_GITHUB_APP_PRIVATE_KEY_PATH` (`aura-config/src/env.rs`, `aura-engine-cloud/src/github/app.rs`).

- **What it does.** Every cloud agent machine pushes its branch and opens PRs with it. The hub mints a one-hour installation token per repository with Contents write and Pull requests write (`GithubApp::member_permissions`) and puts it in a boxd host-bound secret `AURA_GH_<install>_<repo>`. The machine's git and `gh` hold a placeholder, and boxd's egress proxy puts in the real token on requests to GitHub.
- **Who holds the key.** The user's desktop (`~/.aura/github-app.pem`) and, from P6b, the hub (`HUB1`). Not Vercel: aura-api, aura-gateway, aura-db and the website have no GitHub App code at all.
- **Where it's installed.** The user creates it in their own organization and installs it on the repositories cloud agents push to (for this project, `cypher-asi/aura-harness`). It is not shared with other users' repos.
- **Other GitHub credentials.** The Integrations panel's GitHub entry is the user's own `gh` login or token (`aura-engine-integrations/src/builtin/github.rs`), used only on the user's machine. No OAuth or repo-connect App exists in aura-api or the desktop app.

## Why the runner can't use it

GitHub's ruleset bypass list names an App, not an installation, a repository or a token's permissions. Any token minted from the members' App is that App to GitHub, and every agent machine can push with one: the git tool's own-branch-only check runs in the tool, so a plain `git push origin HEAD:main` or a `gh api` PR merge from a shell would go through as the bypass actor. Putting the members' App on the bypass list would let every agent skip the queue, which is exactly what the ruleset is there to stop.

## Options considered

- **Reuse the members' App for both.** Rejected: the bypass above.
- **Move the agents to a new App and give the runner the existing one.** Same number of user steps (still one new App, key and install), plus every running machine's secret would change. No gain.
- **A deploy key as the bypass actor.** Rulesets accept deploy keys, but the runner would need SSH pushes and a key on the hub; still one new credential for the user, and the App code (identity, PR calls, install link) is already built. No gain.
- **Keep the runner App (chosen).** Code is landed (a0aa01c8). The extra key sits in the same place as the members' key (the hub), so it adds no new place to protect.

## Decisions

- Keep the separate runner App and the current user steps (`docs/configuration.md`, "The merge queue runner's own App").
- Add one short paragraph to that section saying why the existing App can't be reused, so the question is answered where the steps are.
- No code change.

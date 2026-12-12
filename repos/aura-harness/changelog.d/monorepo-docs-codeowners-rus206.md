### The mono-repo plan shows what is done and what is left; CODEOWNERS

##### Changed

- `docs/monorepo.md` now lists the mono-repo steps that have landed
  (the import, per-project changelogs, `AURA_GATEWAY_*`, the gateway's
  split files) and what is left for the user: the Render switch,
  freezing and archiving the old proxy repo, the repo rename, the CI workflows
  and the axum 0.8 move.

##### Added

- `.github/CODEOWNERS` names `@real-n3o` for the harness and for
  `/gateway/`, one line each, so either can change on its own.

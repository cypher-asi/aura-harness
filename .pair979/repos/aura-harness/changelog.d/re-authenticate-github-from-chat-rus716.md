### Cloud agents can change GitHub workflows without a setting

##### Changed

- The hub's GitHub App tokens now ask for Workflows write on every mint,
  so agents on cloud machines can push changes to `.github/workflows/`
  once the App's installation has approved that permission. The
  `AURA_GITHUB_APP_WORKFLOWS` setting is gone; a `.env` that still sets
  it is ignored.
- An installation that hasn't approved Workflows write still gets a
  token for everything else, and the first token minted after the
  approval has it: restart Aura to mint one at once, or wait up to 30
  minutes.
- A push GitHub refuses for a missing Workflows permission says what to
  approve on GitHub and when the new token arrives. `docs/configuration.md`
  explains where a token's permissions come from.

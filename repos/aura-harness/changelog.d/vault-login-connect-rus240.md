### Username-and-password sign-in for integrations

##### Added

- An integration can sign in with a username and password (`AuthKind::Login`, `docs/render-network-and-vault.md`). Connect… then asks twice in the Integrations panel: the username in plain text, then the password masked. The pair is checked with the integration's health check before anything is stored, and is kept as one username-and-password entry in the vault; without a sealed store it is refused rather than written to the old sealed file. No built-in integration signs in this way yet.

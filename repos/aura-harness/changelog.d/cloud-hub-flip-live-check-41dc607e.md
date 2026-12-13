### Cloud hub flip: live check and clearer refusals

##### Fixed

- A flip to the cloud refused with 422 `HUB_BUILD_REFUSED` now says the
  hub fetches the members' build from the build provider or runner, and
  that aura-api takes it only from one shared in Aura's boxd org. It
  used to tell the user to start Aura with cloud on, which they already
  had.
- Flipping the last coordinator home with no cloud hub ever made no
  longer logs a warning that putting the hub to sleep failed.

##### Docs

- `docs/aura-in-the-cloud.md` §13 records the first live flip on main
  (2026-12-13). The coordinator moves to the cloud and back. No hub is
  made yet, for two reasons: aura-api's key can't see the desktop's
  private build runner, and boxd refuses `CreateApiKey` from any API
  key.

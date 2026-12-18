### The old one-request cloud VM launch is retired

Phase B9 of the cloud VM launch rebuild (`docs/cloud-boot/`). It is built ahead of its two landing conditions: 14 days of API logs with no launch below protocol 1, and a passing smoke run on the deployed API. So it lands only when both hold.

##### Removed

- The `select`, `diagnose`, `bootstrap` and `cancel` actions of `POST /v1/cloud/vms`, and `bootstrap` on `POST /v1/cloud/fleet`. They answer 410 with an `UPDATE_APP` launch failure, whatever an old client sends, before any account lookup or provider call. Launches go through `/v1/cloud/launches`.
- The one-request bootstrap behind them (restore, node start, claim, proxy, retain and rollback), its slot selection and occupancy diagnosis, recovery enrollment at bootstrap, the launch stages of the refusal table, their tests and the legacy-startup replay script.

##### Kept

- `list`, `get`, `hibernate`, `wake`, `destroy` and `model` on `/v1/cloud/vms`, and the `/v1/cloud/fleet` lifecycle actions, including `aura-agent-*` named machines. Machines made before the launch path are still listed, woken and destroyed as before.

##### Added

- `Prerequisite::LaunchProtocol` in `aura-launch`: the `SERVICE_NOT_READY` message the app shows when the API does not offer cloud launches.

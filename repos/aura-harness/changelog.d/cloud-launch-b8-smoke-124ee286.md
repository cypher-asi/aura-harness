### A live smoke check for cloud VM launch

The last build step of the cloud VM launch rebuild (`docs/cloud-boot/`, phase B8), before the old path is removed in B9.

##### Added

- `scripts/cloud-boot-smoke.sh` runs the real launch client against the deployed Aura API on a disposable fixture account. It launches a machine, checks its node, sleeps and wakes it, destroys it, and checks nothing is left, printing each step's time or the launch's failure. It refuses to run outside a dedicated sign-in folder, on any account but the fixture, or when the account already has machines. It isn't run in CI.
- An end-to-end test that launches against the launch router with a real in-process aura-node, so the node's own claim code takes the client's token.

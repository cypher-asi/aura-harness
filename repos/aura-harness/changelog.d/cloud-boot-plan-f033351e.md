### Cloud VM launch rebuild plan

##### Added

- `docs/cloud-boot/`: the plan to rebuild managed cloud VM launch. A
  launch becomes a durable record advanced by short, idempotent phases
  instead of one serverless request. Every failure names its phase, cause
  and next action in one error model. Each phase has tests against a fake
  provider, plus one end-to-end launch against fakes and a live smoke
  check that runs only on a disposable fixture. Nine build phases land one
  at a time without disturbing existing VMs.

# Docs

What is about every project in this repo is here; each project's own docs
are in its folder.

- [monorepo.md](monorepo.md): the repo's layout, how the projects came
  together, and what is still to do.
- [software-factory.md](software-factory.md): how agents plan, build and
  ship, through the merge queue.
- [Cloud orchestration](cloud-orchestration.md) covers managed agents,
  cloud coordinators, runner ownership, rollout and recovery checks.
- [unshipped-work.md](unshipped-work.md): how members' unshipped work is
  checkpointed to the remote, guarded across machine changes and
  restored.
- [dependency-security.md](dependency-security.md): the dependency
  advisories found on 2026-12-08 and how each was repaired.

Each project's docs:

- [`repos/aura-harness/docs/`](../repos/aura-harness/docs/): architecture,
  invariants, the CLI and API, configuration, running and development, the
  merge queue runner, and the rest of the harness's.
- [`repos/aura-gateway/docs/`](../repos/aura-gateway/docs/): the gateway's.
- [`repos/aura-db/README.md`](../repos/aura-db/README.md): aura-db's.
- [`repos/zui/docs/design.md`](../repos/zui/docs/design.md): zui's, the
  UI component framework.
- zpay, the billing service, is not in this repo: it is
  [`cypher-asi/zpay`](https://github.com/cypher-asi/zpay), served at
  `https://zpay.zero.tech`.
- [`repos/aura-api/README.md`](../repos/aura-api/README.md): aura-api's,
  the backend Aura API.
- [`repos/aura-website/README.md`](../repos/aura-website/README.md): the
  aura.ai website's.

The runner's release recovery, which is not active, is described in
[`runner-release/`](runner-release/): the signing model and the offline
check of a recovery pair.

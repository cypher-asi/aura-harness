### z-billing is gone from the repo; billing is zpay at zpay.zero.tech

##### Removed

- `repos/z-billing/`, its CI workflow and its merge-queue check. The
  queue no longer builds, lints or tests it, and `aura changelog
  --project z-billing` no longer names a project. Billing is zpay
  (`cypher-asi/zpay`), a repo of its own, served at
  `https://zpay.zero.tech`; Profile › Billing reaches it through the
  gateway as before (`docs/billing.md`).

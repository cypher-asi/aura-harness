### Billing is zpay's; the queue no longer checks `repos/z-billing`

##### Changed

- The app's Profile billing talks to zpay (`https://zpay.zero.tech`), the
  billing service, in place of the in-repo z-billing copy. `repos/z-billing`,
  its CI workflow and its queue check are gone; the merge queue no longer
  builds, lints or tests it, and `aura changelog --project z-billing` is
  no longer a project.
- Adopting a cloud machine takes the placement's owner tag and relabels a
  machine labelled for someone else, so the node accepts the plan secret
  of the owner it now runs for.

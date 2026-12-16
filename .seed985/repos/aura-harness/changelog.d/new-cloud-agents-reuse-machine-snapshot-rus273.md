### A new cloud agent starts from its project's snapshot, and a rebuild says why

##### Fixed

- A project snapshot that boxd still has a ready version of is reused
  while boxd saves its next version, or after a save failed part-way.
  Before, any status but `ready` counted as "no longer on boxd" and the
  start rebuilt the snapshot from the base, a quarter of an hour for this
  repository.
- A snapshot whose commit this checkout lost (a fresh clone, a rebase) is
  fetched from `origin` before anything is rebuilt; only a commit `origin`
  lost too rebuilds it.
- What keys a project snapshot is read at the commit it builds from: a
  folder under `repos/` that only the working tree has, or a checkout on
  another branch, no longer changes the key or the default build and so
  no longer rebuilds the snapshot.
- Saving the snapshot index before it was read no longer drops the other
  snapshots it lists.

##### Changed

- A start that builds a snapshot instead of reusing it says exactly why,
  under the boot facts `rebuilt because` and `base rebuilt because`, which
  reach the boot journal, and in the app's log: what changed
  (`repos/aura-harness/Cargo.lock changed`, `aura changed (0.1.0+protocol1
  → 0.1.0+protocol2)`, `the build command changed`), what boxd said of it
  (`aura-proj-… has no ready version on boxd (it is failed)`), or that it
  is the first build. Snapshots keep what their key is made of to tell;
  their key itself is unchanged, so existing snapshots stay in use.

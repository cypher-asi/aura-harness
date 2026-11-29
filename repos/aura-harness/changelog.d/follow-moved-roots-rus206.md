### A file a branch added under a folder moved from the top follows it

##### Fixed

- When the target moved a top-level folder whole into a subfolder (as the
  `repos/` move put `crates/` under `repos/aura-harness/`), a file a
  branch from before the move added under that folder stayed at the old,
  orphaned path, because git never renames the repo's root: #278's
  `runner/link/pause.rs` did. The merge queue and `git_ship` now move such
  files into the folder's new place in the merge commit, and say so in
  how the entry merged. A file whose new place is taken is left for the
  build to report.

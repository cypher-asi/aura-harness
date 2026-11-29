### Overlap warnings no longer count main's files as a branch's

##### Fixed

- The merge queue warned that two entries changed the same files when
  one of them had only merged main into its branch, often over
  `docs/software-factory.md`. It took the branch's files from a diff
  against the hub's own `main`, which can be older than the main the
  branch merged, so main's files counted as the branch's. Now an entry's
  files are the ones its own commits change since it left the target, as
  well as any conflict it resolved by hand when merging main. A file the
  branch really changes is still reported.

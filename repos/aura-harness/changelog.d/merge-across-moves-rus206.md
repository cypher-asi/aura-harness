### Merges carry files into folders another branch moved

##### Fixed

- When one branch moves a folder and another adds a file in it, the
  merge queue's and `git_ship`'s merges now put the file in the moved
  folder instead of stopping on a conflict a person has to settle, and
  they detect renames across moves of thousands of files. Without it,
  every branch adding a changelog fragment would be parked by the
  `repos/` move.

### Snapshot builds say why they upload the whole history

##### Added

- A project snapshot build that uploads the project's whole history
  instead of only the new commits now writes one info line in aura.log,
  `uploading the project's whole history to the snapshot builder`, with
  the size sent and the reason: a build on the base, a resumed builder,
  no snapshot commit, no upstream (built from HEAD), the project's first
  commit, a failed bundle, a bundle made for another snapshot, or none
  made. A large upload can now be traced afterwards.

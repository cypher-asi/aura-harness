### Private render inputs can be restored after a cloud member moves

##### Added

- Cloud channel members can use `private_assets` to stage exact Git-ignored
  files on their hub for one reachable teammate. Staging is not delivery: the
  recipient inspects the manifest and restores the files at the same paths.
  A successful restore reports sizes and SHA-256 hashes read back on the
  current machine. After a move the renderer must restore and verify again.

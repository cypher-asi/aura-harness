### Pass private assets between cloud workspaces

##### Added

- A cloud channel member can stage selected Git-ignored files for one
  other member. The recipient can inspect the offer and restore it at
  the same paths, including after moving to a fresh machine. Both legs
  resume after interruptions. Only a successful restore reports the file
  sizes and SHA-256 digests verified on the destination.

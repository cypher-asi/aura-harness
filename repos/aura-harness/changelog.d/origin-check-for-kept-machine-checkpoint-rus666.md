### Kept machines' checkpoints check their origin

##### Fixed

- A checkpoint saved from a machine kept for recovery now checks the
  machine's `origin` before it pushes, also when the member it goes to
  isn't placed in the cloud: the repository is then the one its project
  folder's `origin` names here. With a GitHub repository ID saved for it,
  an origin at another repository is refused and left alone, and one still
  at an earlier verified name is moved to the current name first. With no
  ID saved, the origin must be the repository's own name. A refused origin
  now says so instead of "an update is due". See
  `docs/repository-rename.md`.

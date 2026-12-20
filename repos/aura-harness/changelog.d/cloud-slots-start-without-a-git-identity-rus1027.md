### Cloud members commit without setting up git

##### Fixed

- A member on a managed cloud machine commits and ships with no manual
  step. Its machine has no git identity and its node was never told whom
  to credit, so `git_commit` and `git_ship` failed with "Author identity
  unknown". The hub now sends the commit credit with every turn, and the
  git tools commit as the credited agent (else `aura-agent`) on a machine
  where git has no identity; an identity git already has stays the
  committer.

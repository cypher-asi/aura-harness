### A new channel on another repo's checkout switches it instead of failing

##### Changed

- Creating a channel with **Existing repo** and a URL on a folder whose
  checkout's `origin` is another repo no longer stops with "is a checkout
  of …, not …". When the repo was only renamed (the old URL still lists
  the same branches, as GitHub's redirect does), its `origin` is pointed
  at the new URL and nothing else changes. When it is another repo, the
  checkout is switched to it: the old `origin` stays as a remote named
  after its repo (`zero-id`), the new repo is fetched as `origin` and its
  default branch checked out, and a local branch of that name is kept
  under `<old remote>-<branch>`, so no commit, pushed or not, is lost.
  A checkout with uncommitted changes or untracked files, or mid merge
  or rebase, is refused with what is in the way and how to clear it, and
  a URL that can't be reached is refused, both with nothing changed.
- Repo URLs are compared leniently: `ssh`, scp-style and `https` forms,
  a user or port, case, a trailing `/` and `.git` no longer make one
  repo look like two.

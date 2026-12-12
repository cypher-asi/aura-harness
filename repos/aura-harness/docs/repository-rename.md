# A renamed GitHub repository

A project's repository can be renamed or moved on GitHub (for example
`cypher-asi/old-name` to `cypher-asi/new-name`). Aura then has to send its
cloud agents' checkpoints and its merge queue runner's pushes to the new
name. It must not send them to whatever now answers at the old name. This
doc says how one verified update reaches all of them.

## Identity is GitHub's repository ID

The hub keeps one binding per repository (`aura-engine-cloud`
`repos/binding.rs`), keyed by the name the project's machines were placed
with, its **original** name:

- `id` is GitHub's immutable repository ID. The first token grant for the
  repository fixes it. It is never replaced: a later grant for another ID
  is refused, whatever its name.
- `canonical` is the name verified for that ID now.
- `aliases` are the names verified for it before.

The original name stays the key of everything already out there: the
placements, the runner machine and its labels, the queue file on the
runner's disk, and the boxd secret. A rename changes none of them, so
queued entries and unpushed commits stay where they are. The project folder
on this computer and its `origin` are never changed either.

Every repository token is minted by ID (`repository_ids`). GitHub's answer
names the repository it scoped the token to, and that ID and name must
match the binding. A channel or project label is never taken as identity.

## Refreshing a rename

There are two entry points. Both call
`CloudHub::refresh_project_repository`, and both verify the same way:

- **`refresh_repository`**, an app tool offered to a channel member placed
  in the cloud with a GitHub repository:

  ```json
  {"candidate": "owner/name", "repository_id": 1147726526}
  ```

  `repository_id` is optional. The repository is the one the member was
  placed with, never one it names. The answer is
  `{"canonical": ..., "repository_id": ...}`.
- **Info → Project → Edit repository**, in the channel's INFO tab. Type the
  new `owner/name`, and optionally the repository ID to check it.

Nobody has to look up or confirm the ID. It is recorded from what GitHub
reports, and an ID that an agent or the user gives is only compared with
that report.

### The first refresh records the ID

A repository with no ID recorded yet (one placed before IDs were kept, like
#zpay) gets one only when GitHub confirms all of this:

1. The App can mint a token for the candidate by name. The grant reports
   the candidate's ID and name. A repository the App can't reach is
   refused.
2. GitHub serves that same repository at the project's original name.
   After a rename, GitHub redirects the old name to the repository it
   became (`GET /repos/<old owner>/<old name>`, read with that token). A
   candidate that is not what the old name became is refused, even when
   the App can reach it. So a member can't point its project at another
   repository its credentials happen to cover.
3. A given `repository_id` must equal the reported ID.

The ID is then saved. It can't be saved twice: a concurrent first save
fails rather than replacing it.

### Later refreshes keep the ID

With an ID recorded, the token is minted by that ID for the candidate, and
the grant must name the candidate. A given `repository_id` that differs
from the recorded one is refused. Nothing replaces a recorded ID.

### What a refresh does

1. Checks the repository as above. If any check fails, nothing is saved
   and the secret keeps its value.
2. Saves the binding, then rotates the original secret's value. The
   placeholder stays, so running machines use the new token on their next
   request.
3. Gives the new name to each clone with `git remote set-url origin`: the
   runner's clone and every placed member's workspace. It does this only
   when the clone's origin is the plain `https://github.com/...` URL Aura
   provisioned, at a name known for the ID, with no `pushurl` or URL
   rewrite. Anything else is refused and reported, never overwritten.

A refresh that stops part way returns an error. Retry it with the same name.
The saved aliases still match clones that kept an earlier name. A project
that also has another operator's machines is refused whole.

### Fixing #zpay

Once the #zpay node runs this build, any #zpay member placed in the cloud
calls:

```json
refresh_repository {"candidate": "cypher-asi/zpay"}
```

(optionally with `"repository_id": 1147726526` to check it). The answer
should be `{"canonical": "cypher-asi/zpay", "repository_id": 1147726526}`.
After that the runner and the checkpoints use `cypher-asi/zpay`. A
checkpoint retried then pushes the member's unpushed commits.

## Writes check the destination

- The merge queue runner gets the ID in its spec (`RunnerSpec::repository_id`)
  and answers it on every page. Before each push or GitHub call it takes a
  shared lock on `<git-common-dir>/aura-repository.lock`, reads the
  effective push URL, and checks that GitHub gives that name the pinned
  ID. A runner with a GitHub origin and no ID refuses to start. A runner
  whose build doesn't answer the ID (one from before the check) is linked
  all the same and upgraded onto the hub's build between entries: it lands
  either way, and holding it only kept the hub from reading its queue
  (2026-12-07, q1389 to q1398). One that answers another ID is refused.
- A checkpoint checks the workspace's fetch and push URLs against the
  binding under the same shared lock before it pushes. When its first push
  is refused for authentication, it retries once with the placement's own
  repository secret, never another member's. A refused origin fails the
  checkpoint with "origin isn't the project's verified GitHub repository;
  nothing was pushed".
- A checkpoint from a machine kept for recovery (`hub/kept.rs`) goes to its
  recipient's repository: the one the recipient was placed with when it is
  in the cloud, else the GitHub origin of its project folder here, read as
  a placement reads it. The check is the same either way:
  - With an ID saved for that repository, the kept machine's origin must be
    a name verified for the ID. A refresh never reaches kept machines, so
    an origin still at an earlier verified name is first moved to the
    current one, with the refresh's own script and exclusive lock. Any other
    origin, a push URL or a URL rewrite is refused and left as it is, and
    nothing is pushed. The kept machine never borrows the recipient's token.
  - With no ID saved, the origin must be the repository's own name, as for
    a placed member.
  - A project with no GitHub origin has nothing to check, as a placement
    without one.
- A refresh takes the lock exclusively, so no write uses a name the refresh
  is replacing.

## Cloud credentials

A claim's git credential helper only reads the placeholder
(`git credential-store get`). Git's own `store` helper erased it after one
refused push, and every later push then failed with "terminal prompts
disabled".

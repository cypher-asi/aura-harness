# A renamed GitHub repository

A project's repository can be renamed or moved on GitHub (for example
`cypher-asi/z-billing` to `cypher-asi/zpay`). Aura then has to send its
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
`CloudHub::refresh_project_repository`:

- **Info → Project → Edit repository**, in the channel's INFO tab. Type the
  new `owner/name`. A repository whose ID was never verified (one placed
  before IDs were kept) also needs its **Repository ID**, which GitHub
  shows on the repository's API page (`api.github.com/repos/<owner>/<name>`,
  field `id`). Only a user can confirm that ID. It never overrides an ID
  already pinned.
- **`refresh_repository`**, an app tool offered to a channel member placed
  in the cloud with a GitHub repository: `{"candidate": "owner/name"}`.
  The repository is the one the member was placed with, never one it
  names, and its ID must already be pinned. The answer is
  `{"canonical": ..., "repository_id": ...}`.

The refresh:

1. Mints a token for the candidate scoped by the pinned ID. A name GitHub
   reports under another ID fails here, and nothing changes.
2. Saves the binding, then rotates the original secret's value. The
   placeholder stays, so running machines use the new token on their next
   request.
3. Gives the new name to each clone with `git remote set-url origin`: the
   runner's clone and every placed member's workspace. It does this only
   when the clone's origin is the plain `https://github.com/...` URL Aura
   provisioned, at a name known for the ID, with no `pushurl` or URL
   rewrite. Anything else is refused and reported, never overwritten.

A refresh that stops part way returns an error. Retry it with the same name.
The saved aliases still match clones that kept an earlier name. A
project that also has another operator's machines is refused whole.

## Writes check the destination

- The merge queue runner gets the ID in its spec (`RunnerSpec::repository_id`)
  and answers it on every page. Before each push or GitHub call it takes a
  shared lock on `<git-common-dir>/aura-repository.lock`, reads the
  effective push URL, and checks that GitHub gives that name the pinned
  ID. A runner with a GitHub origin and no ID refuses to start. A runner
  whose build doesn't answer the ID is held, and the hub keeps the queue.
- A checkpoint checks the workspace's fetch and push URLs against the
  binding under the same shared lock before it pushes. When its first push
  is refused for authentication, it retries once with the placement's own
  repository secret, never another member's.
- A refresh takes the lock exclusively, so no write uses a name the refresh
  is replacing.

## Cloud credentials

A claim's git credential helper only reads the placeholder
(`git credential-store get`). Git's own `store` helper erased it after one
refused push, and every later push then failed with "terminal prompts
disabled".

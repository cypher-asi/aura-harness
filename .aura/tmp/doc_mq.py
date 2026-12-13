p = '/workspace/repos/aura-harness/docs/merge-queue-runner.md'
s = open(p).read()
pairs = [
("""**GitHub access.** The runner uses a GitHub App installation token of
its own, from an App of its own when `AURA_GITHUB_RUNNER_APP_ID` names
one (else the agents' App), kept as a boxd host-bound secret,""",
"""**GitHub access.** The runner uses an installation token of its own
from Aura's one GitHub App (minted by aura-api for the user's hub, or by
a self-hosted App's key), kept as a boxd host-bound secret,"""),
("""the node's git and `gh` files; nothing logs it. Its token has
`contents`, `pull_requests` and `workflows` write, so it can land a
change to `.github/workflows/`; the agents' token""",
"""the node's git and `gh` files; nothing logs it. Its token has
`contents`, `pull_requests`, `workflows` and `statuses` write, so it can
land a change to `.github/workflows/` and post the `aura/merge-queue`
status a protected target requires (\"The queue's status on a protected
target\", §4); the agents' token"""),
("""- **One GitHub App.** The runner's token and the agents' come from the
  same App, so GitHub sees one bot: a branch ruleset can't let only the
  queue push the target. Fencing the target to the queue needs a second
  App for the runner (a follow-up); until then the agents' token can
  still push it, as before.""",
"""- **One GitHub App, fenced by a status.** The runner's token and the
  agents' come from the same App, so GitHub sees one bot and a bypass
  list can't tell them apart. Only the runner's token has Commit
  statuses write, and a protected target requires the `aura/merge-queue`
  status from that App with no bypass actor, so an agent's push to it is
  refused (\"The queue's status on a protected target\", §4)."""),
("""## 5. The lease
""",
"""### The queue's status on a protected target

`/github protect` (or a ruleset made by hand) protects a target so only
the queue lands on it: a ruleset requiring the status `aura/merge-queue`
from Aura's GitHub App, blocking force pushes and restricting deletions,
with nobody on its bypass list (configuration.md, \"Only the merge queue
lands on `main`\"). GitHub checks a pushed commit's statuses when the
push arrives, and takes a status only on a commit it already has, so the
land step reads the target's required checks once (above) and, when they
name `aura/merge-queue` or can't be read:

1. pushes the tested merge to `aura-merge-queue/<target>`, a branch of
   the queue's own, force-updated each landing and left in place after
   (`integrate/stage.rs`); a failed push holds or fails the entry as a
   failed landing push does;
2. posts success on the entries' heads and on that merge; the merge's
   status must take, else nothing is pushed and the queue holds, saying
   the runner's token likely lacks Commit statuses write;
3. fast-forwards the target to that merge, as before.

A target that doesn't require the status lands as before: no staging
push, and the statuses stay best-effort. The repository's workflows run
on pushes to `main`, so the staging push starts no CI.

## 5. The lease
"""),
]
for old, new in pairs:
    assert old in s, old[:50]
    s = s.replace(old, new, 1)
open(p, 'w').write(s)
print('ok')

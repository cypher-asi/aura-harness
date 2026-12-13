p = '/workspace/repos/aura-harness/docs/cloud-isolation.md'
s = open(p).read()

old1 = '''  - Create the merge queue runner's own GitHub App, set
    `AURA_GITHUB_RUNNER_APP_ID` and its key, and protect each target
    branch with a ruleset whose bypass list holds only that App (I8,
    section 10; the steps are in configuration.md, "The merge queue
    runner's own App").
'''
new1 = '''  - Give Aura's one GitHub App the Commit statuses and Administration
    permissions, its callback URL and OAuth-during-install, put its key
    and client secret in aura-api (configuration.md, "Where a token's
    permissions come from"), then run `/github protect` on each target
    (I8, section 10; configuration.md, "Only the merge queue lands on
    `main`").
'''
assert old1 in s, 'old1'
s = s.replace(old1, new1)

start = s.index("- **The runner's own App.** With `AURA_GITHUB_RUNNER_APP_ID` and")
end = s.index('- **Left.** The local fallback queue')
new2 = '''- **One App, a status only the runner posts.** Members and the runner
  mint from Aura's one App, held by aura-api (the key never reaches a
  hub or a machine). The runner's `AURA_GHQ_` token is the only one
  with Commit statuses write (`github/app.rs`, `land_permissions`;
  `github/broker/` for tokens through aura-api); a member's has
  Contents and Pull requests alone. Each target requires the status
  `aura/merge-queue` from that App, blocks force pushes and deletions,
  and has no bypass actor (`/github protect`, aura-api's
  `POST /v1/github/protect`). A commit reaches the target only after the
  queue tested it: the queue pushes the tested merge to
  `aura-merge-queue/<target>`, posts the status, then fast-forwards the
  target (`aura-exec-merge-queue` `integrate/stage.rs`). An agent machine
  can't get the runner's credentials: a machine asking for an `AURA_GHQ_`
  secret is refused (`fleet/provision.rs`). Choices:
  - A required status rather than a second App on a bypass list (the
    earlier `AURA_GITHUB_RUNNER_APP_*`, removed): a bypass list names an
    App, not a token, and a second App meant every user creating one and
    keeping its key. With no bypass actor, no identity at all updates the
    target around the queue.
  - The status is required only where the user protected the target; the
    queue stages and requires its own status only there, so an
    unprotected repository lands as before.
  - aura-api mints only while the linked GitHub account can push to the
    repository, checked on every mint, so a hub of a user who lost access
    gets nothing.
  - The runner's machine still lists the members' secret, only so a node
    older than this build (which refuses `AURA_GHQ_` names) is claimed
    until its upgrade; its token can't post the status, so on a protected
    target its landings hold until then.
  - `hub/queue_runner/tests.rs`, `repos/read_tests.rs`,
    `github/tests/permissions.rs` and the queue's `staged_status` tests
    cover it.
'''
s = s[:start] + new2 + s[end:]

old3 = '''- **Left.** The local fallback queue (the runner off, the hub landing on
  the user's machine) pushes with the user's own GitHub login, which the
  ruleset refuses unless the user adds themselves to the bypass list: a
  runner that is off holds merges until it is back.'''
new3 = '''- **Left.** The local fallback queue (the runner off, the hub landing on
  the user's machine) pushes with the user's own GitHub login, whose
  commits lack the queue's status, so a protected target refuses them: a
  runner that is off holds merges until it is back.'''
if old3 in s:
    s = s.replace(old3, new3)
else:
    print('old3 not found')
open(p, 'w').write(s)
print('ok')

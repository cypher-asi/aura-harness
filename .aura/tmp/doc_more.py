import re
base = '/workspace/repos/aura-harness/docs/'

def edit(name, pairs):
    p = base + name
    s = open(p).read()
    for old, new in pairs:
        if old not in s:
            print(name, 'MISSING:', old[:60])
            continue
        s = s.replace(old, new, 1)
    open(p, 'w').write(s)

edit('aura-in-the-cloud.md', [
    ("| GitHub App key | `~/.aura/github-app.pem` | The hub's vault; the hub mints installation tokens (30 to 60 min) for machines and the runner, as it does now |",
     "| GitHub App key | aura-api (Aura's one App; `~/.aura/github-app.pem` only for a self-hosted App) | Not on the hub: the hub asks aura-api for one-repository installation tokens (30 to 60 min) for machines and the runner with its hub token (`hub:github`), and aura-api mints only while the user's linked GitHub account can push (§5, \"GitHub: one App\") |"),
    ("  credential the user has: a boxd key for the fleet, the GitHub App key,\n  plan tokens,",
     "  credential the user has: a boxd key for the fleet, GitHub token minting\n  through aura-api, plan tokens,"),
    ("## 6. Clients\n",
     """### GitHub: one App

Aura has one GitHub App, the one whose bot signs agents' commits. aura-api
holds its private key and client secret; no hub, device or machine does.
A user connects a repository from inside Aura (`/github connect`):
GitHub's install or authorize page sends them back to aura-api, which
shows the GitHub account and repositories it will link and links them on
**Connect**. From then on the user's hub, local with the zID session or
cloud with its hub token, asks aura-api for each installation token
(`POST /v1/github/token`), and aura-api mints it only while that GitHub
account can push to the repository, checked live. Members' tokens carry
Contents and Pull requests; the runner's also Commit statuses and
Workflows. A protected target (`/github protect`) requires the status
`aura/merge-queue` from the App, which only the runner's token can post,
so only the merge queue lands on it (configuration.md, \"Only the merge
queue lands on `main`\"). Aura's own developers connect aura-harness the
same way.

## 6. Clients
"""),
])

edit('integrations.md', [
    ("| GitHub (cloud) | GitHub App key path in `.env` (`AURA_GITHUB_APP_*`, `aura-config/src/cloud`); per-repository installation tokens kept as boxd host-bound secrets (`aura-engine-cloud/src/github`, `repos.rs`) | `.env` |",
     "| GitHub (cloud) | Aura's one GitHub App, its key in aura-api: `/github connect` links the user's GitHub account, and the hub asks aura-api for installation tokens (`aura-engine-cloud/src/github/broker`); a self-hosted App's key path in `.env` (`AURA_GITHUB_APP_*`) instead. Tokens kept as boxd host-bound secrets (`repos.rs`) | aura-api, or `.env` |"),
])

edit('cloud-isolation.md', [
    ("plan sign-ins, the GitHub App key, the vault key and the store key | The user |",
     "plan sign-ins, a self-hosted GitHub App's key (Aura's own App key stays in aura-api), the vault key and the store key | The user |"),
    ("From P6b: the vault (integration secrets), plan refresh tokens, the GitHub App key, a boxd key",
     "From P6b: the vault (integration secrets), plan refresh tokens, a self-hosted GitHub App's key if any (Aura's App mints through aura-api, `hub:github`), a boxd key"),
])
print('done')

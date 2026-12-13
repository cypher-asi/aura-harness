p = '/workspace/repos/aura-harness/docs/configuration.md'
s = open(p).read()
start = s.index('Pushing needs a GitHub App:\n')
end = s.index("### Where a token's permissions come from")
new = '''Pushing goes through Aura's GitHub App, the one whose bot (`cypher-asi-aura[bot]`) signs agents' commits. There is one App for everyone: nobody creates an App, a private key or a variable. aura-api, Aura's hosted backend, holds the App's key, and your hub asks it for tokens.

To connect a repository, type `/github connect` in Aura. Aura posts two links in the chat:

1. **Install**: GitHub's page for installing the Aura App. Pick the account and the repositories, then confirm.
2. **Already installed?**: GitHub's authorize page, for an App that is already installed on the account (by you or an owner of the organization).

GitHub sends you back to aura-api, which shows which GitHub account and repositories it is about to link to your Aura account. Press **Connect**. Aura sees the link within a few seconds and says which repositories are connected. `/github` shows the link and its repositories, and `/github disconnect` removes it. When an organization needs an owner to approve the App, GitHub sends the owner a request. Run `/github connect` again once it's approved.

Your hub asks aura-api for a token when it needs one: as you, with your zID sign-in, on this computer; or with its hub token (scope `hub:github`) on a cloud hub. aura-api mints the token only while your linked GitHub account can push to the repository. It checks this live, every time it mints, so access you lose on GitHub stops working at once. A cloud hub granted before this change gets the `hub:github` scope when its grant is next extended.

| Variable | Default | Meaning |
|---|---|---|
| `AURA_GITHUB_APP_ID` | unset | Self-hosting only: an App of your own, whose key this machine holds, instead of Aura's App through aura-api. The App's client ID (`Iv23li…`) or numeric App ID. |
| `AURA_GITHUB_APP_PRIVATE_KEY_PATH` | unset | Self-hosting only: that App's private key (PEM), read on this machine only; `~` expands. |

A machine never holds the key or a token. The hub mints a one-hour installation token limited to the project's one repository and the permissions below. It stores the token as a boxd secret named `AURA_GH_<install>_<repo>` (`<repo>` is 8 hex characters hashed from `owner/name`), bound to `github.com` and `api.github.com` and replaced in request headers only. The machine's git credential store and `gh` config hold only the secret's `bxds_…` placeholder, and boxd's egress proxy puts the real token into requests to GitHub. Tokens are minted again 30 minutes before they expire and the secret is updated in place, so running machines keep pushing for at least half an hour after the app closes. Commits, pushes and pull requests are by `<app-slug>[bot]`.

Before the repository is connected, or while the App isn't installed on it, the secret holds `bxds_e5f7e70b3ce1250e9aaa41ef502128c9`. The agent still commits on its branch and pulls still bring the commits back. A push fails, though, saying to run `/github connect`, or showing the App's install link when the App isn't on the repository. A project with no `origin`, or one not on GitHub, gets no secret and no remote on the machine. The HOST tab's GIT section shows the agent's branch, the tip last fetched here, the repository and the state of its token.

### Only the merge queue lands on `main`

Members and the merge queue runner push with tokens from the same App, so a ruleset's bypass list can't tell them apart: a bypass list names an App, not a token. They differ in their permissions instead:

| Token | Permissions | Held by |
|---|---|---|
| Member (an agent's) | Contents and Pull requests write | The agent's machine (`AURA_GH_…`) |
| Runner's (land) | A member's, plus **Commit statuses** and **Workflows** write | The runner's machine only (`AURA_GHQ_…`) |
| Read | Contents read | The build provider |

`main` requires the commit status `aura/merge-queue`, and the requirement is pinned to the Aura App. Only the runner's token can post that status. Before the queue fast-forwards `main` to a tested merge, it pushes that merge to `aura-merge-queue/main` and posts success on it. A commit made any other way has no such status, so GitHub refuses it on `main`. That covers a member's `git push origin HEAD:main` from its shell, a pull request merged through `gh api`, and a person's push. A status posted by a person or by GitHub Actions doesn't count, because of the App pin. Nobody is on the bypass list.

To protect a connected repository, type `/github protect` in its channel (`/github protect <branch>` for a target other than `main`). aura-api creates the ruleset "Aura merge queue" itself, or updates it. The ruleset requires `aura/merge-queue` from the Aura App, blocks force pushes and restricts deletions. aura-api does this only for an admin of the repository, and only when the App's installation grants **Administration** and **Commit statuses** write. Otherwise it answers with the one step to take yourself. That step is either to accept the App's permission request on the account, or to add the same ruleset at the repository's Settings → Rules → Rulesets.

### Why one App, and not a second one for the runner

An earlier design gave the runner an App of its own (`AURA_GITHUB_RUNNER_APP_*`), the only identity a ruleset let past. It needed everyone to create a second App and keep its key. The required status gives the same guarantee with the App Aura already has, and it needs no bypass actor, so no identity at all can update `main` around the queue. That also covers a stolen member token and the repository's own admins, until they edit the ruleset. It costs one extra push per landing, the push to `aura-merge-queue/<target>` that lets GitHub take the status. The repository's workflows run on pushes to `main` only, so that push starts no CI.

The limit: a person with push access who signs in to Aura could have aura-api mint a runner's token and post the status by hand. That needs the same access as queueing the change, and every status names who posted it.

'''
s = s[:start] + new + s[end:]
old_perm = '''The App's installation decides them, not a user's sign-in or scopes: no one signs in to GitHub for cloud pushes, and the user's own GitHub login (`gh auth login`, the Integrations panel's token) is used only by the merge queue and the REPO tab on this machine. An agent's mint asks for contents and pull requests write; the merge queue runner's also asks workflows write. When the runner's installation hasn't granted Workflows write, GitHub refuses the request (422, "The permissions requested are not granted to this installation"), and the hub mints again without it, so every other push keeps working and only a change to `.github/workflows/` is refused.'''
new_perm = '''The App's installation decides them, together with what the linked GitHub account may do on the repository. The user's own GitHub login (`gh auth login`, the Integrations panel's token) is used only by the REPO tab on this machine. An agent's mint asks for contents and pull requests write. The merge queue runner's also asks workflows and commit statuses write. When the installation hasn't granted one of those two, GitHub refuses the request (422, "The permissions requested are not granted to this installation"), and the token is minted again without it. Every other push keeps working. Without Workflows, a change to `.github/workflows/` is refused. Without Commit statuses, a protected `main` refuses every landing, and the queue holds with that reason.

The Aura App's own settings on GitHub need these repository permissions: **Contents**, **Pull requests**, **Workflows**, **Commit statuses** and **Administration**, all read and write, plus **Metadata** read. The **Callback URL** is `https://api.aura.ai/v1/github/callback`, and **Request user authorization (OAuth) during installation** must be on. aura-api holds the App's id, private key, client id and client secret (`repos/aura-api/README.md`, "GitHub").'''
assert old_perm in s, 'perm paragraph'
s = s.replace(old_perm, new_perm)
open(p, 'w').write(s)
print('ok')

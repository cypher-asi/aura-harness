# Managed member placement

A user has no fixed number of cloud VM slots: each member placed on cloud gets a machine of its own, and a launch either takes a free machine name of the user's or makes a new one. The original account name is ordinal zero. Additional names append a canonical decimal ordinal (`-1`, `-2`, …). Ordinals are bounded only by their `smallint` column (migration 0013), not by any entitlement. A sleeping VM still holds its name and its member: that member is told to wake it, and other members take the next free name. Any `vm_slot_grants` row, or project write access, permits launch; a grant is spend authority, never a count. No environment setting authorizes an account, and a signed-in account alone does not. boxd's own account quota still applies: when reached, boxd refuses the create (`PROVIDER_REFUSED`, `RESOURCE_EXHAUSTED`).

## Rollout and authorization

Apply aura-db migrations 0011 and 0013 before deploying the API; aura-api applies them itself at startup. Older desktop clients post `action=bootstrap` to `POST /v1/cloud/fleet`; that route places only the account's primary (ordinal zero), by decision, and is not widened. `/v1/cloud/launches` (the current app) and `/v1/cloud/vms` place any number of members, each on the next free name. Confirm provider quota and billing authorization separately before a privileged operator writes a `vm_slot_grants` row for the exact `(org_id, user_id)`. Application access to grants must be read-only under tenant RLS. Revocation prevents future launches; it does not cancel a committed reservation or release a machine. Do not roll back the schema with multiple reservations present.

## Safety contract

Selection takes a member ID, not an entitlement or a provider name. It proposes the lowest free ordinal: one with no reservation and no machine of its name at boxd, so a name a destroyed machine left is used again before a new one. A boxd machine without a reservation keeps its name and is skipped, never adopted; one request passes at most four such names (`MAX_UNRESERVED`, on both `/v1/cloud/launches` and `/v1/cloud/vms`), by decision, then answers `CAPACITY_EXHAUSTED` (`next: contact_support`) listing them. Each costs a boxd read; the bound keeps one start from spending its time budget on leftovers. It limits orphans passed per start, not how many machines a user has. Bootstrap verifies the pin and authorization, checks the proposed name, and atomically reserves before creating. Global user/ordinal and user/member uniqueness prevent double allocation even across tenant contexts. Selection is not a lease: a concurrent loser stops (`VM_SLOT_OCCUPIED`, select again) rather than looping or silently changing a signed plan. Unknown outcomes stay reserved. A launch just started is dated at reserve, so another member's start does not sweep it until it has been idle for ten minutes.

Old rows remain in the primary slot with no invented member identity. A retained recovery record matching the original instance, private labels and generation, or two agreeing read-only lookups of its labels, is required to tell whose it is before placing another member beside it. If that proof is missing, placement stops for reconciliation: a second machine for its member must not be made. Never backfill from names. An exact existing member uses the separate verified recovery path, not a new allocation. Ordinary placement cannot restore an unverified member. The client checks the selected owner namespace, then the exact bootstrap receipt before publishing. Local roster absence is not permission to sweep managed machines.

A node opens workspace seeding and managed work recovery only for a claimed name of this canonical form, slot 0 or any ordinal, whose owner hash matches the claim's owner tag. Hub and node share one rule (`aura_engine_cloud::vm_names`), so a slot the API can place is a slot whose workspace the node accepts.

`CAPACITY_EXHAUSTED` (`VM_CAPACITY_EXHAUSTED` on the old path) now means placement is blocked by a machine whose member cannot be read; destroy it if it is not needed. `VM_SLOT_OCCUPIED` can also indicate contention or uncertain identity. Review the existing recovery evidence; do not reassign or wake an incumbent to make room.

## Build tools on a managed machine

A managed slot starts from the image the Aura API pinned, which has a C toolchain but no Rust and not every library a project links against. What a project needs to build is its own to say: a script at `.aura/cloud-setup.sh` in the repository, which installs it. This repo's installs the missing system packages (`cmake`, `clang`, `libclang-dev`, `libssl-dev`, `libdbus-1-dev`, `ripgrep`), rustup from a pinned `rustup-init` checked against its SHA-256, the toolchain `rust-toolchain.toml` names, links to `cargo` and its tools in `/usr/local/bin` (the node's `PATH` was fixed before `~/.cargo/bin` existed), and downloads the harness's crates so a first build compiles instead of downloading.

1. The machine's node runs the script once, right after it checked out the workspace the hub seeded and before the agent's first turn (`handlers/cloud/setup.rs`). It runs as the machine's user at the top of the checkout, with the variables an agent's commands get and not the node's whole environment, for at most 20 minutes, cut off after 5 minutes without output.
2. The outcome is kept in the node's data folder (`cloud-setup.json`, the output in `cloud-setup.log`), outside the workspace. A node that restarts answers from it and does not run the script again; a run its restart cut off reads as failed.
3. `GET /v1/workspace/setup`, behind the node token, answers the state (`none`, `running`, `done`, `failed`), how long it took, why it failed and the last 2 KiB of its output.
4. The hub's placement asks that route after the upload, within the file sync stage (`hub/place/managed/setup.rs`). While the script runs, the placement's console shows "installing the project's build tools" for up to ten minutes, then records "build tools: installed in Ns".

A setup never fails a placement. A script that failed, a wait that ran out and a node that can't be asked are shown in the console with the reason and the end of the script's output, and the agent starts on a machine without the tools. A project without the script and a node from before the route show nothing. Machines seeded before the script existed don't get the tools: the script runs only on a fresh checkout.

### The pre-ship check there

A seeded workspace has no `origin`, so `git_ship` can't fetch the target and merges nothing; the hub publishes the branch (next section). Before it asks the hub, `git_ship` runs the pre-ship check the commit the machine was seeded at names (`preship` in that commit's `.aura/merge-queue.toml`, never the branch's), at the top of the checkout with `AURA_QUEUE_BASE` set to the seeded commit, so the check covers what the branch changed since (`git_tool/preship/seeded.rs`). It gets what is left of the ship's nine minutes after two kept back for the hub's push. The tool's `preship` field always says what happened:

- **Passed:** `passed in Ns on this machine, against the commit it was seeded at (<commit>)`.
- **Failed:** the ship stops, nothing is published, and the error ends with the check's output. The commit stays on the branch.
- **Could not run:** the shell could not start it or exited 126 or 127 (a program it needs is missing, as on a machine whose setup failed). The ship goes on and says `could not run on this machine (exit 127: ...); shipped anyway, the merge queue checks it`.
- **Ran out of time:** `did not finish within Ns on this machine ...; shipped anyway, the merge queue checks it`. A first build of a Rust change on a two-core slot does not fit in seven minutes; what cargo compiled before the cut-off is kept, so a later ship starts further along.

`preship` is `null` only when the seeded commit names no check, or the workspace was not seeded by a hub (a local repository without a remote).

## Shipping from a managed machine

A managed machine's workspace is seeded from a git bundle: it has no `origin`, holds no GitHub credential and has no branch but the agent's own, by decision. The hub on the user's computer publishes what the agent ships.

1. `git_ship` on the machine commits, then asks the hub over the mesh link to publish the branch (`aura_ship_home`, sent as an integration call) and waits for the answer.
2. The hub asks the machine's node for the branch as a bundle of the commits past what it seeded (`GET /v1/workspace/branch-bundle`, with the node token of its claim).
3. It fetches the bundle into the project under `refs/aura-cloud/shipped/<branch>`. No branch, index or working tree file of the user's checkout changes. The shipped commit must be on that branch.
4. It pushes the branch to the project's `origin` with the user's own git credentials (`CloudHub::ship_home`, `git_tool::publish_branch`) and answers. `git_ship` then reports the branch queued from `origin`, and the merge queue takes it as any other push. A project without `origin` keeps the commits and queues them for a local landing.

A ship the hub did not publish fails: `git_ship` returns an error that says the commit is kept on the branch, that nothing was queued, and why (the app is closed, the app is older than the machine and does not know the call, `origin` refused the push, the branch has someone else's commits on `origin`). It never reports a branch queued whose commit did not leave the machine.

Only the agent's own branches are taken: the one its machine is pinned to and task branches with its code. The target and protected branches are refused. `origin`'s copy of the branch is replaced only when everything it has that the machine lacks is a merge or is on the target already (the tested merge the queue leaves on a pull request's branch); anyone else's commit there refuses the push.

Two more things a seeded workspace lacks are stood in for on the machine. Git has no identity there, so the git tools commit as the credited agent, which the hub sends with every turn, else as `aura-agent`. And there is no local target branch, so `git_start_task` starts a task at the commit the hub seeded (`refs/aura/hub-head`).

### Machines and apps of different ages

- **A new machine with an app from before this:** the ship fails, since the app does not know the call. Update and restart the app.
- **A machine from before this with a current app:** its `git_ship` still reports "queued" without asking. The hub then does the same steps when the queue's admission sees the push. Its node has no bundle route, and a managed machine's node is installed at launch and can't be updated in place, so the hub reads the branch another way: every node serves its workspace's files, and a commit git has not packed yet is one file per object under `.git/objects`. The hub reads the shipped commit's own object, then the objects it reaches that the project lacks, has git store each one and checks that the id git gives it is the id it was read under, and takes the branch from the scratch repository they are kept in (`hub/pull/loose.rs`, `delta/loose.rs`). At most 5,000 objects and 64 MiB are read. The commit's own file is read even when the project already has the commit (under a ref someone made by hand, say): the file is what shows the machine holds it, and the branch is then published like any other. A commit the project has and the machine gives no file for is published only when `origin` has it already. A machine whose git packed its objects (it does so on its own only after several thousand loose ones) can't be read this way; the hub then refuses the entry and sends the agent an urgent notice saying the branch was not queued and why. Commits left on such a machine by ships that failed before this come off the same way: the member calls `git_ship` again.

Not covered yet: a managed machine never receives the target's newer commits, so each branch it ships starts from the commit it was seeded at and a conflict with the target can't be resolved there; and the hub's list of a machine's "unpushed" commits (`cloud_status`) does not know what was published this way. A pull or recall brings the pinned branch home through the same node route; task branches that were never shipped are not listed on a managed machine and stay there.

## Checkpoints from a managed machine

A checkpoint (`docs/unshipped-work.md` at the top of the repo) is a push to `origin`, which a managed machine can't make. The node's own save hands the commit to a recovery broker on the machine's host (`managed-node-broker.md`); no machine has that broker, so every save through it was refused with "managed repository recovery access unavailable or unverified". The hub carries the checkpoint instead, as it carries a ship, with routes every node has (`hub/checkpoint/carried.rs`):

1. It reads where the workspace is from its git files (`.git/HEAD`, the branch's ref file or `packed-refs`) over `/api/read-file-part`.
2. It asks the node for the working tree as a git tree (`GET /v1/workspace/patch`, the route a pull uses; only the tree's id is used), and reads `HEAD` again: a branch that moved meanwhile is read once more.
3. It brings what the project lacks into it: the branch as a bundle where the node has that route and the branch is an `aura/` one, everything else from the machine's object files, each object stored by git and kept only under the id it was asked for (`hub/pull/loose/work.rs`). The work is kept at `refs/aura-cloud/carried/<member>` until the checkpoint is confirmed.
4. It commits the tree on the branch tip with the previous checkpoint as second parent, pushes `refs/aura/wip/<member>/<branch>` without force with the user's own git credentials and confirms it with `ls-remote` (`git_tool::checkpoint::checkpoint_carried`). No branch, index or working tree file of the project changes.

What a checkpoint taken this way leaves out is listed as skipped, never passed over:

- A file larger than 32 MiB, files past the project's checkpoint size limit, and files past the 64 MiB one read may take. Commits and folders are never left out; a read that can't hold them fails.
- `.env` and `.env.*` files the workspace changed, which the node's tree never holds. The node is asked which files changed (the inspect operation); a node that can't say leaves this unchecked.

What can't be saved this way fails with its reason, and nothing is pushed:

- **Packed objects.** Object files are all a node from before the bundle route gives, and git packs them after several thousand (or on `git gc`). The member ships its branch instead. On a current node only a file that was staged and then packed is affected.
- **A node whose patch names no tree** (older than any managed slot in use).
- **More than 5,000 new objects** in one read.

A save that failed after the work reached the project leaves it at `refs/aura-cloud/carried/<member>` on this computer.

It costs a patch of everything since the seeded commit on every checkpoint, since that is the route's answer, and one request per object on a node without the bundle route: the first checkpoint of a long branch there is the slow one, later ones read only what is new.

Restoring a checkpoint onto a managed machine still needs the broker, so it does not happen. A member placed on a freshly seeded machine while `origin` holds a checkpoint of its work is told so at its next turn (the checkpoint, its time, and to ask its coordinator to recover it) instead of starting over unaware; a machine that already holds the checkpoint, or has work of its own, is left as it is and nothing is said (`hub/checkpoint/on_origin.rs`).

`git_checkpoint` called by a member on a managed machine still answers `no_origin`: the tool does not ask the hub yet. The app's own checkpoints (after commits, at the end of turns, on a timer, before a machine sleeps or is replaced) are the ones that save its work.

## Reaching a managed machine again

The app holds the token that opens a machine's node in memory only. After an app restart, and every twenty hours while it runs, it asks the Aura API to claim the node again with a new token (`POST /v1/cloud/launches/claim`; `docs/cloud-boot/phases.md`, 13a). The app has no shell on a managed slot, so it cannot run the node's claim command itself as it does on its own machines. The token is used only once the API's answer names the same machine, at the same domain, for the same agent.

A managed slot's node is the release the Aura API pinned at launch. The app never uploads its own build to one, so a managed member's row shows no update failure.

### A new channel starts with a folder to pick, a repo to choose, in the cloud

##### Changed

- The new channel form opens with no folder chosen and won't create the
  channel until one is: its **Folder** field (formerly **Project**) reads
  "Choose a folder", and a Create without one puts the cursor there and
  says "A channel needs a folder". It no longer preselects the project of
  the agent that was on screen.
- **Agents run** starts on **In the cloud**; Left or Right still switches
  it to **Locally**.

##### Added

- A **Repo** choice in the new channel form, **None** by default, which
  leaves the folder as it is, as before. **Existing repo** clones the repo
  named in **Repo URL** (`owner/name` or any git URL) into the empty
  folder, links a checkout with no `origin` to it, or uses a checkout of
  it as it is; with no URL it uses the checkout already there. **New
  repo** runs `git init` on branch `main` with an empty first commit, and
  links the URL as `origin` when one is given. The repo is set up before
  the channel is made, so a folder that can't take it (another repo's
  checkout, files where a clone would go) makes no channel and says why.

##### Internal

- The repo set-up's git runs through a closed allowlist of command
  shapes, declared as a §1 exception in `docs/invariants.md` and
  `scripts/check_invariants.sh`. A clone holds the event loop while it
  runs (up to 10 minutes); moving it onto a task of its own is a
  follow-up.

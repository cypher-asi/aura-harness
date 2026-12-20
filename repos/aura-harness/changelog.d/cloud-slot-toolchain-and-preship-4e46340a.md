### A fresh cloud slot can build, and its ship says what it checked

##### Added

- A project says what a cloud machine needs to build it in `.aura/cloud-setup.sh`. A managed machine's node runs the script once, right after its workspace is seeded, and the placement shows "installing the project's build tools" while it runs (up to ten minutes) and how it ended. This repo's script installs the system packages a slot lacks (`cmake`, `clang`, `libclang-dev`, `libssl-dev`, `libdbus-1-dev`, `ripgrep`), a pinned and checksum-verified rustup, the toolchain `rust-toolchain.toml` names, and downloads the harness's crates. A setup that fails never fails a placement: the console says why and the agent starts without the tools.
- `GET /v1/workspace/setup` on a cloud node answers how the setup stands, with the end of the script's output.

##### Changed

- `git_ship` on a managed cloud machine, whose workspace has no `origin`, now runs the pre-ship check the commit it was seeded at names before it asks the hub to publish, and its `preship` field says what happened instead of `null`. A check that fails stops the ship with nothing published. A check the machine can't run (a missing program, exit 126 or 127) or that runs out of time ships anyway and says so, since the merge queue checks every entry.

The node and git tool parts reach machines launched after the cloud image of this change is published; the placement's wait needs the rebuilt app. Machines already running keep working as before, without the tools.

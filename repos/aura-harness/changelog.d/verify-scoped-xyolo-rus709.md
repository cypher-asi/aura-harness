### Document signed, scoped XYOLO for Linux headless runs

##### Security

- The [CLI guide](../docs/cli.md#scoped-xyolo-on-linux) documents `aura -p --xyolo-root`: an owner signs a fresh challenge off-runner for one workspace and one private exchange directory. The agent can list and read workspace files and read or create exchange files, not overwrite files or run commands. File contents may reach the model and normal session records. Never enable this on live systems.
- Native process tests are not end-to-end verification of a selected native placement or a live boxd VM. The [offline verification checklist](../docs/xyolo-verification.md) distinguishes those placements; a guest needs its own CLI and enrolled public key, not an RPC grant.

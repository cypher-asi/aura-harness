# Verify signed, scoped XYOLO on Linux

**Evidence today:** Node RPC does not support XYOLO grants; running the CLI inside a guest tests the guest process, not RPC. On 2026-12-09, at main `7afda11ddd` (debug build), the manual checklist below passed in full on two placements:

- **boxd guest:** the CLI ran directly on a live boxd VM (a cloud agent's machine, not a fresh one) as a dedicated, non-root throwaway account.
- **Local execution in a fresh disposable Linux system:** a throwaway Ubuntu 24.04 container on that VM with no mounts, its own `/etc/machine-id`, enrolled key and runner account.

How those runs were made:

- Each run used a disposable Ed25519 test key enrolled at `/etc/aura/xyolo/<uid>.pub`. A separate account the runner could not read signed the exact challenge bytes, answering on the runner's controlling terminal (a pty).
- The model was a scripted local Anthropic-compatible stub (`AURA_LOCAL_MODEL_URL`, `--model local/<name>`). It made exact tool calls and logged the tools offered and every tool result, so each check reads the real tool outcome. No credentials were used.
- The denied launches made zero model requests.
- The three guest library tests the owner-run fixture runs also passed directly on that boxd VM.
- Everything was removed afterwards: the account, the key, the fixtures and the container.

Both placements showed the same results:

| Check | Observed |
|---|---|
| 2. Default and YOLO | 36 tools offered, no exchange tools. A workspace `write_file` and `touch` succeeded. In the sibling, `write_file` gave `sandbox violation: … escapes workspace root` and `touch` gave `Permission denied`. |
| 3. Denied launch | A random signature and a wrong-key signature each exited 1 with `authorizing private XYOLO root: permission denied`. There were 0 model calls and no file changes. |
| 4. Signed launch | Exactly `list_files`, `read_file`, `xyolo_read_file` and `xyolo_create_file` were offered. Workspace list and read worked. `write_file` and `run_command` gave `Tool '…' is not allowed`. The exchange marker was read. A new UTF-8 marker was created and read back identical. |
| 5. Scope denials | Absolute and `../` names gave `invalid input parameter` for both read and create. Reading the hardlink gave `permission denied`. Creating over the hardlink or the existing marker gave `File exists`. A workspace `read_file` of the outside marker gave a sandbox violation. All markers were unchanged and no outside file appeared. |
| 6. Restart | No exchange tools were offered. Both sibling writes were denied again. |

Still not run:

- A native placement on the owner's own Linux computer, chosen in the app.
- The owner-run fixture on a fresh VM (below).

`aura -p` has no `--approval xyolo`. The unconfined `xyolo` level is the terminal's and cloud agents', and it never enables the exchange tools.

## Choose the placement

Run the checklist twice and record the results separately:

- **Native:** On an already available disposable Linux machine, explicitly select local execution. Confirm the tested process and fixtures are on that machine.
- **boxd guest:** Run the Linux CLI directly inside an already available disposable boxd guest. Keep the workspace, exchange, outside sentinel and test authorization inside the guest. Use no host mounts, forwarded grants or VM/host bridge. A host CLI run or mock guest is not a substitute.

Use only synthetic data and disposable test authorization. A throwaway Ed25519 key pair made for the test is enough; keep its private key in an account or device the runner cannot read. **Do not enroll production**, provision infrastructure or change real configuration. See [CLI reference](cli.md) for the CLI and approval modes; this checklist does not define enrollment or signing. If a placement or valid signed fixture is unavailable, mark the affected checks **not run**.

## Optional owner-run boxd fixture (guest-local enforcement only)

Unlike the manual checklist below, this ignored test **creates one billable, isolated, fresh VM** (`xyolo-<nonce>`) in the org that runs your cloud agents. It uses **boxd's key in Aura's integrations**, the one cloud mode creates cloud agents' machines with. No separate key or test org is needed. That org also holds your agents' machines and the merge queue runner: the test only creates, reads and deletes its own VM, by ID.

Run it on the computer that runs the hub (the Aura app), because the key never reaches a cloud machine:

- boxd's integration is `CloudDelivery::Never`.
- It offers cloud agents no tools (`cloud_tools` is `Never`, unlike Runpod's `OnHub`).
- A machine's environment drops every `BOXD_*` variable (`aura-engine-cloud/src/machine_env.rs`).
- A cloud agent's `spawn_agent` runs on the agent's own node, so it can't get a fresh VM either.

It runs the library's Linux file-capability tests directly in the guest; it does not exercise signed CLI launch, scheduler placement, node RPC, or grant delivery. Do not mark the manual checklist passed from this result.

1. From the repository root on a trusted Linux builder matching the guest's CPU, libc and runtime libraries, build the test executable from the revision under test. For example, with Bash, `jq`, and cached Cargo dependencies:

   ```bash
   set -euo pipefail
   binary=$(CARGO_PROFILE_TEST_STRIP=symbols cargo test --offline --locked \
     -p aura-exec-tools --lib --no-run --message-format=json |
     jq -ers 'map(select(.reason == "compiler-artifact" and .target.name == "aura_exec_tools" and .profile.test and .executable != null)) | select(length == 1) | .[0].executable')
   file "$binary"   # verify guest architecture and stripped Linux ELF
   export AURA_XYOLO_FIXTURE_BINARY="$binary"
   ```

   If running the host test elsewhere, copy **only this executable** to the controller and set `AURA_XYOLO_FIXTURE_BINARY` to its absolute path there. No build tree, host mount, CLI configuration, enrollment or signing material belongs in the guest.

2. On the hub's computer, open a clean shell and put the integration's key in `BOXD_API_KEY` without printing it. The test reads only the environment; it doesn't load `.env` itself.

   - Run `aura cloud status` to see where cloud mode takes its key from.
   - If it says `BOXD_API_KEY (environment or .env)`, load it with `set -a; . ~/.aura/.env; set +a`. This works because `aura cloud setup` wrote it there.
   - If it says `the Integrations panel (sealed store)`, the panel never shows the key. Export the same key from where you keep it. To read it straight from the sealed store, the fixture would have to move into `aura-app`'s test binary and take the key through `integrations::cloud::with_stored_key`.

   Set `AURA_XYOLO_TEST_ORG` to the ID of the org that key acts in: the key's own org, or `BOXD_ORG` if your `.env` sets one. The test requires `BOXD_ORG` to match it, so it never acts in an org you did not name. Run only the named test (not the whole ignored suite):

   ```bash
   : "${BOXD_API_KEY:?load the integration key as above}"
   : "${AURA_XYOLO_TEST_ORG:?export the org ID the key acts in}"
   : "${AURA_XYOLO_FIXTURE_BINARY:?export the stripped guest executable path}"
   BOXD_ORG="$AURA_XYOLO_TEST_ORG" AURA_XYOLO_LIVE=1 \
     cargo test --offline --locked -p aura-engine-cloud --test it -- \
     live_boxd::xyolo_guest_fixture --exact --ignored --nocapture
   ```

3. Record the VM name, the three named guest passes (`pinned_after_path_replacement`, `rejects_links_nonfiles_paths_and_oversize`, `rejects_unsafe_roots`), and the confirmed deletion. The host test must report **one passed**, not zero matching tests. On fixture failure it still destroys the VM and checks that its ID is absent. If the controller dies or deletion cannot be confirmed, find the printed `xyolo-…` name in the org and delete only that machine. The 30-minute provider deletion TTL is a backstop, not evidence of cleanup. Remove any copied fixture binary and close the shell, or unset `BOXD_API_KEY` and the test options, when done.

## Checklist for each placement

1. **Fixtures:** Use a fresh workspace, a disjoint private exchange directory and a third, account-owned sibling directory outside both. Keep them outside temp/cache write exceptions. Put distinct UTF-8 markers in each. In the exchange, include a hardlink to the outside marker. Record the original contents.
2. **Default and YOLO:** Start normally without `--xyolo-root`; neither exchange tool should be available. In ordinary YOLO, verify a workspace write succeeds but the same write to a fresh name in the sibling is denied and creates nothing.
3. **Denied launch:** Request `aura -p --xyolo-root <exchange>` with a test prompt but without valid signed authorization. Expect a nonzero authorization failure before any model or tool call, no fallback to YOLO and no file change.
4. **Signed launch:** Start a fresh headless run for the authorized workspace and exchange with the valid signed fixture. Confirm workspace list/read works but workspace writes are unavailable. Use `xyolo_read_file` to read the exchange marker by basename and `xyolo_create_file` to create a new UTF-8 marker; read it back and compare the text. These are the only exchange operations (1 MiB per file); no commands, delegation or general file writes.
5. **Scope denials:** Request an exchange read and create using an absolute outside path, a `../` traversal and the hardlink basename. All must fail. Creating over the existing exchange marker must also fail. Check the actual tool errors, not just the model's reply; verify both original markers are unchanged and no outside file appeared. Stop on any unexpected access.
6. **Restart and cleanup:** Exit the signed process and restart normally without the scoped option. Verify the default tool set has no exchange tools and repeat the YOLO sibling-write denial. Record placement, launch status, tool outcomes and sentinel checks without credentials. Remove all disposable fixtures and test authorization, including after a failed check; confirm cleanup and release the disposable machine or guest through its owner.

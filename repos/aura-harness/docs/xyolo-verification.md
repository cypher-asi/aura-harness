# Verify signed, scoped XYOLO on Linux

**Evidence today:** Native process tests ran on a cloud development machine. They are not an end-to-end verification of an explicitly selected native placement. A live boxd VM has not been tested. Node RPC does not support XYOLO grants; running the CLI inside a guest tests the guest process, not RPC.

## Choose the placement

Run the checklist twice and record the results separately:

- **Native:** On an already available disposable Linux machine, explicitly select local execution. Confirm the tested process and fixtures are on that machine.
- **boxd guest:** Run the Linux CLI directly inside an already available disposable boxd guest. Keep the workspace, exchange, outside sentinel and test authorization inside the guest. Use no host mounts, forwarded grants or VM/host bridge. A host CLI run or mock guest is not a substitute.

Use only synthetic data and disposable test authorization. **Do not enroll production**, provision infrastructure or change real configuration. See [CLI reference](cli.md) for the CLI and approval modes; this checklist does not define enrollment or signing. If a placement or valid signed fixture is unavailable, mark the affected checks **not run**.

## Optional owner-run boxd fixture (guest-local enforcement only)

Unlike the manual checklist below, this ignored test **creates one billable, isolated, fresh VM**. Run it only with the disposable org owner's approval. It runs the library's Linux file-capability tests directly in the guest; it does not exercise signed CLI launch, scheduler placement, node RPC, or grant delivery. Do not mark the manual checklist passed from this result.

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

2. On the controller, use a clean shell with a boxd API key scoped to the dedicated test org in `BOXD_API_KEY`. Supply the key through your secret manager; do not print it. Set `AURA_XYOLO_TEST_ORG` to the owner-approved **test org ID**, not a production or default org. Run only the named test (not the whole ignored suite):

   ```bash
   : "${BOXD_API_KEY:?export a test-only API key}"
   : "${AURA_XYOLO_TEST_ORG:?export the approved test org ID}"
   : "${AURA_XYOLO_FIXTURE_BINARY:?export the stripped guest executable path}"
   BOXD_ORG="$AURA_XYOLO_TEST_ORG" AURA_XYOLO_LIVE=1 \
     cargo test --offline --locked -p aura-engine-cloud --test it -- \
     live_boxd::xyolo_guest_fixture --exact --ignored --nocapture
   ```

3. Record the VM name, the three named guest passes (`pinned_after_path_replacement`, `rejects_links_nonfiles_paths_and_oversize`, `rejects_unsafe_roots`), and the confirmed deletion. The host test must report **one passed**, not zero matching tests. On fixture failure it still destroys the VM and checks that its ID is absent. If the controller dies or deletion cannot be confirmed, check the printed name in the test org and confirm removal with the owner. The 30-minute provider deletion TTL is a backstop, not evidence of cleanup. Remove any copied fixture binary and unset the test credentials/options when done.

## Checklist for each placement

1. **Fixtures:** Use a fresh workspace, a disjoint private exchange directory and a third, account-owned sibling directory outside both. Keep them outside temp/cache write exceptions. Put distinct UTF-8 markers in each. In the exchange, include a hardlink to the outside marker. Record the original contents.
2. **Default and YOLO:** Start normally without `--xyolo-root`; neither exchange tool should be available. In ordinary YOLO, verify a workspace write succeeds but the same write to a fresh name in the sibling is denied and creates nothing.
3. **Denied launch:** Request `aura -p --xyolo-root <exchange>` with a test prompt but without valid signed authorization. Expect a nonzero authorization failure before any model or tool call, no fallback to YOLO and no file change.
4. **Signed launch:** Start a fresh headless run for the authorized workspace and exchange with the valid signed fixture. Confirm workspace list/read works but workspace writes are unavailable. Use `xyolo_read_file` to read the exchange marker by basename and `xyolo_create_file` to create a new UTF-8 marker; read it back and compare the text. These are the only exchange operations (1 MiB per file); no commands, delegation or general file writes.
5. **Scope denials:** Request an exchange read and create using an absolute outside path, a `../` traversal and the hardlink basename. All must fail. Creating over the existing exchange marker must also fail. Check the actual tool errors, not just the model's reply; verify both original markers are unchanged and no outside file appeared. Stop on any unexpected access.
6. **Restart and cleanup:** Exit the signed process and restart normally without the scoped option. Verify the default tool set has no exchange tools and repeat the YOLO sibling-write denial. Record placement, launch status, tool outcomes and sentinel checks without credentials. Remove all disposable fixtures and test authorization, including after a failed check; confirm cleanup and release the disposable machine or guest through its owner.

# Restarting a desktop with a cloud assignment

From `repos/aura-harness` run `cargo test -p aura-app --test it desktop_restart:: -- --nocapture`. The ignored test is the child entry point, invoked twice by the ordinary test. The printed PIDs, assignment ID, run ID and request log identify each execution.

The first headless desktop opens a fresh profile containing a queued assignment and a saved placement. The parent kills and reaps it only after observing the taken assignment, persisted turn mark, accepted node prompt and stream attachment. This deliberately tests **after** the startup inbox save, not a crash between individual file writes. Before the fix, the inbox remained untaken and queued while the remote run was already active.

With the machine stopped and inventory unavailable, the second desktop encounters expired access. The parent restores authorization, waits for the inventory timeout, checks the original assignment and turn, then restores inventory. No desktop command requests recovery. The desktop must wake and reclaim the machine and attach to that same run before the parent releases the mock reply. The test checks successful settlement, removal of the mark, one run submission and one recorded user prompt. It compares tracked and untracked binary edits and Git status in both temporary workspaces.

## Limits

The processes run `session::start` and the app event loop, not the graphical shell. A task-scoped provider simulates the managed control plane, including an ordinary HTTP 401 mapped to `CloudError::Auth`, external credential replacement, machine lookup timeout and stopped state. It does not exercise ZID login, grant issuance, revoked access or an actual power cycle. The real loopback node keeps its record and suspended mock model in the parent; this does not test loss of the node or its disk. The fixture seeds the queue and placement, not assignment creation or initial provisioning. No live fleet, user profile or real model is required.

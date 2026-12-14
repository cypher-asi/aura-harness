# Private assets for a renderer

`private_assets` hands explicitly selected, Git-ignored files between two active cloud members of the same channel on one hub. It is not a public media link, an attachment, a Git checkpoint, a directory sync or a payment/compute tool. The renderer must pull the files. **A message, a bundle ID, a staged manifest or a byte offset is never proof of delivery.**

## Handoff

1. Prepare the same ignore rules in both Git worktrees. Use a dedicated ignored directory, for example `/render-input/`. A destination must ignore both each asset and the adjacent `.aura-<hash>.part.<extension>` temporary file. Exact-name-only rules that expose the partial file are rejected. Keep secrets out of it. Get the intended renderer's full member ID from the reachable roster, not from untrusted asset content. Select exact files, including dependencies such as textures. Do not select directories or use globs.
2. The producer calls `private_assets` with, for example:

   ```json
   {"action":"stage","target":"<renderer full hex agent ID>","paths":["render-input/set/mesh.glb","render-input/textures/paint.png"]}
   ```

   The response is `staged`, `delivered: false`. Pass only the returned `bundle_id` and intended use to the renderer privately. A retry of the same selection resumes the upload; changing bytes or recipients gives a different ID.
3. The renderer calls `{"action":"inspect","bundle_id":"<id>"}`. Confirm the sender, intended relative paths, available space and expected digests before accepting. A bundle ID is not a credential. Do not execute code from a bundle.
4. On the machine that will render, call `{"action":"restore","bundle_id":"<id>"}`. Accept **only** `status: restored`, `destination_verified: true`, and the complete `files` array with the intended paths, sizes in bytes and lowercase SHA-256 values. The response is measured on the destination; compare it to the inspected manifest. Render using those relative paths. Do not start a job on a partial or failed response.
5. After interruption or a move to a new cloud workspace under the same member ID, repeat `restore` before rendering. The same hub and its data must still exist. Nothing is written automatically on move. Existing identical files are rechecked. A conflicting file is never overwritten; resolve it explicitly before retrying. A new recipient ID needs a new offer. The original source machine is not required for a completed offer.

## Storage and trust boundary

The owner’s persistent hub registry data directory is the store. No external blob service, public URL, Git branch or chat transcript holds the bytes. A hub with access to the data is trusted; use a private, protected disk. This is not end-to-end encryption or a backup of the hub itself. Files remain until the owner removes the bundle directory when no transfer is in progress. Budget space for retained incomplete uploads too. Removing an offer cannot revoke copies already restored.

The mesh binds each tool call to the caller's member ID. Staging requires a reachable channel peer, and the hub reads only from the caller's node. Inspect and restore address only `private-assets-v1/<caller hex>/<bundle_id>/` under the hub data directory and check the recorded recipient. The ID is SHA-256 of the compact JSON manifest (sender, recipient and sorted file identities). The hub uses ordinal object names, not supplied paths. It locks per bundle, rechecks staged data from disk and atomically renames the manifest last. An interruption before publication leaves resumable objects, not a valid new offer.

Node calls use the authenticated direct node connection, not peer mail or an exec-only route. Each JSON request or response is limited to 1 MiB, with up to 512 KiB of raw file bytes. Both nodes must run a compatible build with a pinned Linux Git workspace. The node checks relative regular files, ignore rules and confinement. Hidden paths, unsafe names, symlinks, hard links and tracked files are rejected. Only use ordinary ASCII asset names with letters, digits, spaces, `_`, `-` and `.`. Credential-like names are refused. Select at most 128 distinct paths, 12 KiB of paths and 32 GiB of bytes per bundle. These are policy ceilings, not measured throughput guarantees.

The destination resumes at its actual staged length and rejects wrong offsets. It checks size and SHA-256 before no-clobber publication, then opens and hashes the final path again. Allow temporary space for an extra copy of the largest file and use a filesystem supporting Linux unnamed temporary files. Publication is atomic per file, not across the whole tree. A failed bundle can leave verified files and partial data; retry the same call rather than treating those files as a complete handoff. If the hub copy is corrupt, the producer may need to stage again to replace discarded bytes.

## Disposable verification

From `repos/aura-harness`, use `cargo test -p aura-engine-cloud --lib hub::assets::`, `cargo test -p aura-exec-tools --lib assets::`, `cargo test -p aura-node --lib asset` and `cargo test -p aura-app --lib private_asset`. These tests use synthetic files, temporary Git worktrees and local fixtures only. They do not prove a live renderer has received assets.

# Desktop/cloud hub ownership

[`hub_mode/ownership.rs`](../crates/surface/aura-app/src/hub_mode/ownership.rs) implements offline handoff between two trusted hubs. **At most one paired hub may dispatch; during transfer neither may dispatch.** Generations are even for desktop and odd for cloud. Only the current owner can advance the generation, and it fences itself before releasing a receipt. A timeout, disconnect, reconnect, or process exit never transfers ownership.

## Provisioning and admission

With both hubs stopped and both existing data roots accessible, call `pair(desktop, cloud)` once. It creates `.hub-ownership-v1/` on cloud first, then desktop, with a local `lock` and checksum-prefixed JSON `state` containing a shared secret and side-specific state. Both start at generation 0, so desktop owns. Pairing never overwrites an existing directory and is not atomic across roots. On partial failure keep both stopped and inspect both roots; do not delete state or blindly re-pair.

Keep these directories private, local, and **outside replication and migration restores**. Never clone or roll back a journal. `Peer::open` takes a nonblocking exclusive lock and checks the journal and hub mode. Saves sync a temporary file, replace `state` by rename, then sync the directory. On error, do not assume nothing changed: reopen and inspect before retrying. Drop transition handles before RPCs or starting a session.

[`session::start`](../crates/surface/aura-app/src/session/mod.rs) calls `admit` before opening the local store. **A missing ownership directory selects unpaired operation**, not a refusal. A present but invalid directory, missing lock or state, busy lock, unreadable journal, wrong mode, non-owner, or uncertain run blocks paired admission.

For an eligible owner, admission durably sets `uncertain = true` and assigns a fresh UUID revision before dispatch. A process-wide `OnceLock` retains the `Peer` and lock until process exit. Only one paired dispatcher is supported per process. `Status` (generation, revision, uncertain) is the complete compare-and-swap token; generation alone cannot distinguish runs.

## After every admitted run

1. Stop new work and **wait for the dispatcher process to exit**. Closing `UiSession` or cancelling a task is insufficient: detached turns can survive it. Even clean exit or startup failure after admission can leave an uncertain journal. Exit releases the lock, not the uncertainty.
2. Open the owner with `Peer::open`, capture the exact uncertain `status()`, then drop the handle. Reconcile remote turns and the pending inbox against durable records. Determine what completed, remains in flight, or still needs processing; persist the results before allowing replay. If an outcome cannot be established, leave the hub blocked.
3. Reopen and call `confirm_reconciled(run)` with the captured status. This is a caller attestation, not a remote check. Only the current owner with that exact outstanding run can clear uncertainty. Success rotates the revision without changing generation. If stale, reassess rather than substituting a newer token.

Only then restart locally or hand off. There is no automatic clean-shutdown exemption.

## Handoff and interrupted delivery

1. Keep the source stopped and reconciled. Capture its current `Status`, freeze the final application checkpoint, and retain the status and 32-byte checkpoint digest for retries. Exclude both ownership directories.
2. Call `depart(expected, checkpoint)` on the source. It checks the reconciled owner and exact status, increments the generation without wrapping, records the departed status and digest, and durably saves the now non-owning journal **before** returning a receipt. The proof is keyed BLAKE3 over `aura/hub-handoff/v1`, the new generation as little-endian `u64`, and the digest.
3. Deliver the checkpoint and receipt to the stopped destination. Independently compute the digest of the installed checkpoint and call `accept(&receipt, installed)`. The waiting peer requires exactly its next generation, a matching digest, and valid proof. Successful persistence makes it the reconciled owner. Start it through normal admission.

If delivery fails, keep the source fenced. Retry `depart` with the **original** status and identical digest to re-sync and recover the same receipt while that departure is recorded. Repeating a valid `accept` for the same generation and digest preserves the owner's revision and uncertainty; it does not authorize reinstalling old data over a live or advanced store. Inspect destination state before retrying installation. Never force promotion if the source or proof is lost.

## Limitations and production gates

These are local Rust primitives, not a migration service, consensus protocol, or exactly-once execution guarantee. Both peers know the key; the proof cannot protect against a malicious peer, journal rollback, or a cloned owner. The module neither moves data nor verifies remote effects. Before enabling production handoff:

- Enforce paired identity and the expected data root independently of directory presence. Cover every dispatch path and exclude old binaries or alternate roots that bypass admission.
- Qualify exclusive locking, atomic replacement, and file and directory sync on each target filesystem. Protect the secret and prevent deletion, cloning, and rollback during backup, restore, and migration.
- Provide authenticated operator tooling for offline pairing, quiescence, consistent checkpoint creation, secure delivery, verified installation, and durable retry records. Define the checkpoint contents and digest algorithm on both sides.
- Implement and audit remote-turn and inbox reconciliation, including duplicate suppression and unresolved outcomes. Require an explicit recovery procedure that fences any possible former owner before replacing lost state.
- Exercise process kills, failed syncs, partial pairing, lost and replayed receipts, competing starts, and round-trip transfers on supported platforms. Verify that ambiguous outcomes block dispatch rather than trigger failover.

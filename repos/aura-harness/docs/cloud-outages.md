# Working locally during a cloud outage

From the controlling desktop, run `/local all` in a chat to request a
local move for your cloud agents and merge queues. Aura explains which
data it cannot fetch while boxd is unavailable. Repeat `/local all` to
confirm. HOST also offers **run all locally**. Check the result for each
agent and queue separately. A managed queue may need to stay remote.

For one machine, use `/local force` or **run locally from saved copy** in HOST.
For only the merge queues, use `/cloud stop-runner` or the merge runner's Stop
control. You can request these actions during startup recovery.

Agents continue from the records already copied here and their available work
checkpoints. Channel members get isolated worktrees, and the local placement
survives restart. An agent already moving must finish or cancel that move first;
Aura reports any agent it could not move. Machines owned by another user are
left alone.

Offline handback cannot prove a VM stopped. Aura retains its machine identity and
unsynced work for recovery, and it may still run and incur charges. It will not be
reattached or deleted by the orphan sweep. Once boxd recovers, `recover_work` can
list retained machines. Checkpointing requires an accessible node.

To move the local copy back to Cloud, select **Cloud** on the controlling
desktop under the original account and project. Aura checks the provider for
the retained machine, including legacy machines. If it still exists or the
lookup fails, the move stops and the local copy stays active. If the machine
is gone, Aura starts from the local copy and clears the offline marker only
after saving the new placement. Children stay local until moved separately.

## Merge queues

Use `/runner status` on the controlling desktop to check placement,
the effective Git lease owner and any pending transfer. Keep the journal
intact. A cloud hub can follow a managed runner while the desktop is
disconnected, but it cannot switch the queue to local placement.

- **Disconnected runner.** The monitor keeps the existing link and
  retries. Without a link it looks for a verified incumbent, even on
  an empty queue. Published heads stay in the journal for resubmission.
  Losing contact or reaching lease expiry never triggers automatic
  local landing, a VM restart or replacement.
- **Explicit local request.** A linked managed runner must drain,
  reconcile its queue and acknowledge release. If it is busy, unreachable
  or cannot confirm the release, the switch fails and the link stays in
  place. Retry after the run finishes or connectivity returns. A successful
  local choice persists across restart when saved. Landing still needs a
  local Git lease.
- **No known runner after startup.** The desktop has a limited recovery
  path for a waiting local journal once the previous lease has expired
  past the clock margin. It cannot recover work held only in the cloud.
  Check the [desktop recovery conditions](merge-queue-runner.md#requesting-a-channel-handoff)
  before using `/runner local`.
- **Uncertain transfer.** If ownership changed or cannot be confirmed,
  local admission stays closed until the runner is reconciled. Preserve
  the queue and check the lease before taking further action. Do not
  repeat the transfer or force a lease change.

See the [runner handoff guide](merge-queue-runner.md#requesting-a-channel-handoff)
and [managed runner rollout hold](runner-handoff-hold.md) for verification
and recovery steps.

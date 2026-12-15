# Working locally during a cloud outage

In a chat, run `/local all` to move your cloud agents and merge queues to this
computer. Aura explains which data cannot be fetched while boxd is unavailable;
repeat `/local all` to confirm. HOST also offers **run all locally**.

For one machine, use `/local force` or **run locally from saved copy** in HOST.
For only the merge queues, use `/cloud stop-runner` or the merge runner's Stop
control. These actions work while Aura is restoring after a restart.

Agents continue from the records already copied here and their available work
checkpoints. Channel members get isolated worktrees, and the local placement
survives restart. An agent already moving must finish or cancel that move first;
Aura reports any agent it could not move. Machines owned by another user are
left alone.

Offline handback cannot prove a VM stopped. Aura retains its machine identity and
unsynced work for recovery, and it may still run and incur charges. It will not be
reattached or deleted by the orphan sweep. Once boxd recovers, `recover_work` can
list and checkpoint that retained machine. Returning the same agent to cloud is
refused while its old machine remains recorded, to avoid silently adopting a
potentially divergent copy.

Merge queues become eligible to run locally immediately. The remote landing
lease still applies: if the cloud runner remains alive and renewing its lease,
it remains the landing owner. Otherwise local landing begins after release or
expiry. Remote release and hibernation are attempted with a timeout in the
background. A user-requested local runner choice survives app restart. Aura never
moves a merge queue to this computer on its own: a cloud runner that stops working
is recycled and then replaced with a fresh machine while merges wait for it, so
these actions are the only way to land here.

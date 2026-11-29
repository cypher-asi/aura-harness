### Stale tasks close in the to-do drawer, and done means proved

##### Fixed

- Each message to an agent opens a task, and one that ended with work
  left stayed open in the channel's to-do drawer after the work moved on.
  When a later request of the same agent ends without failing, the
  earlier ones it left open are now closed (their unfinished items
  cancelled), so only the newest stays open. Tasks another agent handed
  it settle with their parent, and a failed request closes nothing.

##### Changed

- A to-do or task counts as done only with evidence: its queue entry
  landed (the merge queue recorded the merge commit on the target), or
  the agent it was assigned to reported it finished (`ok`) having pushed
  nothing. Anything else that stops being tracked is **closed**, not done:
  a to-do the coordinator only marked completed, a task settled by its
  turn ending, by a later message or by the startup cleanup.
- An assigned member's report names the branches it pushed
  (`<task_report … pushed="aura/x"/>`), and the coordinator's "landed"
  queue lines carry `<queue_landed branch=… merge=…/>`; both are applied
  to its to-do list live and when the list is rebuilt from history.
- The startup cleanup checks each stale task's items against the inbox
  reports they carry, the agent's newest list and the merge queue's
  history, marks done only what it can verify, closes the rest, and logs
  how many went each way.
- "Finished to-dos" shows `✓` and `done` for a done item and a muted `–`
  and `closed` for a closed one, and its header counts `N done · N
  closed`; the TASKS tab marks a closed task with a muted `–`.

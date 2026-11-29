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
  landed (the merge queue recorded the merge commit on the target); the
  agent it was assigned to reported it finished (`ok`) having pushed
  nothing; or the coordinator marked it completed in a turn whose request
  ended well (a to-do it answered itself). Anything else that stops being
  tracked is **closed**, not done. A request a later message supersedes
  is always closed, its unfinished to-dos closed too (`TodoState::Closed`;
  one dropped on purpose stays cancelled); a request with no to-dos, or
  with one dropped or unproved, ends closed.
- An assigned member's report names the branches it pushed
  (`<task_report … pushed="aura/x"/>`), and the coordinator's "landed"
  queue lines carry `<queue_landed branch=… merge=…/>`; both are applied
  to its to-do list live and when the list is rebuilt from history.
- The startup cleanup checks each stale task's items against the inbox
  reports they carry, the agent's newest list, the merge queue's history
  and whether their turn ended well; it also rechecks requests an earlier
  rule marked completed. It marks done only what it can verify, closes
  the rest, and logs how many went each way.
- "Finished to-dos" shows `✓` and `done` for a done item, a muted `–`
  and `closed` for a closed one and `⊘` `cancelled` for a dropped one, and
  its header counts `N done · N closed · N dropped`; the TASKS tab marks a closed task with a muted `–`.

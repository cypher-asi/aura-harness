### Stale tasks close in the to-do drawer

##### Fixed

- Each message to an agent opens a task, and one that ended with work
  left stayed open in the channel's to-do drawer after the work moved on.
  When a later request of the same agent ends without failing, the
  earlier ones it left open are now closed (their unfinished items
  cancelled), so only the newest stays open. Tasks another agent handed
  it settle with their parent, and a failed request closes nothing.

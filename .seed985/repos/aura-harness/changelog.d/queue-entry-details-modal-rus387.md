### QUEUE: a branch opens the entry's details, an arrow opens GitHub

##### Changed

- Clicking an entry's branch in the QUEUE list opens its details in a
  centred modal with a close button; Esc closes it. It shows the full
  branch, the agent's code (a click opens the agent), the state and id,
  the queued, started and finished times, the runner, the PR number, the
  merge commit, the batch, what it waits behind, and for a failure the
  reason, the failing tests and their output, all as wrapped text you
  can select and copy. A testing entry's Live run opens the merge runner
  panel at its run.
- GitHub is now reached through a small arrow at the end of the branch's
  row, and in the details: it opens the entry's PR, else its branch, and
  is hidden when there is neither. The branch itself no longer opens
  GitHub.

##### Fixed

- QUEUE's status dots line up under the day headings' chevrons on the
  desktop.

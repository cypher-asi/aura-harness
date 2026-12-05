### Cloud subagents claim their files, and the TO-DO drawer shows what could start now

##### Changed

- Subagents that edit files on a cloud machine now claim the `paths`
  their `task` call lists, like local ones: those on different files run
  side by side, and one sharing a file with a subagent at work, or
  listing no paths, waits for it. Before, they all ran at once and
  could edit the same files.
- In a to-do list that orders its items (an item names what it comes
  after, or its paths), a pending item that nothing holds back says
  `Ready to start` in the TO-DO drawer instead of `Pending`, so work
  that could run beside the item in progress shows.

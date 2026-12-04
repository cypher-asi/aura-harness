### Channel members remind you of their task, and cost less to draw

##### Changed

- A channel member at work on a task now takes turns between what it is
  doing and its task title in MEMBERS: 6 s on the step, then 3 s on the
  title, each turn fading in over 400 ms, the rows staggered so they
  don't all turn at once. A member with no task shows its step alone,
  and an idle member its title. Before, a working member's row showed
  only its step, so with many members at work you couldn't tell which
  task each was on.
- MEMBERS reads a member's status from its chat only when a command for
  that member may have changed it (a third as often with 24 members at
  work), no longer copies the channel every frame, and the side panels'
  lists are drawn without laying them out as paragraphs first. MEMBERS
  draws in about a quarter less time with 48 members at work. See
  `docs/performance.md`.

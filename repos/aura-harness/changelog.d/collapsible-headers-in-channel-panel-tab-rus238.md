### Collapsible headings and day groups in a channel's side panel

##### Changed

- A channel's INFO folds: CHANNEL, COORDINATOR, MEMBERS, PROJECT and
  AGENTS RUN are the foldable heading MEMBERS' ACTIVE uses
  (`components::ListHeading`). A click folds or opens a section, and
  each channel remembers which are folded. MEMBERS now lists the
  channel's members under its count.
- QUEUE, HISTORY and MEMBERS' ARCHIVED group their entries by day, newest
  first, under that same heading. Days read Today, Yesterday, then the
  date in full, and Earlier for no known time. A click folds or opens a
  day, and each channel remembers its folded days. TASKS' day headings
  fold the same way.
- Every agent row of the channel panel (MEMBERS, archived members,
  INFO) starts with a dot: red once its work failed, half-filled while
  it works, else neutral gray. It replaces the `@` and a failed member's
  `!`. The spinner while a member works and the chevron over folded
  subagents stay. The desktop shows all of this too, because it paints
  the terminal UI's panel views.
- HISTORY's rows start with the same neutral dot as the agent rows, in
  place of `#`, `→` and `P`. Where a message went still reads on its
  second row.

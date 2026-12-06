### Header counts in secondary terminal text

##### Changed

- A header's count or fact at its far right is drawn in secondary terminal
  text, the style the app uses for secondary facts, while its title keeps
  its look. This covers every list heading's count (CHANNELS groups,
  MEMBERS' ACTIVE and ARCHIVED, SWARM's ARCHIVED) and every panel bar's
  info (a file's lines, a thread's messages, a plan's to-dos, a member
  chat's code and role, POLICIES' mode and approval, programmed agents
  and the merge runner). A status there keeps its own color.
- One style for it, `design::header_fact`, so a new header picks it up.

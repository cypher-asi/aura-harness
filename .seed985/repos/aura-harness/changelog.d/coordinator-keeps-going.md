### A channel keeps building without waiting on you

##### Fixed

- A channel's coordinator no longer stops with todos left to ask you to
  pick between the options a plan or a design left open. It takes the
  option recommended, or the safe, conventional one, has the next step
  built on it, and says the choice in one line so you can change it. A
  member writing a design or a doc settles its open questions the same
  way, in a `Decisions` section, and ends its report with the next step
  to build.
- Independent todos no longer wait behind one member's long job. The
  coordinator starts every open todo that waits on nothing at once, each
  with its own member, and its list of open todos says who is on each
  one, or `nobody on it`.
- A coordinator left free for about 3 minutes with open todos nobody is
  on is asked to start them, whatever its members are doing. Asked twice
  with nothing changed, it isn't asked again, and the channel gets one
  post listing them. A coordinator you stopped, one that is held, and
  one that last worked over a day ago are left alone.
  `AURA_KEEP_GOING=0` turns this off.

##### Added

- A todo can wait on you (`needs_user`, with what you need to do) or on
  another todo (`after`). Work stops only for what nobody but you can
  give: a credential or sign-in, money, accepting lost work, or
  something done on your own computer. Such a todo shows in the to-do
  drawer as `(needs you: …)`, and every other todo keeps going. An agent
  sent back to its open todos goes to the next one it can start.

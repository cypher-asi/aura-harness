### The desktop draws INBOX, REPO, TASKS and QUEUE from what they show

##### Changed

- The desktop paints INBOX, REPO (its filter strip and its list), TASKS
  and QUEUE from what they show, as it paints the other side lists,
  pixel for pixel as before. QUEUE's lines above the list, an empty
  queue and an entry's detail are documents at the grid's own row
  height. The terminal is unchanged.

##### Added

- A list row can be a mail row or lines already laid out
  (`aura_ui_terminal::view::{MailRow, ListRow}`), and an item can wrap
  its title, strike a cancelled name through, and draw the row under
  the name in the color it was given. A document can keep lines that
  were already laid out (`Info::verbatim`).

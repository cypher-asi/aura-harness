### Link several Claude and ChatGPT accounts, and keep working when one hits its limit

##### Added

- `aura login claude` (or `/login claude`) with another Claude account
  now links that account beside the first, and the same goes for
  ChatGPT; it used to replace the link. `claude/*` and `chatgpt/*`
  models then run on whichever linked account has the most usage left,
  read from the usage headers on each reply. A conversation stays on its
  account so the provider's prompt cache stays warm, and moves only when
  that account is 95% through a window or has run out.
- When an account reaches its 5-hour or weekly limit, the call goes on
  on the next account instead of ending the turn, and the chat says so:
  "Claude plan a@example.com reached its weekly limit (it resets in
  3d 4h); continuing on b@example.com." The same happens when an
  account's sign-in is refused. Only when every account is at its limit
  does the turn end, or go to aura-router with the plan-limit fallback
  on.
- What aura learns of each account's usage is kept in
  `AURA_HOME/plan_status.json`, so every aura process on the machine
  passes over an account another one saw run out, also after a restart.
  `aura whoami` and `/whoami` show each account's usage, such as
  "5-hour 42% used, weekly 80% used", or the limit it reached and when
  that resets.
- `aura logout claude b@example.com` and `/logout claude 2` unlink one
  account, named by its email or its number in `aura whoami`.
- Cloud agents use every linked account too: each Claude and ChatGPT
  account (up to four of each) gets its own boxd secret, and the
  machine's node routes between them the same way.

##### Changed

- Gate leaves out a plan whose linked accounts have all reached a limit
  that holds for every model, until one resets.
- `/compare` shows a plan's usage per account
  (`Claude plan a@example.com 5h window +3.1%`).

### Copying the record to Postgres in the background (shadow mode)

##### Added

- `AURA_DB_MODE` says how much goes to Postgres. It is `off` by
  default; `shadow` copies each agent's record there in the background
  while aura keeps writing and reading only its local store; `primary`
  is refused until it exists.
- A new `aura-store-shadow` crate does the copying. It sends the entries
  Postgres doesn't have yet, in order and in batches of 500, sealed with
  the local store's key, and refuses a local store that isn't sealed.
  When the two disagree about an entry it stops for that agent instead
  of guessing, and a checker compares the copy with the local record
  entry by entry. Nothing starts it yet.

### Follow-ups reach busy members at once

##### Added

- `send_to_agent` and `assign` take `delivery`: `inject` adds a message
  to a busy member's running turn at its next step, `interrupt` stops
  that turn and starts again on the message, and `queue` waits until the
  turn ends, as before. Left out, a follow-up on the work the member is
  doing for its sender (same subject or todo) is injected and anything
  else is queued. An idle member starts at once whatever the mode.
- The member's chat says when a follow-up was added to its turn or
  stopped it. The tools' descriptions and the coordinator's rules say
  when to use each mode. See `docs/follow-ups.md`.

##### Changed

- `assign` refuses `fresh` work with `inject` or `interrupt`. Fresh work
  starts a new conversation, so it can only be queued.

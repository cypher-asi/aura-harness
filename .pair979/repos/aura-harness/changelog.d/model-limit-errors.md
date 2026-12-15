### A spent plan limit ends the turn with the real error, not "Thinking…"

##### Fixed

- A Claude or ChatGPT plan whose usage limit ran out (a 429 asking to
  wait more than 5 minutes, or one Anthropic's limit headers or
  ChatGPT's `usage_limit_reached` mark as spent) stops the turn on the
  first try. The chat says so as an error, with the window and when it
  resets: "Claude plan limit reached (weekly window); it resets in 3d
  4h. Pick another model with /model, or wait for the limit to reset."
  Before, the call was retried as an overload until a 120-second timeout,
  the turn was restarted 8 times, then held and retried again, showing
  "Thinking…" for about 18 minutes. `AURA_LLM_MAX_RETRY_WAIT_SECS`
  (default 300) sets how long a wait is still retried.
- A cloud turn on a spent limit ends with the same error, and is not
  held for a retry.
- A cloud turn that failed on its machine (its kernel could not be
  built, its prompt not recorded, or the turn itself failed) now ends
  with its error. Before, the chat kept waiting until the turn timed
  out.
- The local chat shows the error that ended a turn once, not twice.

##### Changed

- Every failed model call's record carries `error_detail`: the kind of
  failure, a one-line summary, the HTTP status, the provider's error
  type, code, words and request id, the retry wait or reset time and
  the limit window, as well as `attempts` and `duration_ms`. A call that
  timed out says what its provider was retrying when it did, for
  example "The model did not answer within 2m; it was retrying after a
  529 overload (attempt 4)." The Record panel shows that summary and
  class (`limit`, `rate`, `busy`, `timeout`, ...), and the record's
  ERROR section lists the facts. Older records read as before.
- A 429 rate limit and a 529 overload are told apart in records and
  retry reasons.
- While the provider retries, the status line says why, for example
  "Retrying in 8s after a 529 overload (attempt 4)", in cloud chats as
  well. The restart notice says what failed: "The model did not answer
  in time", "Could not reach the model" or "Connection interrupted".
- Cloud chats show the warnings a turn goes on past, which were dropped
  before.

### The streaming-reply chat test no longer fails when a minute turns

##### Fixed

- `the_chat_shows_a_streaming_reply_as_it_will_once_it_is_done` streams
  a reply into the chat and, after each chunk, compares it with a fresh
  chat holding the finished reply. Each finished copy was a new message
  sent at the real time, and both chats read their headers at the real
  time. Every block's header shows its message's time to the minute, so
  whenever a minute turned while the test ran (more likely in a busy
  parallel test run) the header lines differed and the test failed. It
  now sends its messages at a fixed time and reads headers at it, using
  the `chat_lines` highlighting tests' helpers. What it checks is
  unchanged. Run back to back for three minutes on three threads, it
  failed 8 of 10,421 times before and 0 of 9,629 after.

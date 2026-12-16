### The streamed-reply highlighting test no longer fails when a minute turns

##### Fixed

- `a_reply_shown_mid_block_is_highlighted_on_another_thread_as_it_goes_on`
  compared a reply laid out while streaming with the same chat built
  again after waiting for highlighting. Both chats' messages were sent at
  the real time and every block's header shows that time to the minute,
  so whenever a minute turned during the wait (more likely in a busy
  parallel test run) the header lines differed and the test failed. The
  highlighting tests in `chat_lines` now send their messages at a fixed
  time and read headers at it, as the header tests do; what they check is
  unchanged. The inbox fold test moved to `chat_lines/inbox_fold_tests.rs`
  to keep `tests.rs` under 500 lines.

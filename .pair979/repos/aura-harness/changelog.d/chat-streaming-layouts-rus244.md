### The desktop's native chat lays out a streaming reply once

##### Changed

- A reply being streamed into the desktop's chat lays out only its open
  end on each chunk; the lines before it are laid out once. A new
  benchmark (`native_chat_stream_timings`) times a chunk to its frame.

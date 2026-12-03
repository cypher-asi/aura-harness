### The desktop's native chat paints only the open end of a streaming reply

##### Changed

- A reply being streamed into the desktop's native chat no longer has
  every element written again on each chunk: the quads of the elements
  it shares with the frame before are kept, and only the elements on
  screen go into the frame. On a 2,000-line reply a chunk reaches its
  frame in p99 3.9 ms instead of 15.5 ms (release, 4 idle cores).
  `native_chat_stream_timings` now prints p95 as well.

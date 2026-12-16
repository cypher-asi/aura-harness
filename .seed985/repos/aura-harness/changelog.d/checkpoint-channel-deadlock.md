### Channel messages keep processing after checkpoint ticks

##### Fixed

- Release the channel-members lock before checking their checkpoint locations.
  With cloud connected, the periodic checkpoint worker could otherwise lock
  it twice, leaving messages on Thinking and stopping channel queue updates
  until the app restarted.

### The merge queue runner starts after boxd resizes its machine

##### Fixed

- The merge queue's cloud runner never started: its machine comes from
  the base image at that image's size and is then resized, which boxd
  does by rebooting it, and the node the image had running didn't come
  back. Every claim was refused with `Connection refused`, so merges
  waited, and retries found the same machine without a node. Before the
  claim, Aura now asks the runner's machine whether its node answers and
  starts it when it doesn't, which also mends the runner machines left
  that way.

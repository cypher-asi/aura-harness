### A cloud start no longer waits for its project's snapshot to be rebuilt

##### Changed

- When a project's lockfiles change, say a merge that adds a crate to
  `Cargo.lock`, a cloud agent's machine now starts from the project's last
  snapshot at once, and its boot console says so. Before, the start waited
  for a full rebuild from the base, a quarter of an hour for this
  repository. The next snapshot is built in the background on a machine
  made from the last one, so cargo compiles only what changed; it is built
  on the base again after such a build fails, or after ten in a row. A
  toolchain change still builds before the start, and a commit whose build
  failed for its code is not built again.
- While a snapshot builds, the build step's waiting line counts the crates
  cargo has compiled, against the last full build: `cargo test --no-run in
  repos/aura-harness (3 of 3): 1,690 of about 1,840 crates compiled`.

##### Fixed

- Switching to a member's chat while its machine booted rebuilt the boot
  console from the chat's notes, which lost the running step's time, its
  progress and its waiting line, so a long build looked stalled at the same
  share of the bar. The console now shows each from when it came.

### The merge queue settles `use`-list conflicts and warns of entries ahead

##### Fixed

- Two entries that each added or dropped a name in one braced `use`
  list (a crate's `pub use app::{...}`) conflicted, because rustfmt
  rewraps the names around any change, and the second went back to its
  agent. The queue now merges both sides' names, formats the file with
  rustfmt and lands it checked; a conflict anywhere else in the file
  still goes back. The early conflict warning stays quiet about these.
- `aura-ui-terminal`'s re-exports are one name per `pub use` line, and
  the rust-engineer's rules say to write them so.

##### Added

- A queued entry that merges cleanly with main is also dry-run against
  the entries ahead of it that change the same files, and its agent is
  told which one it would conflict with while that one is still being
  checked, instead of only after it lands.

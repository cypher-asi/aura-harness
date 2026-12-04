### Queue checks of a script check only what reads it

##### Changed

- A change to a script in the harness's `scripts/` no longer checks the
  whole workspace. It checks the crates whose Rust files name the
  script (a test that runs it, a build script that reads it, a comment
  on the file it generates) and the crates that depend on them; a
  script no crate names checks nothing. A change to the icon generator
  now checks 7 crates instead of 58.

### A flaky queue-bench test

##### Fixed

- `aura cloud queue-bench`'s pick treats warm runs under a second apart
  as equally fast, so its test no longer fails at random on main.

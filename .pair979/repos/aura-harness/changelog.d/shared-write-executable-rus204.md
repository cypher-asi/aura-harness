### Every test's stand-in program is written without the "Text file busy" race

##### Fixed

- The fake `boxd` in the cloud setup test and the hook scripts in the
  `aura-node` and `aura-plugin-hooks` tests were written and run the
  same way as the fake `gh` that failed in the merge queue with "Text
  file busy". Under parallel test runners they would have failed the
  same way eventually. They now use the same fix: a separate `sh`
  process writes each script, so the test process never holds it open.
  The helper moved to one shared place,
  `aura_core_types::test_support::write_executable`, a hidden module
  every test can call, rather than a test-only cargo feature.

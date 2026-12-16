### The push timeout tests pass on every machine

##### Fixed

- `spawn_git_times_out` and `git_push_retries_on_timeout_then_errors_out`
  in `aura-exec-tools` failed on cloud machines. They pushed to an
  unroutable `https://` address, which the agent shell's push block
  rewrites, so git failed at once instead of timing out. They now push
  to a local bare repository whose receive step never answers. That
  needs no network, and no git config on the machine can rewrite it.

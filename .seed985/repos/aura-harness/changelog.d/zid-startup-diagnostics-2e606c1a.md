### Desktop startup diagnostics

##### Changed

- Search normal logs for `zid_startup` to follow saved-session reads, renewal, owner installation and build-provider checks by process. An unreadable session is distinct from an absent one. Logs show skips, retries and recovery without credentials or provider error text.

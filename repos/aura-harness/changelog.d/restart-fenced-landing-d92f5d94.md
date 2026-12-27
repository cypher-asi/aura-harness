### Verify queue handoff after restart and clarify lease times

A disposable regression follows a pending cloud request through desktop restart, runner renewal, fenced merge and stale-owner rejection. Lease diagnostics now identify estimated renewal times and report unknown instead of a future heartbeat for long legacy grants.

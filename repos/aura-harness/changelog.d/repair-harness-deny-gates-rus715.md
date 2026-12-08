### Restore the harness dependency checks

The security workflow now passes the harness policy to cargo-deny before its `check` subcommand. The harness uses patched dependencies and maintained calendar and file-picker libraries. Cloud gRPC and WebSocket connections validate certificates against the platform trust store, matching the HTTP client.

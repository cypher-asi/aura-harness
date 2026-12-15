# Legacy desktop startup check

Run `scripts/legacy-startup.sh` from `repos/aura-api` in the monorepo with Bash, Git, tar and the usual API and Rust cloud build prerequisites. Git must have `19a41e51c87a14f9affb01ddcf98af114859073f` (`d81d14fa9^`). This is opt-in because it builds a second workspace from history. No service credentials, database or live VM are needed.

The ignored API test sends a legacy bootstrap request to the current fleet route with fake GitHub, blob and Boxd services. It captures the request and response JSON plus the token sent separately to `node claim --stdin`. The script extracts the pinned client into a temporary directory and patches only its `managed/provision_tests.rs` fixtures to use that exchange. The original client still validates the receipt and runs `VmFleet::provision`.

The loopback fleet mock checks the synthetic fleet bearer and the tests compare the client's bootstrap request with the captured request. The node mock checks the claim token on process creation, trigger, polling and deletion. Success must wait for deletion before publishing Ready; failed work must leave no published slot, token or ledger entry and request destruction.

This is JSON replay, not a live connection between the client and API. The historical test override routes the node probe to loopback. It does not exercise desktop UI, DNS/TLS, real work execution, snapshot provisioning or server-side destruction. The script removes its temporary exchange and source tree on exit.

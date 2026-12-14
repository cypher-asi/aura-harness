# Private recovery release rehearsal (disabled)

`workflow.template.json` is review data for policy `4151e439c`, not an installable workflow. Null means missing, never optional. There is no trigger, provider integration, signing operation or release path. Filling in the template cannot activate it.

## Decisions

- Choose independent manual dispatch from a protected private release repository. Neither source CI, a recovery request, dispatch access nor a sibling signer grants authority. Use fresh GitHub-hosted jobs, never the affected runner or its caches.
- Choose separate external non-exportable Ed25519 keys. Only each approved signing job may use short-lived OIDC authentication for its own key. Require an exact issuer, audience, release repository, protected ref, reviewed workflow revision and role environment binding, with expiry and replay controls. Deny if the provider cannot enforce isolation or support pure Ed25519 over the message bytes. No shared fallback, static credential or key export. OIDC authenticates the workload, not the release owner.

## Required gates (all unverified)

1. **Preflight:** Independently confirm current branch and environment protections for approved refs, required reviewers, no bypass or self-approval. Verify the owner's mandate and explicit build approval binding a unique release ID, both private repositories, reviewed sources, workflow and complete input inventories. Require full lowercase 40-hex commits for sources, workflow and every action (repository to commit map), and lowercase 64-hex SHA-256 pins for every tool (name to digest map). Check actual resolutions and tool bytes before use.
2. **Build:** Read-only private source access, no signing rights. Check actual checkouts, store outputs under distinct immutable IDs and hash exact downloadable `.bin` bytes, not wrappers.
3. **Authorize manifest:** `external_policy.expected` shows the exact `manifest.json` shape, not a source of trust. Freeze one UTF-8 manifest for both roles, including build run and attempt as positive decimal strings. Obtain explicit owner approval for the release ID and SHA-256 of those exact bytes, excluding signatures and approvals. Rebuilds need fresh approval.
4. **Sign API and controller independently:** Require distinct protected environment approvals for that manifest. Each signer independently retrieves the manifest and its own artifact by immutable ID, rehashes and checks all bindings without executing downloaded code. Neither may invoke the other. The detached 64-byte signature contract covers RFC 8785 JSON with exactly `release_id`, `manifest_sha256`, `role`, `repository`, `commit`, `artifact_id`, `sha256`.
5. **Verify pair:** A fresh read-only job must recheck protections and approvals, independently retrieve the five listed files and check all three hashes and both signatures for the same approved attempt. Verifier `1acd074b1` requires a separate trusted policy outside the bundle: approved digest, independently expected manifest and distinct role identities and pinned raw 32-byte public keys as lowercase hex. Never derive policy from the bundle. Even `integrity=verified live_release=deny` is review evidence only.

Deny the entire pair on missing, stale, duplicate, conflicting or unverifiable evidence, skipped stages or mismatches. Re-establish trust and obtain fresh authorization before retrying. Actual protections, owner authority, approvals, pins, provenance, immutable retrieval, custody, OIDC restrictions, trust roots and revocation remain unverified.

## Offline checks

From this directory with Python 3.11+:

```sh
python3 -IB test_bootstrap.py -v
python3 -IB refuse.py
```

The second command **must exit 1** with `live_release=deny verified_controls=0 missing=13 untrusted=0`. Pass `-` for synthetic JSON on stdin (maximum 65536 bytes). Counts describe only supplied control slots; omitted fields are not inferred. Every supplied claim is untrusted. This diagnostic is neither a schema validator nor a gate that can grant access. Treat errors or absent verdicts as denial. Tests use metadata only, not credentials, key generation, signing or live services.

# Offline recovery pair check

**Live release is always denied.** This implements only the local integrity portion of `docs/runner-release/recovery-signing.md` at `4151e439c67f`. Exit 0 means both signatures and all three hashes matched the supplied policy. It prints `integrity=verified live_release=deny` and the manifest SHA-256 for review. Never connect exit status to signing, publication, deployment or runner recovery. Treat any error, missing verdict or mismatch as rejection of the entire pair. Re-establish independent evidence before retrying.

## Run locally

Use a trusted, disconnected POSIX host with Python 3.11+ and preinstalled `cryptography` (Ed25519; version 40+ for the test key serialization). No downloads, extraction, artifact execution or network service are needed. Use immutable snapshots on local storage, trusted parent paths, no concurrent writers or network mounts. Bound disk and processing resources externally; artifacts are streamed without a size cap.

```sh
python3 -IB tools/runner-release/verify.py /local/bundle /trusted/policy.json
python3 -B -m unittest discover -s tools/runner-release -v
```

The tests generate synthetic artifact bytes and fresh in-memory Ed25519 keys, independently construct signed messages and discard temporary files. The verifier accepts no private keys.

## Inputs

Obtain the policy **independently**, never by copying values or keys from the bundle. Its resolved path must be outside the bundle. Path separation alone cannot authenticate its origin. Supply exactly these policy fields:

- `manifest_sha256`: SHA-256 of the exact manifest bytes, including any whitespace.
- `expected`: the full independently expected manifest object specified below.
- `signers`: an object with exactly `api` and `controller`, each containing `identity` (token) and `public_key` (32 raw Ed25519 public key bytes encoded as 64 lowercase hex characters). Pin independently vetted keys directly as trust roots. Keys and case-insensitive identity labels must be distinct. Each role uses only its pinned key; the identity label is an external mapping, not a signed identity claim.

The bundle directory must contain exactly `manifest.json`, `api.bin`, `controller.bin`, `api.sig` and `controller.sig`. Use single-link regular files, no symlinks. Each JSON file is UTF-8, at most 65536 bytes, with no duplicate or additional fields. Manifest and expected object must match. All leaf values are strings. A token matches `[A-Za-z0-9][A-Za-z0-9_.-]{0,127}`, a repository is `token/token`, commits are 40 lowercase hex characters and SHA-256 values are 64 lowercase hex characters.

| Manifest field | Required value |
| --- | --- |
| `release_id` | Token |
| `workflow_commit` | Commit |
| `action_commits` | Nonempty repository to commit map |
| `tool_sha256` | Nonempty tool token to SHA-256 map |
| `build_run`, `attempt` | Positive decimal strings, no leading zeros, at most 20 digits |
| `roles` | Exactly `api` and `controller`, each with `repository`, `commit`, `artifact_id` (distinct token) and `sha256` of its exact `.bin` bytes |

Inventory keys must be unique ignoring case. Each `.sig` is a 64-byte detached Ed25519 signature over the RFC 8785 JSON object containing the four role entry fields plus `role` (`api` or `controller`), `release_id` and `manifest_sha256`. The fixed ASCII keys and restricted string values allow compact sorted JSON without general number or Unicode canonicalization. Both messages bind the same manifest, including the run and attempt.

## Unverified policy conditions

This check cannot establish owner mandate, build or manifest authorization, separate environment approvals, branch protections, reviewer and bypass rules, stage ordering, or the freshness, expiry or revocation of any evidence. An old matching policy and bundle can replay successfully. It cannot establish key ownership, independent custody, signer scope or isolation, host cleanliness, read-only builder access, actual checkouts, inventory completeness, tools used, artifact provenance, immutable storage or independent retrieval by ID. Those remain separate blocking gates, even for a matching pair.

# Recovery signing (inactive)

**Blocked.** This is a review model, not a GitHub Actions file. It cannot authorize, sign, publish or deploy a release. Every `null` is missing required evidence, not a wildcard. Filling in this example does not enable it.

## Decisions

Use fresh GitHub-hosted jobs on protected revisions, never the runner being recovered or its caches. Require explicit authorization from a verified release owner. A green CI run, a request to recover or repository write access is not release authority. Keep API and controller approvals and signing identities separate. Neither signature can substitute for the other.

## Workflow model

```json
{
  "enabled": false,
  "decision": "deny",
  "host": "github-hosted",
  "request": {
    "release_id": null,
    "workflow_commit": null,
    "action_commits": null,
    "tool_sha256": null,
    "branch_protection_evidence": null,
    "environment_protection_evidence": null,
    "owner_authority_evidence": null,
    "owner_build_authorization": null
  },
  "stages": {
    "preflight": [],
    "build": ["preflight"],
    "authorize_manifest": ["build"],
    "sign_api": ["authorize_manifest"],
    "sign_controller": ["authorize_manifest"],
    "verify_pair": ["sign_api", "sign_controller"]
  },
  "manifest_sha256": null,
  "owner_manifest_authorization": null,
  "signed_fields": ["release_id", "manifest_sha256", "role", "repository", "commit", "artifact_id", "sha256"],
  "roles": {
    "api": {
      "stage": "sign_api", "scope": "recovery-api",
      "repository": null, "commit": null, "artifact_id": null, "sha256": null,
      "approval": null, "identity": null, "trust_root": null, "signature": null
    },
    "controller": {
      "stage": "sign_controller", "scope": "recovery-controller",
      "repository": null, "commit": null, "artifact_id": null, "sha256": null,
      "approval": null, "identity": null, "trust_root": null, "signature": null
    }
  }
}
```

## Evidence required at each stage

1. **Preflight.** Independently verify current protected branch rules, reviewed workflow and source revisions, and protected environments restricted to those refs with required reviewers, no bypass and no self-approval. Verify the owner's current mandate against an independent authority record and their explicit build approval for this unique release ID, repositories, revisions and build inputs. Require full 40-character lowercase hex Git commits for both sources, workflow and every action (repository-to-commit map). Verify every tool against an approved name-to-SHA-256 map before use. Reject floating refs, incomplete inventories and resolved revisions different from approved pins.
2. **Build.** Give the builder read-only source access and no signing authority. Check the actual checkouts against their pins. Store each output under a distinct immutable artifact ID. Hash the exact downloadable bytes, not a filename or transport wrapper. Record SHA-256 as 64 lowercase hex characters.
3. **Authorize manifest.** Freeze a manifest containing the release ID, workflow and dependency pins, build run and attempt, and exactly one repository, commit, artifact ID and digest per role. Hash its exact immutable bytes, excluding approvals and signatures. Require the verified release owner's explicit approval of that digest and release ID before either signer proceeds. A rebuild requires new approval.
4. **Sign independently.** Each protected environment requires its own role approval for this manifest. Restrict each signer to its own scope and distinct identity under independently configured trust policy. Neither signer may invoke the other or execute downloaded code. Each retrieves the approved manifest and its own artifact by ID, rehashes both and checks every binding before signing the `signed_fields` object as RFC 8785 canonical JSON. Use the role key as `role`. Keep signatures detached.
5. **Verify the pair.** A fresh read-only verifier rechecks protections and approvals, downloads the approved manifest and both artifacts independently, and recomputes all three hashes. Reconstruct each signed object from approved data. Cryptographically verify both signatures against the expected role identities and pinned trust roots from external policy, never from the bundle itself. Require both roles from the same approved release and attempt. Record the verdict and evidence references for review only.

At every gate, deny on missing, expired, conflicting, duplicate or unverifiable evidence, skipped dependencies or any mismatch. Stop without partial acceptance. Re-establish trust and obtain fresh authorization before retrying. Live protections, owner authority, actual pins, signer integration and trust policy remain unverified.

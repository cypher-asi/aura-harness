---
name: Redeploy and verify aura-gateway
overview: Deploy the current main revision to the existing Render service and verify the live routes without changing billing data.
created_at: 2026-12-06T21:05:22Z
author: 3317023127f72f3fd611bcccfe767c54615f3f2f1f50c7852fd41623089f366b
machine: local
todos:
- id: target
  content: Resolved origin/main; checked access. No Render credentials or gateway deploy workflow available to confirm service settings.
  status: completed
  phase: Deployment
- id: deploy
  content: 'Deployment skipped: cannot inspect the configured source or trigger a gateway deployment with available access.'
  status: cancelled
  phase: Deployment
- id: verify
  content: Checked existing production health and all four read routes without credentials; health ok, billing and control paths 404.
  status: completed
  phase: Verification
---

# Redeploy and verify aura-gateway

Deploy the current main revision to the existing Render service and verify the live routes without changing billing data.

## Todos

- [x] Resolved origin/main; checked access. No Render credentials or gateway deploy workflow available to confirm service settings.
- [-] Deployment skipped: cannot inspect the configured source or trigger a gateway deployment with available access.
- [x] Checked existing production health and all four read routes without credentials; health ok, billing and control paths 404.

<!-- end of generated header: edit below -->

## Confirm the deployment target
`docs/monorepo.md` describes a switch from the legacy gateway repository. Resolve the remote main SHA and inspect the existing service through authorized deployment access. Confirm its source repository, branch and build root before triggering anything. If the source is wrong or access is missing, report the exact mismatch or missing permission instead of changing settings or deploying the legacy revision. No source files need changes.

## Verify the release
Trigger one deployment of the identified SHA, wait for its live status and match the provider's running revision to the intended SHA. Check the production health endpoint. Probe the documented billing routes without credentials and compare their responses with an unknown route to distinguish authentication from a missing route. Use method checks without invoking write handlers. Do not authenticate to the account endpoint: `repos/aura-gateway/docs/api.md` notes that even a read can create an account. Report status codes and distinguish route registration from downstream billing functionality.

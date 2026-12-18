# One error model for launch

Part of the [cloud VM launch rebuild](README.md). Every launch failure, on
the server or the client, is one value: it names the phase, the cause and
the next action, and it reaches the user as written.

## The value

Defined once in `aura-launch::wire` and used by aura-api, the client and
the boot journal:

```rust
pub struct LaunchFailure {
    /// The phase that failed (`phases.md`), e.g. `reserve`.
    pub phase: Phase,
    /// Stable machine-readable cause, e.g. `CAPACITY_EXHAUSTED`.
    pub code: Code,
    /// One or two sentences for the user, written by whoever saw the failure.
    pub message: String,
    /// What the user or the client should do next.
    pub next: Next,
    /// Seconds to wait first, for `Next::RetryAfter`.
    pub retry_after: Option<u32>,
    /// What is left behind, if anything.
    pub cleanup: CleanupState,
    /// The launch, when one was recorded.
    pub launch: Option<Uuid>,
    /// The server's request id, matching its log line.
    pub request_id: Option<String>,
}

pub enum Next { Retry, RetryAfter, Wait, SignIn, AskAdmin, UpdateApp, ContactSupport, None }
pub enum CleanupState { Nothing, Done, Pending { remaining: Vec<String> } }
```

On the wire:

```json
{"error": {
  "phase": "reserve",
  "code": "CAPACITY_EXHAUSTED",
  "message": "No free cloud VM slot. Slot 0 (aura-vm-3f2a…) holds member RUS1002, sleeping. Slot 1 (aura-vm-3f2a…-1) exists at boxd with no reservation, left by an interrupted launch. This account has no other slot grants.",
  "next": "contact_support",
  "retry_after": null,
  "cleanup": {"state": "nothing"},
  "launch": null,
  "request_id": "9c1e…"
}}
```

## Rules

- **Built where the failure happens.** A phase returns a `LaunchFailure`.
  There is no stage string to set and no table that maps one error into
  another afterwards.
- **The server writes the message.** Messages come from static templates
  in `aura-launch::wire::messages` filled only with safe values: VM names,
  ordinals, member codes, phase names, provider status code names (`PermissionDenied`,
  `ResourceExhausted`), exit codes, durations, schema versions and masked
  node log tails. Provider reply text, labels other than those listed,
  tokens and stderr are never put in a message.
- **The client shows it verbatim.** It adds one sentence for `next` and,
  for `CleanupState::Pending`, what remains. A client that does not know
  a `code` still shows the `message`, so a client older than the API never
  falls back to a generic denial.
- **One HTTP status per `next`.** `sign_in` 401, `ask_admin` and `none`
  403, `update_app` 410, `retry` and `retry_after` 503 (with
  `Retry-After`), `wait` 202, `contact_support` 409. The body is the same
  for every status. Two answers are about the request, not a phase: an
  unknown launch is 404 `LAUNCH_NOT_FOUND`, and a launch record the API
  could not read or write is 503 `SERVICE_NOT_READY` (`next: retry`).
- **Transport failures become the same value on the client.** A timeout or
  dropped connection while waiting on `advance` becomes
  `{phase: <phase it waited on>, code: API_UNREACHABLE, next: retry}`. It
  never implies the launch failed: the record is still there, and the next
  advance reads it.
- **Cleanup is part of the failure.** The headline is the original cause;
  `cleanup` says what was undone or what remains. Cleanup never replaces
  the cause with "uncertain".
- **One log line per failure.** aura-api logs `phase`, `code`, `next`,
  `cleanup`, `launch`, `request_id` and duration under target
  `aura_api::launch`. The client's boot journal records the same value in
  the stage's `detail` and the boot's `failed` field (`docs/boot-logs.md`).

## Codes

| Code | Phase | Next | Message says |
|------|-------|------|--------------|
| `SIGN_IN_REQUIRED` | authorize | sign_in | Sign in to ZID again; launches need a sign-in under 10 minutes old. |
| `ACCESS_DENIED` | authorize | ask_admin | Which rule refused: not on the VM allowlist and not a writer of the linked project; or no GitHub link. |
| `ACCESS_UNAVAILABLE` | authorize | retry | GitHub could not be asked whether the account may launch. |
| `SERVICE_NOT_READY` | preflight | contact_support or retry_after | The missing prerequisite: schema version, release, snapshot, boxd key reach. |
| `REQUEST_INVALID` | reserve | update_app | Which request field is invalid (agent id, install name, protocol); usually an app and API out of step. |
| `MEMBER_ALREADY_PLACED` | reserve | none | The member already has VM `<name>`, and its state; wake it instead. |
| `CAPACITY_EXHAUSTED` | reserve | ask_admin or contact_support | Every occupied slot and what occupies it, and whether extra grants exist. |
| `SLOT_CONTENDED` | reserve | retry | Another launch took the slot at the same moment. |
| `SLOT_CONFLICT` | create, boot | contact_support | VM `<name>` exists at boxd but is not this launch's; it was not touched. |
| `PROVIDER_REFUSED` | create, any provider call | contact_support or ask_admin | The boxd operation and its status code name (e.g. GetVm PermissionDenied, quota). |
| `PROVIDER_UNAVAILABLE` | any provider call | retry | The boxd operation that timed out or could not be reached. |
| `BOOT_TIMEOUT` | boot | retry | The VM did not reach running in 5 minutes; last status seen. |
| `NODE_START_FAILED` | node | retry or contact_support | Exit code and the last lines of the node log. |
| `RELEASE_MISMATCH` | node | retry | The VM's binary is not the pinned release. |
| `PLAN_SETUP_FAILED` | plans | sign_in or retry | Which plan could not be attached. |
| `NODE_TOKEN_MISMATCH` | claim | none | The client sent a different node token (a bug; reported, not retried). The request is refused and the launch is unchanged. |
| `CLAIM_REJECTED` | claim | contact_support | Which claim field differed (build, protocol, port, sealed). |
| `NODE_UNREACHABLE` | claim, wake | retry | The node did not answer. |
| `SECURE_FAILED` | secure | retry | The sub-step: port pin, challenge, retain, recovery enrollment. |
| `HUB_STATE_CONFLICT` | register | contact_support | The hub already records another machine for this agent. Built: the launch is cancelled and the recorded entry is left as it was. |
| `WORKSPACE_SYNC_FAILED` | sync | retry | Upload, unpack, checkout or import, with the node's error. Built: the client reports `upload` (the node unpacks and checks out inside it) or `import`, with the node's fixed failure text masked. |
| `SHELL_PROBE_FAILED` | probe | retry | The command, its exit code and output tail. Built: the command is `git status --porcelain` through the node's workspace inspection; its exit code is "did not finish" (the node does not return it) and the tail is the node's masked failure text. |
| `CLEANUP_PENDING` | cleanup | wait | What remains: VM still present, reservation not released. |
| `API_UNREACHABLE` | any (client) | retry | The API did not answer while the launch was in this phase. |
| `UPDATE_APP` | any | update_app | This app is older than the API supports. |
| `MODEL_ACCESS` | first turn (not launch) | sign_in or retry | The model or plan the agent uses could not be reached; the VM is kept. Built (follow-up 2): the reason, one of `ModelAccessReason` (denied: sign_in; no credits, usage limit, rate limit, no model, call failed, output limit, timed out: retry), from the disposable task's terminal code; never the provider's text. |
| `LAUNCH_NOT_FOUND` | any (request) | none | This account has no such launch. Answered with 404, not the status for `none`. |

New codes are added, never renamed or reused. Removing one bumps the
launch protocol.

## Past failures, mapped

Each failure reported on `main` at `33abc69f`, what the user saw, and what
the new model shows instead.

| Past failure | What the user saw | Now |
|--------------|-------------------|-----|
| Fresh launch refused because the VM name already existed (`bootstrap → refused → namesake_exists`, `cleanup=none`), though another slot grant existed | `VM_SLOT_OCCUPIED`: "Managed VM slot occupied. Contact support. Do not retry placement." | `reserve` skips the occupied ordinal and takes the granted one. With no free ordinal: `CAPACITY_EXHAUSTED` naming the VM with no reservation and the grants. (RUS1001's fix already covers the legacy primary case.) |
| Readiness 503s | Launch failed as unavailable with no reason | `preflight` returns `SERVICE_NOT_READY` naming the dependency; `/health/ready` reports launch prerequisites without changing its status. |
| A failed VM destroy left machines behind | `VM_START_UNCONFIRMED` / "could not confirm VM creation or cleanup" and an orphan | `cleanup` stays `CLEANUP_PENDING` and retries until the instance is confirmed absent; the original cause stays the headline. |
| GetVm permission denials | Generic `FLEET_REFUSED` 403 | `SERVICE_NOT_READY` in `preflight`: "boxd GetVm returned PermissionDenied for `<name>`: the API's boxd key may not read this account's VMs", before anything is made. A denial later in the launch is `PROVIDER_REFUSED`. |
| Generic error messages that hid the cause | "Cloud VM bootstrap refused (403)" | Every failure has a phase, code, server-written message and next action. |
| Client builds lagging the API | A new server code fell through to `FleetDenied` | The client shows `message` for codes it does not know; protocol negotiation picks the path; removed actions answer `UPDATE_APP`. |
| Recovery enrollment only possible at fresh bootstrap | Enrollment silently absent after any retry | `secure` records enrollment as a sub-step that can re-run, or run later through `.../enroll`, for launches this API recorded. |
| Slot grants and migrations 0010/0011 as hidden prerequisites | 403 deep in the launch | `preflight` names a schema below 12; `CAPACITY_EXHAUSTED` says whether grants exist. |

## Old codes, mapped

For B2 (old path, additive fields) and for reading old logs. Since B2 an old
`/vms` refusal keeps its `code` and status, and adds the failure's `phase`,
`message`, `next`, `cleanup` and `request_id`, with its new code as
`launch_code` (`routes/fleet/vms/explain.rs`). The old path knows less than
the new phases do, so some rows are coarser there than on the new path:

| Old stage or code | New phase and code |
|-------------------|--------------------|
| `github_link_missing`, `writer_denied` → `VM_ACCESS_DENIED` | authorize, `ACCESS_DENIED` |
| `github_configuration`, `github_link_lookup`, `writer_lookup` → `VM_ACCESS_UNAVAILABLE` | authorize, `ACCESS_UNAVAILABLE` |
| `owner_mismatch`, `name_mismatch`, `slot_validation` → `VM_REQUEST_INVALID` | reserve, `REQUEST_INVALID` naming `owner`, `name` or `agent and install` |
| `digest_mismatch` → `VM_RELEASE_CHANGED` | old path: preflight, `SERVICE_NOT_READY`, `next: retry`. Gone on the new path: the release is pinned at reserve |
| `capacity` → `VM_CAPACITY_EXHAUSTED` | reserve, `CAPACITY_EXHAUSTED` (the old path lists no occupants) |
| `member_placed` (new in B2, split from `reservation_occupied`) → `VM_SLOT_OCCUPIED` | reserve, `MEMBER_ALREADY_PLACED` |
| `namesake_exists`, `reservation_occupied` → `VM_SLOT_OCCUPIED` | old path: reserve, `SLOT_CONFLICT` naming the VM. New path: `CAPACITY_EXHAUSTED` listing the occupants |
| `namesake_lookup` → `VM_STATUS_UNAVAILABLE` | preflight or reserve, `PROVIDER_UNAVAILABLE` / `PROVIDER_REFUSED` |
| `image_selection`, `snapshot_ready` → `HUB_RELEASE_UNAVAILABLE` | preflight, `SERVICE_NOT_READY` |
| `plan_*` → `VM_PLAN_*` | plans, `PLAN_SETUP_FAILED` (claim with plans: `CLAIM_REJECTED`) |
| `restore`, `running`, `running_timeout` | create, `PROVIDER_*`; boot, `BOOT_TIMEOUT` |
| `node_exec`, `node_start`, `domain` | node, `NODE_START_FAILED`; boot, `SLOT_CONFLICT` for a wrong domain |
| `claim` → `VM_CLAIM_FAILED` | claim, `CLAIM_REJECTED` (field `receipt` on the old path) / `NODE_UNREACHABLE` |
| `proxy_port`, `proxy_challenge`, `retain` | secure, `SECURE_FAILED` |
| any `*_uncertain` cleanup | `CLEANUP_PENDING` attached to the original failure; on the old path, which never retries a cleanup, `next` becomes `contact_support` |
| `model_access` → `VM_MODEL_DENIED` | first turn, `MODEL_ACCESS` |

Stages outside launching (`account_lookup`, `configuration`, `lifecycle_*`,
`generation`, `reservation`) keep today's body with no added fields.

Since B9 only the stages the kept actions (`list`, `get`, `wake`,
`hibernate`, `destroy`, `model`) can reach are left in the table. The
launch stages above are history, for reading old logs. The retired
actions answer 410 with an `UPDATE_APP` failure in phase `reserve`, and
no old `code`.

## Client side

`CloudError::Launch(LaunchFailure)` replaces `SlotOccupied`,
`UnconfirmedBootstrap` and `SelectionUnavailable` in
`crates/engine/aura-engine-cloud/src/error.rs` (B6 adds the new one, B9
removes those three). `FleetDenied` and `VmRefused` stay for the
`/v1/cloud/vms` actions B9 keeps (wake, model, list), which still refuse
with old codes. Since B9, an API without launch protocol 1 is
`SERVICE_NOT_READY` (the client writes it: the API must be updated). Its
`Display` is the `message` followed by the sentence for `next`:

| Next | Sentence |
|------|----------|
| retry | "Try again." |
| retry_after | "Aura tries again in N s." (the driver does) |
| wait | "Aura is finishing cleanup and will tell you when it is done." |
| sign_in | "Sign in to ZID again, then retry." |
| ask_admin | "Ask an administrator of this account." |
| update_app | "Update Aura to launch cloud VMs." |
| contact_support | "Contact support with request id R." |
| none | nothing added |

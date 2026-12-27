# Supervised cloud startup and runner handoff

Build from the monorepo. Both fleet and the harness include `aura-engine-cloud/src/vm` scripts. The shared installer reloads systemd and refuses to replace an active workload's unit. Nodes start immediately after installation. Hub activation checks the unit and saves the hub's own key and grant before enabling the service. Both paths require an active service. The API embeds the shared installer so it can also restore releases whose setup command started the hub too early.

Agents, build providers and queue runners use the node unit under the guest login. Direct snapshots supply machine.env. Managed launches supply explicit authentication and workspace settings; the runner additionally binds loopback and reads a root-installed identity file. The coordinator uses the same installer but a dedicated account, unit, pairing and readiness checks. Provisioning, artifact verification and claim authorization remain role specific. Health is not proof of a claim. A supervised process restart is not permission to reuse an old claim or adopt a journal.

## Rollout and recovery

Validate disposable systemd images, service credentials, claim renewal after reboot and coordinator pairing before promotion. Publish compatible node and hub artifacts first, then fleet, then desktop. Leave existing active machines alone. Old clients retain generic errors. Roll back clients first; drain and verify ownership before reverting a service or image. Never replace a live unit or delete a journal to recover.

Before transfer, a stage refusal leaves Git unchanged by this command. Read the sanitized reason and trace. A conflict is not proof of failed authentication. For a lost response, check the owner, then request another switch explicitly. The same process can recognize the same journal and live predecessor epoch. A changed process, owner, epoch or journal requires reconciliation, not an automatic replay. After transfer, verify the Git owner and pinned runner page before treating cloud as ready. Never repeat an ambiguous transfer.

The isolated restart test uses two desktop processes, controlled skew, an injected refusal, a temporary Git remote and a real standby landing. Managed discovery and staging are substituted there. Separate fleet tests use fake Boxd; node journal and service tests use temporary directories and a fake supervisor. This is not a real VM reboot, a production trace diagnosis or one connected desktop-to-Boxd exercise.

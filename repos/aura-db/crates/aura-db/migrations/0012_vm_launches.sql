-- One row per cloud VM launch (repos/aura-harness/docs/cloud-boot/,
-- phases.md "The launch record"). Additive: no existing row changes.
--
-- The account_vms reservation of a launch is written in the same
-- transaction as its row and shares its generation, so old clients and the
-- old /vms path keep seeing, waking and destroying what a launch makes. An
-- account_vms row with no launch of its generation is a legacy row.
--
-- No secret is stored: the node token is kept as its BLAKE3 hash, plan
-- access is never written, and `body` holds only the pinned release, the
-- plan's provider, the failure the user saw, cleanup progress and phase
-- progress, as JSON written by aura-api.
CREATE TABLE vm_launches (
    id uuid PRIMARY KEY,
    org_id uuid NOT NULL,
    user_id uuid NOT NULL,
    idempotency_key text NOT NULL CHECK (idempotency_key ~ '^[A-Za-z0-9._-]{1,64}$'),
    member text NOT NULL CHECK (member ~ '^[a-f0-9]{64}$'),
    install text NOT NULL CHECK (install ~ '^[A-Za-z0-9-]{1,32}$'),
    ordinal smallint NOT NULL CHECK (ordinal BETWEEN 0 AND 63),
    machine text NOT NULL CHECK (machine ~ '^[a-z0-9-]{1,63}$'),
    generation text NOT NULL CHECK (generation ~ '^[a-f0-9]{64}$'),
    node_token_hash text NOT NULL CHECK (node_token_hash ~ '^[a-f0-9]{64}$'),
    -- The provider's immutable instance id, once `create` recorded it.
    instance text CHECK (octet_length(instance) BETWEEN 1 AND 256),
    phase text NOT NULL CHECK (phase ~ '^[a-z_]{1,32}$'),
    state text NOT NULL CHECK (state IN (
        'running', 'pending', 'ready_server', 'ready', 'sleeping',
        'cleanup_pending', 'failed', 'refused'
    )),
    -- The 30 s phase lease, in milliseconds of the caller's clock.
    lease_owner text CHECK (octet_length(lease_owner) BETWEEN 1 AND 64),
    lease_until_ms bigint,
    body text NOT NULL DEFAULT '{}' CHECK (octet_length(body) BETWEEN 2 AND 65536),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (org_id, user_id) REFERENCES org_members (org_id, user_id),
    -- A repeated start with the same key finds the same launch.
    UNIQUE (user_id, idempotency_key),
    UNIQUE (user_id, generation)
);

-- One open launch per member: failed and refused launches are closed.
CREATE UNIQUE INDEX vm_launches_one_open ON vm_launches (user_id, member)
    WHERE state NOT IN ('failed', 'refused');

ALTER TABLE vm_launches ENABLE ROW LEVEL SECURITY;
ALTER TABLE vm_launches FORCE ROW LEVEL SECURITY;
CREATE POLICY vm_launches_tenant ON vm_launches
    USING (org_id = aura_current_org() AND user_id = aura_current_user());

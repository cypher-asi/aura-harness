-- Opt-in only. A grant may pin this randomly generated policy ID instead
-- of an executable digest. Never convert an existing digest into a channel.
CREATE TABLE fleet_channels (
    org_id uuid NOT NULL,
    user_id uuid NOT NULL,
    pin text NOT NULL DEFAULT encode(sha256(uuid_send(gen_random_uuid())), 'hex')
        CHECK (pin ~ '^[a-f0-9]{64}$'),
    holder text NOT NULL CHECK (holder ~ '^[a-z0-9-]{1,63}$'),
    instance_id text NOT NULL CHECK (length(instance_id) BETWEEN 1 AND 256 AND instance_id <> holder),
    enabled boolean NOT NULL DEFAULT false,
    PRIMARY KEY (org_id, user_id, pin),
    FOREIGN KEY (org_id, user_id) REFERENCES org_members (org_id, user_id)
);

-- Write once in the same transaction as the permanent slot assignment.
-- Neither download capabilities nor provider credentials belong here.
CREATE TABLE fleet_versions (
    org_id uuid NOT NULL,
    user_id uuid NOT NULL,
    pin text NOT NULL,
    machine text NOT NULL CHECK (machine ~ '^aura-(agent|queue)-[0-9a-f-]+$'),
    build text NOT NULL CHECK (build ~ '^[a-f0-9]{16}$'),
    digest text NOT NULL CHECK (digest ~ '^[a-f0-9]{64}$'),
    PRIMARY KEY (org_id, user_id, machine),
    FOREIGN KEY (org_id, user_id, pin) REFERENCES fleet_channels (org_id, user_id, pin)
);

ALTER TABLE fleet_channels ENABLE ROW LEVEL SECURITY;
ALTER TABLE fleet_channels FORCE ROW LEVEL SECURITY;
ALTER TABLE fleet_versions ENABLE ROW LEVEL SECURITY;
ALTER TABLE fleet_versions FORCE ROW LEVEL SECURITY;
CREATE POLICY fleet_channels_read ON fleet_channels FOR SELECT
    USING (org_id = aura_current_org() AND user_id = aura_current_user());
CREATE POLICY fleet_versions_read ON fleet_versions FOR SELECT
    USING (org_id = aura_current_org() AND user_id = aura_current_user());
CREATE POLICY fleet_versions_bind ON fleet_versions FOR INSERT
    WITH CHECK (org_id = aura_current_org() AND user_id = aura_current_user()
      AND EXISTS (SELECT 1 FROM fleet_channels c WHERE c.pin = fleet_versions.pin
        AND c.org_id = fleet_versions.org_id AND c.user_id = fleet_versions.user_id AND c.enabled));

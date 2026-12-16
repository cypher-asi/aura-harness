-- Operators grant individual extra ordinals, never the application role.
-- Slot zero is the old single-user entitlement, including legacy machines.
CREATE TABLE vm_slot_grants (
    org_id uuid NOT NULL,
    user_id uuid NOT NULL,
    ordinal smallint NOT NULL CHECK (ordinal BETWEEN 1 AND 63),
    PRIMARY KEY (user_id, ordinal),
    FOREIGN KEY (org_id,user_id) REFERENCES org_members (org_id,user_id)
);
ALTER TABLE vm_slot_grants ENABLE ROW LEVEL SECURITY;
ALTER TABLE vm_slot_grants FORCE ROW LEVEL SECURITY;
CREATE POLICY read_vm_grants ON vm_slot_grants FOR SELECT
    USING (org_id = aura_current_org() AND user_id = aura_current_user());

ALTER TABLE account_vms
    DROP CONSTRAINT account_vms_pkey,
    ADD COLUMN ordinal smallint NOT NULL DEFAULT 0 CHECK (ordinal BETWEEN 0 AND 63),
    ADD COLUMN member text CHECK (member ~ '^[a-f0-9]{64}$'),
    ADD COLUMN install text CHECK (install ~ '^[A-Za-z0-9-]{1,32}$'),
    ADD CHECK ((member IS NULL) = (install IS NULL) AND (ordinal = 0 OR member IS NOT NULL)),
    ADD PRIMARY KEY (user_id, ordinal),
    ADD UNIQUE (user_id, member),
    ADD UNIQUE (user_id, generation);

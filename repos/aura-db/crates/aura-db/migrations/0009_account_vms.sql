-- Committed before provider create. Never expire an ambiguous allocation.
CREATE TABLE account_vms (
    org_id uuid NOT NULL,
    user_id uuid PRIMARY KEY,
    machine text NOT NULL UNIQUE,
    generation text NOT NULL CHECK (generation ~ '^[a-f0-9]{64}$'),
    FOREIGN KEY (org_id, user_id) REFERENCES org_members (org_id, user_id)
);
ALTER TABLE account_vms ENABLE ROW LEVEL SECURITY;
ALTER TABLE account_vms FORCE ROW LEVEL SECURITY;
CREATE POLICY account_vms_tenant ON account_vms
    USING (org_id = aura_current_org() AND user_id = aura_current_user());

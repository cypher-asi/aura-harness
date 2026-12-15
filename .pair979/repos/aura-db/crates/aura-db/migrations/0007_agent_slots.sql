-- Operator-approved private agent capacity, separate from queue authority.
-- A grant is for one installation and one build, not a provider credential.
CREATE TABLE agent_grants (
    slot uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    org_id uuid NOT NULL,
    user_id uuid NOT NULL,
    install text NOT NULL CHECK (install ~ '^[a-f0-9]{12}$'),
    release_sha text NOT NULL CHECK (release_sha ~ '^[a-f0-9]{64}$'),
    enabled boolean NOT NULL DEFAULT false,
    FOREIGN KEY (org_id, user_id) REFERENCES org_members (org_id, user_id),
    UNIQUE (org_id, user_id, slot, install, release_sha)
);

-- Never reuse a name or create a second writer after a timeout, even if
-- the machine has disappeared. Reconciliation is an operator decision.
CREATE TABLE agent_bindings (
    slot uuid PRIMARY KEY,
    org_id uuid NOT NULL,
    user_id uuid NOT NULL,
    install text NOT NULL,
    release_sha text NOT NULL,
    agent text NOT NULL CHECK (agent ~ '^[a-f0-9]{64}$'),
    machine text NOT NULL UNIQUE CHECK (machine ~ ('^aura-agent-' || install || '-[a-f0-9]{32}$')),
    bound_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (org_id, user_id, agent),
    FOREIGN KEY (org_id, user_id, slot, install, release_sha)
        REFERENCES agent_grants (org_id, user_id, slot, install, release_sha)
);

ALTER TABLE agent_grants ENABLE ROW LEVEL SECURITY;
ALTER TABLE agent_grants FORCE ROW LEVEL SECURITY;
ALTER TABLE agent_bindings ENABLE ROW LEVEL SECURITY;
ALTER TABLE agent_bindings FORCE ROW LEVEL SECURITY;
CREATE POLICY agent_grants_read ON agent_grants FOR SELECT
    USING (org_id = aura_current_org() AND user_id = aura_current_user());
CREATE POLICY agent_bindings_read ON agent_bindings FOR SELECT
    USING (org_id = aura_current_org() AND user_id = aura_current_user());
CREATE POLICY agent_bindings_add ON agent_bindings FOR INSERT
    WITH CHECK (org_id = aura_current_org() AND user_id = aura_current_user()
        AND EXISTS (SELECT 1 FROM agent_grants g WHERE g.slot = agent_bindings.slot AND g.enabled));

-- Empty by default. Only the release operator (not the API role) may
-- approve capacity. One permanent nonce per candidate, across all tenants.
CREATE TABLE runner_grants (
    nonce       text PRIMARY KEY CHECK (nonce ~ '^[0-9a-f]{8}$'),
    org_id      uuid NOT NULL,
    user_id     uuid NOT NULL,
    github_id   bigint NOT NULL CHECK (github_id > 0),
    owner_login text NOT NULL CHECK (owner_login ~ '^[a-z0-9-]{1,39}$'),
    target      text NOT NULL CHECK (char_length(target) BETWEEN 1 AND 200),
    release_sha text NOT NULL CHECK (release_sha ~ '^[0-9a-f]{64}$'),
    snapshot    text NOT NULL CHECK (btrim(snapshot) <> ''),
    enabled     boolean NOT NULL DEFAULT false,
    FOREIGN KEY (org_id, user_id) REFERENCES org_members (org_id, user_id),
    UNIQUE (org_id, user_id, nonce, github_id, owner_login, target, release_sha, snapshot)
);

-- No update or delete policy: retries cannot recycle an old slot, even
-- after a request timeout or an externally deleted machine.
CREATE TABLE runner_bindings (
    nonce       text PRIMARY KEY,
    org_id      uuid NOT NULL,
    user_id     uuid NOT NULL,
    github_id   bigint NOT NULL,
    owner_login text NOT NULL,
    target      text NOT NULL,
    release_sha text NOT NULL,
    snapshot    text NOT NULL,
    repo_id     bigint NOT NULL CHECK (repo_id > 0),
    repo_name   text NOT NULL CHECK (split_part(repo_name, '/', 1) = owner_login),
    bound_at    timestamptz NOT NULL DEFAULT now(),
    UNIQUE (org_id, user_id, repo_id, target),
    FOREIGN KEY (org_id, user_id, nonce, github_id, owner_login, target, release_sha, snapshot)
        REFERENCES runner_grants (org_id, user_id, nonce, github_id, owner_login, target, release_sha, snapshot)
);

ALTER TABLE runner_grants ENABLE ROW LEVEL SECURITY;
ALTER TABLE runner_grants FORCE ROW LEVEL SECURITY;
ALTER TABLE runner_bindings ENABLE ROW LEVEL SECURITY;
ALTER TABLE runner_bindings FORCE ROW LEVEL SECURITY;
CREATE POLICY runner_grants_read ON runner_grants FOR SELECT
    USING (org_id = aura_current_org() AND user_id = aura_current_user());
CREATE POLICY runner_bindings_read ON runner_bindings FOR SELECT
    USING (org_id = aura_current_org() AND user_id = aura_current_user());
CREATE POLICY runner_bindings_add ON runner_bindings FOR INSERT
    WITH CHECK (org_id = aura_current_org() AND user_id = aura_current_user()
        AND EXISTS (SELECT 1 FROM runner_grants g WHERE g.nonce = runner_bindings.nonce AND g.enabled));

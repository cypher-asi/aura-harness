-- No reusable capacity. Only a verified prepare inserts a permanent assignment.
-- An operator may disable it; the key stays occupied even after revocation.
CREATE TABLE automatic_runners (
    nonce text PRIMARY KEY CHECK (nonce ~ '^[0-9a-f]{8}$'),
    org_id uuid NOT NULL,
    user_id uuid NOT NULL,
    github_id bigint NOT NULL CHECK (github_id > 0),
    owner_login text NOT NULL CHECK (owner_login ~ '^[a-z0-9-]{1,39}$'),
    target text NOT NULL CHECK (char_length(target) BETWEEN 1 AND 200),
    release_sha text NOT NULL CHECK (release_sha ~ '^[0-9a-f]{64}$'),
    snapshot text NOT NULL CHECK (btrim(snapshot) <> ''),
    repo_id bigint NOT NULL CHECK (repo_id > 0),
    repo_name text NOT NULL CHECK (split_part(repo_name, '/', 1) = owner_login),
    enabled boolean NOT NULL DEFAULT true,
    bound_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (org_id, user_id, repo_id, target),
    FOREIGN KEY (org_id, user_id) REFERENCES org_members (org_id, user_id)
);
ALTER TABLE automatic_runners ENABLE ROW LEVEL SECURITY;
ALTER TABLE automatic_runners FORCE ROW LEVEL SECURITY;
CREATE POLICY automatic_read ON automatic_runners FOR SELECT
    USING (org_id = aura_current_org() AND user_id = aura_current_user());
CREATE POLICY automatic_add ON automatic_runners FOR INSERT
    WITH CHECK (org_id = aura_current_org() AND user_id = aura_current_user()
        AND NOT EXISTS (SELECT 1 FROM runner_grants g WHERE g.org_id = aura_current_org()
                        AND g.user_id = aura_current_user()));

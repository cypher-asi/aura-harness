-- Tenancy: organizations, users and who belongs to which, with row-level
-- security as the backstop to the app's own scoping
-- (docs/postgres-migration.md, section 2.5).
--
-- Every policy calls aura_current_org() / aura_current_user(). Today they
-- read the per-transaction settings TenantTx sets; when per-org roles
-- arrive, one migration rewrites them to read current_user, and nothing
-- else changes.

CREATE FUNCTION aura_current_org() RETURNS uuid
    LANGUAGE sql STABLE
    AS $$ SELECT nullif(current_setting('app.org_id', true), '')::uuid $$;

CREATE FUNCTION aura_current_user() RETURNS uuid
    LANGUAGE sql STABLE
    AS $$ SELECT nullif(current_setting('app.user_id', true), '')::uuid $$;

-- The zOS user a first sign-in looks itself up by, before it has a tenant.
CREATE FUNCTION aura_signing_in() RETURNS text
    LANGUAGE sql STABLE
    AS $$ SELECT nullif(current_setting('app.zos_user_id', true), '') $$;

CREATE TABLE orgs (
    org_id     uuid        PRIMARY KEY,
    name       text        NOT NULL,
    personal   boolean     NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE users (
    user_id     uuid        PRIMARY KEY,
    zos_user_id text        NOT NULL UNIQUE,
    created_at  timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE org_members (
    org_id     uuid        NOT NULL REFERENCES orgs (org_id) ON DELETE CASCADE,
    user_id    uuid        NOT NULL REFERENCES users (user_id) ON DELETE CASCADE,
    role       text        NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (org_id, user_id)
);

CREATE INDEX org_members_by_user ON org_members (user_id, org_id);

ALTER TABLE orgs ENABLE ROW LEVEL SECURITY;
ALTER TABLE orgs FORCE ROW LEVEL SECURITY;
ALTER TABLE users ENABLE ROW LEVEL SECURITY;
ALTER TABLE users FORCE ROW LEVEL SECURITY;
ALTER TABLE org_members ENABLE ROW LEVEL SECURITY;
ALTER TABLE org_members FORCE ROW LEVEL SECURITY;

-- An org is visible in its own transactions.
CREATE POLICY orgs_tenant ON orgs
    USING (org_id = aura_current_org())
    WITH CHECK (org_id = aura_current_org());

-- A user sees themselves, and is found by zOS id while signing in.
CREATE POLICY users_self ON users
    USING (user_id = aura_current_user() OR zos_user_id = aura_signing_in())
    WITH CHECK (user_id = aura_current_user());

-- Members of the current org; and a user's own memberships, so a sign-in
-- finds its personal org.
CREATE POLICY org_members_tenant ON org_members
    USING (org_id = aura_current_org() OR user_id = aura_current_user())
    WITH CHECK (org_id = aura_current_org());

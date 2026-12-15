-- Keyed rows: the small, mutable stores of section 1 (the registry, an
-- agent's settings, placements...), one shape for all of them
-- (docs/postgres-migration.md, section 8, phase 5).
--
-- `kind` names the store's table of section 2.2 (aura-db's `Table`);
-- `row_key` is the row's natural key there. Bodies arrive sealed by the
-- harness, and `digest` is a keyed hash of the plain body, so a copy can
-- find what changed without opening anything and the clear column says
-- nothing about the content.
--
-- `writer_id` is the data directory that copied the row (its
-- `.aura-db-writer`): until the per-org data key exists, a row opens
-- only on the device that sealed it, so each data directory keeps its
-- own copy, and no copy deletes another's rows.

CREATE TABLE keyed_rows (
    org_id     uuid        NOT NULL,
    user_id    uuid        NOT NULL,
    writer_id  uuid        NOT NULL,
    kind       smallint    NOT NULL CHECK (kind > 0),
    row_key    bytea       NOT NULL,
    digest     bytea       NOT NULL CHECK (octet_length(digest) = 32),
    body       bytea       NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (org_id, writer_id, kind, row_key)
) PARTITION BY HASH (org_id);

DO $$
DECLARE n int;
BEGIN
    FOR n IN 0..15 LOOP
        EXECUTE format('CREATE TABLE keyed_rows_p%s PARTITION OF keyed_rows '
                       'FOR VALUES WITH (MODULUS 16, REMAINDER %s)', lpad(n::text, 2, '0'), n);
    END LOOP;
END $$;

ALTER TABLE keyed_rows ENABLE ROW LEVEL SECURITY;
ALTER TABLE keyed_rows FORCE ROW LEVEL SECURITY;

CREATE POLICY keyed_rows_tenant ON keyed_rows
    USING (org_id = aura_current_org())
    WITH CHECK (org_id = aura_current_org());

-- Each partition gets the policy too, so one queried by name is no way
-- around it.
DO $$
DECLARE part text;
BEGIN
    FOR part IN SELECT format('keyed_rows_p%s', lpad(n::text, 2, '0')) FROM generate_series(0, 15) n
    LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', part);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', part);
        EXECUTE format('CREATE POLICY tenant ON %I USING (org_id = aura_current_org()) '
                       'WITH CHECK (org_id = aura_current_org())', part);
    END LOOP;
END $$;

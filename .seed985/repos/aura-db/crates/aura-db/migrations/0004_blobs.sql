-- Blobs: large values of the stores, content-addressed and deduped, in
-- chunks of up to 8 MB (docs/postgres-migration.md, section 2.4, D8).
--
-- `hash` names the whole value: a keyed hash the harness makes from the
-- value's length and its chunks' digests, so it says nothing without the
-- store key. `chunk` is the chunk's index from 0, `digest` the keyed hash
-- of its plain bytes, and `body` the chunk compressed with zstd, then
-- sealed. A row of `keyed_rows` names its blob by `hash`; values over
-- 50 MB stay files, and their row keeps only the hash and the path.
--
-- `kind` is the table of the rows that reference the blob (aura-db's
-- `Table`), so each store prunes only its own blobs; `writer_id` is the
-- copying data directory, as in `keyed_rows`: until the per-org data key
-- exists, a chunk opens only on the device that sealed it.

CREATE TABLE blobs (
    org_id     uuid        NOT NULL,
    user_id    uuid        NOT NULL,
    writer_id  uuid        NOT NULL,
    kind       smallint    NOT NULL CHECK (kind > 0),
    hash       bytea       NOT NULL CHECK (octet_length(hash) = 32),
    chunk      integer     NOT NULL CHECK (chunk >= 0),
    digest     bytea       NOT NULL CHECK (octet_length(digest) = 32),
    body       bytea       NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (org_id, writer_id, kind, hash, chunk)
) PARTITION BY HASH (org_id);

DO $$
DECLARE n int;
BEGIN
    FOR n IN 0..15 LOOP
        EXECUTE format('CREATE TABLE blobs_p%s PARTITION OF blobs '
                       'FOR VALUES WITH (MODULUS 16, REMAINDER %s)', lpad(n::text, 2, '0'), n);
    END LOOP;
END $$;

ALTER TABLE blobs ENABLE ROW LEVEL SECURITY;
ALTER TABLE blobs FORCE ROW LEVEL SECURITY;

CREATE POLICY blobs_tenant ON blobs
    USING (org_id = aura_current_org())
    WITH CHECK (org_id = aura_current_org());

-- Each partition gets the policy too, so one queried by name is no way
-- around it.
DO $$
DECLARE part text;
BEGIN
    FOR part IN SELECT format('blobs_p%s', lpad(n::text, 2, '0')) FROM generate_series(0, 15) n
    LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', part);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', part);
        EXECUTE format('CREATE POLICY tenant ON %I USING (org_id = aura_current_org()) '
                       'WITH CHECK (org_id = aura_current_org())', part);
    END LOOP;
END $$;

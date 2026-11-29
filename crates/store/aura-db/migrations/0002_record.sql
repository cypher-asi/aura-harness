-- The kernel record: each agent's append-only log, and its head
-- (docs/postgres-migration.md, section 3.1).
--
-- Bodies arrive already sealed by the harness; this schema keeps the
-- invariants: one transaction per append, seqs that run on from the
-- head with no gap or duplicate, a hash chain, and one writer at a time
-- through the head's lease.

CREATE TABLE agent_heads (
    org_id      uuid        NOT NULL REFERENCES orgs (org_id),
    user_id     uuid        NOT NULL,
    agent_id    bytea       NOT NULL CHECK (octet_length(agent_id) = 32),
    head_seq    bigint      NOT NULL DEFAULT 0 CHECK (head_seq >= 0),
    head_hash   bytea,
    writer_id   uuid,
    lease_until timestamptz,
    updated_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (org_id, agent_id)
);

CREATE TABLE record_entries (
    org_id       uuid        NOT NULL,
    user_id      uuid        NOT NULL,
    agent_id     bytea       NOT NULL,
    seq          bigint      NOT NULL CHECK (seq >= 1),
    tx_hash      bytea       NOT NULL,
    prev_hash    bytea,
    kind         smallint    NOT NULL,
    body         bytea       NOT NULL,
    committed_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (org_id, agent_id, seq)
) PARTITION BY HASH (org_id);

CREATE TABLE record_entries_p00 PARTITION OF record_entries FOR VALUES WITH (MODULUS 16, REMAINDER 0);
CREATE TABLE record_entries_p01 PARTITION OF record_entries FOR VALUES WITH (MODULUS 16, REMAINDER 1);
CREATE TABLE record_entries_p02 PARTITION OF record_entries FOR VALUES WITH (MODULUS 16, REMAINDER 2);
CREATE TABLE record_entries_p03 PARTITION OF record_entries FOR VALUES WITH (MODULUS 16, REMAINDER 3);
CREATE TABLE record_entries_p04 PARTITION OF record_entries FOR VALUES WITH (MODULUS 16, REMAINDER 4);
CREATE TABLE record_entries_p05 PARTITION OF record_entries FOR VALUES WITH (MODULUS 16, REMAINDER 5);
CREATE TABLE record_entries_p06 PARTITION OF record_entries FOR VALUES WITH (MODULUS 16, REMAINDER 6);
CREATE TABLE record_entries_p07 PARTITION OF record_entries FOR VALUES WITH (MODULUS 16, REMAINDER 7);
CREATE TABLE record_entries_p08 PARTITION OF record_entries FOR VALUES WITH (MODULUS 16, REMAINDER 8);
CREATE TABLE record_entries_p09 PARTITION OF record_entries FOR VALUES WITH (MODULUS 16, REMAINDER 9);
CREATE TABLE record_entries_p10 PARTITION OF record_entries FOR VALUES WITH (MODULUS 16, REMAINDER 10);
CREATE TABLE record_entries_p11 PARTITION OF record_entries FOR VALUES WITH (MODULUS 16, REMAINDER 11);
CREATE TABLE record_entries_p12 PARTITION OF record_entries FOR VALUES WITH (MODULUS 16, REMAINDER 12);
CREATE TABLE record_entries_p13 PARTITION OF record_entries FOR VALUES WITH (MODULUS 16, REMAINDER 13);
CREATE TABLE record_entries_p14 PARTITION OF record_entries FOR VALUES WITH (MODULUS 16, REMAINDER 14);
CREATE TABLE record_entries_p15 PARTITION OF record_entries FOR VALUES WITH (MODULUS 16, REMAINDER 15);

ALTER TABLE agent_heads ENABLE ROW LEVEL SECURITY;
ALTER TABLE agent_heads FORCE ROW LEVEL SECURITY;
ALTER TABLE record_entries ENABLE ROW LEVEL SECURITY;
ALTER TABLE record_entries FORCE ROW LEVEL SECURITY;

CREATE POLICY agent_heads_tenant ON agent_heads
    USING (org_id = aura_current_org())
    WITH CHECK (org_id = aura_current_org());

CREATE POLICY record_entries_tenant ON record_entries
    USING (org_id = aura_current_org())
    WITH CHECK (org_id = aura_current_org());

-- The parent's policy binds queries through it; each partition gets its
-- own too, so one queried by name is no way around it.
DO $$
DECLARE part text;
BEGIN
    FOR part IN SELECT format('record_entries_p%s', lpad(n::text, 2, '0')) FROM generate_series(0, 15) n LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', part);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', part);
        EXECUTE format('CREATE POLICY tenant ON %I USING (org_id = aura_current_org()) '
                       'WITH CHECK (org_id = aura_current_org())', part);
    END LOOP;
END $$;

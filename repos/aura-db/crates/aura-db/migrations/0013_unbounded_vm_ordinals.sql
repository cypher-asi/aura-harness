-- A user has as many cloud VMs as they launch: no fixed number of slots.
-- 0011 and 0012 bounded a machine's ordinal to 0..63, a ceiling of 64
-- machines per user; only the smallint type bounds it now. Which ordinals
-- a user may take is no longer granted: vm_slot_grants stays as spend
-- authority (any row lets an account launch), never as a count.
--
-- The inline column checks Postgres named <table>_ordinal_check are
-- replaced under the same names. A wrong name fails the migration rather
-- than leaving the old bound in place.
ALTER TABLE account_vms
    DROP CONSTRAINT account_vms_ordinal_check,
    ADD CONSTRAINT account_vms_ordinal_check CHECK (ordinal >= 0);

ALTER TABLE vm_launches
    DROP CONSTRAINT vm_launches_ordinal_check,
    ADD CONSTRAINT vm_launches_ordinal_check CHECK (ordinal >= 0);

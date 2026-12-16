-- Inherit the reservation's RLS and lifetime. No bearer or node secrets.
ALTER TABLE account_vms ADD COLUMN recovery_assignment text
    CHECK (octet_length(recovery_assignment) BETWEEN 1 AND 16384);

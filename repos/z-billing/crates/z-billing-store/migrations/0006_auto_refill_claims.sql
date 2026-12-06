-- Auto-refill claims (z-billing-store `Store::claim_auto_refill`): a refill
-- is claimed under the account's row lock before the card is charged, so
-- several instances charge it once. `auto_refill_seq` numbers the
-- account's refills and makes the Stripe idempotency key; it moves on
-- when a refill is paid or declined, and stays when the outcome is
-- unknown, so the retry reuses the key. `auto_refill_claimed_at` is when
-- the current claim was made (NULL: none); a claim older than the claim
-- TTL can be taken again. `auto_refill_amount_cents` is the amount the
-- current number was first claimed for, so a retry asks Stripe for the
-- same amount.

ALTER TABLE accounts
    ADD COLUMN auto_refill_seq BIGINT NOT NULL DEFAULT 0,
    ADD COLUMN auto_refill_claimed_at TIMESTAMPTZ,
    ADD COLUMN auto_refill_amount_cents BIGINT;

-- Webhooks are claimed before they're handled and completed after
-- (z-billing-store `Store::claim_webhook_event`). A row without
-- `completed_at` is a claim in progress; one older than the claim TTL is
-- taken to belong to a handler that crashed and can be claimed again.
-- `processed_at` is when the current claim was made.

ALTER TABLE processed_webhooks ADD COLUMN completed_at TIMESTAMPTZ;

-- Every row written before claims existed was recorded after its handler
-- succeeded.
UPDATE processed_webhooks SET completed_at = processed_at WHERE completed_at IS NULL;

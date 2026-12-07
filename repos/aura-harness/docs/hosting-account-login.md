# Connecting hosting accounts to Aura

A hosting connection authorizes Aura to act on an external account. It is not a way to sign in to Aura, and a successful identity check is not proof that a credential can deploy. This note distinguishes public provider contracts from implementation recommendations; no application registration or live credential exchange was performed for this review.

## What Aura supports today

The [hosting adapter](../crates/engine/aura-engine-integrations/src/builtin/hosting/mod.rs) uses API-key authentication for `render-hosting` (`RENDER_API_KEY`) and `vercel` (`VERCEL_TOKEN`, with a required `team_id`). There is no Heroku variant. Both run on the hub; their health check lists targets without creating a deployment. The [integration guide](integrations.md#credentials) describes vault storage and environment fallback. Declaring an OAuth URL in a manifest is not a callback, token exchange, or refresh implementation.

## Implementation recommendations

1. Keep the existing key connections available. Label an identity-only grant **Sign in**, and a grant that can list projects **Connect hosting account**. Enable **Deploy** separately; a successful read does not prove write access.
2. Implement each provider's documented grant separately. Keep any confidential client secret on an operator-controlled backend, not in a distributed desktop binary. Bind each pending authorization to the initiating Aura user, provider and redirect; expire it, consume it once and reject mismatched or replayed callbacks. Do not copy tokens from a provider CLI's private storage.
3. Keep provider credentials on the hub side of the existing tool boundary. Vault tokens, avoid logging callback queries, and store the provider account/team or installation ID with the grant. On disconnect, distinguish removing Aura’s copy from revoking the grant at the provider.
4. Test with fixtures for consent denial, wrong account/team, expired or revoked grants and insufficient permission. Make connection tests read-only; never trigger a production deployment to discover whether a token can write.

## Provider contracts

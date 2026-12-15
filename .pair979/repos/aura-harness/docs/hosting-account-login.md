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

**Verification status:** The documentation fetch did not run in this review. The links below point to official provider references; the grant and scope details are provisional, not verified against the current pages.

### Heroku: delegated Platform API access

[Heroku OAuth](https://devcenter.heroku.com/articles/oauth) describes a registered client's authorization-code flow: redirect to `https://id.heroku.com/oauth/authorize`, then exchange the returned code at `https://id.heroku.com/oauth/token`. A refresh token renews access without another interactive login. Request `read` to list apps (`GET /apps` in the [Platform API](https://devcenter.heroku.com/articles/platform-api-reference)); `identity` identifies the account but does not authorize that list. `read` is not limited to one app. Do not request `write` or `global` for discovery, or treat a successful list as deployment consent.

### Render: dashboard-issued API key

The [Render API guide](https://render.com/docs/api) describes creating a key in account settings and using it as a bearer token. For this path there is no OAuth code exchange, refresh grant, or requested `scope` string. The key acts with the user's permissions; using it only to [list services](https://api-docs.render.com/reference/list-services) does not make the key read-only. This review did not establish whether Render offers a separate delegated grant suitable for a third-party hosting client.

### Vercel: identity, personal token, or installation

[Sign in with Vercel](https://vercel.com/docs/sign-in-with-vercel) and a [Vercel integration](https://vercel.com/docs/integrations) solve different problems. Identity scopes such as `openid`, `email`, and `profile` describe the signed-in user; an ID token is not a deployment credential. For delegated hosting access, the integration installation flow exchanges the installation code at `https://api.vercel.com/v2/oauth/access_token`. Access depends on the integration's resource permissions and the projects included in the installation. Use project read access for discovery; evaluate deployment permissions separately for the intended operation.

The existing adapter instead uses a [user-created access token](https://vercel.com/account/tokens) and a team ID with the [REST API](https://vercel.com/docs/rest-api). `teamId` selects a team; it does not grant access to one.

## Decisions

Keep Render's key path and Vercel's team-scoped token path available. For delegated discovery, evaluate Heroku `read` and Vercel installation project-read access first. Before implementing either flow, recheck provider registration requirements, exact permissions, and token renewal and revocation in the linked docs. Do not advertise delegated Render access until its contract is verified.

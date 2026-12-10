### aura-api readiness checks the gateway's sign-in route

`GET /health/ready` now asks the gateway's `GET /v1/auth/me` without a token instead of its `/health`, so a gateway that can't check sign-ins shows as unavailable instead of hiding behind a healthy `/health`.

##### Fixed

- `/health/ready` reported `"gateway": "ok"` while every signed-in request answered 503 `AUTH_UNAVAILABLE`, because the default gateway (`https://aura-router.onrender.com`) answers `/health` but 404 on `/v1/auth/me`. Readiness now needs that route to refuse a request without a token with 401 (or 403); a 404 or any other answer is `"gateway": "unavailable"` and a 503.

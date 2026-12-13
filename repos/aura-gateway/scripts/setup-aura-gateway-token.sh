#!/usr/bin/env bash
# Checks aura-gateway's own zauth login for zpay and prints the gateway's
# Vercel settings. Ported from cypher-asi/zauth's script of the same name
# (runbook there: docs/integration/service-token-setup.md); the gateway's
# side is in README.md, "Billing with the gateway's zauth token".
#
# What it does, safe to re-run:
#   1. Reads aura-gateway's credential from $CREDENTIAL. Production's
#      identity exists already: run this where its credential file is.
#      Only with CREATE_IDENTITY=1 does a missing file make a NEW identity,
#      which zauth's SERVICE_CLIENTS and zpay's settings must then name.
#   2. Asks zauth for a `zpay` token; while zauth refuses (not registered),
#      prints the SERVICE_CLIENTS value for zauth's Vercel project and waits.
#   3. Shows the token's claims and asks zpay whether it lets the gateway in.
#   4. Prints the Vercel commands that set the gateway's three settings.
# It never prints the token or the machine key.
#
# Needs: git, cargo, curl, jq, base64. zauth's `zid-client` is built from a
# zauth checkout: ZAUTH_REPO, else a clone of the public repo in the cache.
#
# Usage: ./scripts/setup-aura-gateway-token.sh
#   CREDENTIAL=/path/file   the credential (default ~/aura-gateway.credential)
#   ZAUTH_URL, ZPAY_URL     default https://zauth.zero.tech, https://zpay.zero.tech
#   ZPAY_ISSUER             the `iss` zpay expects (default ZAUTH_URL)
#   ZAUTH_REPO=/path        a zauth checkout to run zid-client from
#   EXPECTED_IDENTITY=uuid  the identity zpay lets in (default production's)
#   CREATE_IDENTITY=1       create an identity when $CREDENTIAL is missing

set -euo pipefail

ZAUTH_URL="${ZAUTH_URL:-https://zauth.zero.tech}"
ZPAY_URL="${ZPAY_URL:-https://zpay.zero.tech}"
ZPAY_ISSUER="${ZPAY_ISSUER:-$ZAUTH_URL}"
CREDENTIAL="${CREDENTIAL:-$HOME/aura-gateway.credential}"
EXPECTED_IDENTITY="${EXPECTED_IDENTITY:-c6f4fde9-84f5-43c0-8080-d3ea50806d9c}"
AUDIENCE="zpay"
ZAUTH_GIT="https://github.com/cypher-asi/zauth.git"

die() {
    echo "ERROR: $*" >&2
    exit 1
}

# Sets ZAUTH_REPO to a zauth checkout, cloning or updating the cached one.
ensure_zauth_checkout() {
    [ -z "${ZAUTH_READY:-}" ] || return 0
    ZAUTH_READY=1
    if [ -n "${ZAUTH_REPO:-}" ]; then
        [ -f "$ZAUTH_REPO/Cargo.toml" ] || die "ZAUTH_REPO=$ZAUTH_REPO is not a zauth checkout"
        return
    fi
    ZAUTH_REPO="${XDG_CACHE_HOME:-$HOME/.cache}/aura-gateway/zauth"
    if [ -d "$ZAUTH_REPO/.git" ]; then
        git -C "$ZAUTH_REPO" pull -q --ff-only || echo "Could not update $ZAUTH_REPO; using it as it is."
    else
        echo "Cloning zauth into $ZAUTH_REPO..."
        mkdir -p "$(dirname "$ZAUTH_REPO")"
        git clone -q --depth 1 "$ZAUTH_GIT" "$ZAUTH_REPO"
    fi
}

zid_client() {
    cargo run -q --manifest-path "$ZAUTH_REPO/Cargo.toml" -p zid-client -- \
        --server "$ZAUTH_URL" "$@"
}

identity_id() {
    sed -n 's/^ZAUTH_IDENTITY_ID=//p' "$CREDENTIAL"
}

# Step 1: the credential file.
ensure_credential() {
    if [ -e "$CREDENTIAL" ]; then
        echo "Using the credential $CREDENTIAL"
        return
    fi
    if [ "${CREATE_IDENTITY:-}" != 1 ]; then
        die "no credential at $CREDENTIAL. Production's identity ($EXPECTED_IDENTITY) exists;
run this where its credential file is, or point CREDENTIAL at it. CREATE_IDENTITY=1
creates a new identity instead, which zauth and zpay must then be told about."
    fi
    ensure_zauth_checkout
    echo "Creating a new aura-gateway identity on $ZAUTH_URL (first build takes a few minutes)..."
    zid_client create-service-identity --name aura-gateway \
        --audience "$AUDIENCE" --out "$CREDENTIAL" >/dev/null
    echo "Secret written to $CREDENTIAL (mode 0600)."
}

check_identity() {
    local id
    id="$(identity_id)"
    [ -n "$id" ] || die "$CREDENTIAL has no ZAUTH_IDENTITY_ID line"
    echo "aura-gateway's identity: $id"
    [ "$id" = "$EXPECTED_IDENTITY" ] ||
        echo "  Note: zpay lets in $EXPECTED_IDENTITY, not this one; zpay's settings must name it."
}

# Prints the access token on success. On failure prints nothing and returns
# 2 for "zauth refuses: not registered yet" (403), 1 for anything else.
fetch_token() {
    local out err
    err="$(mktemp)"
    if out="$(zid_client service-token --audience "$AUDIENCE" \
        --credential-file "$CREDENTIAL" 2>"$err")"; then
        rm -f "$err"
        jq -r '.access_token' <<<"$out"
        return 0
    fi
    if grep -q '403' "$err"; then
        rm -f "$err"
        return 2
    fi
    cat "$err" >&2
    rm -f "$err"
    return 1
}

print_zauth_step() {
    local entry
    entry="$(jq -cn --arg id "$(identity_id)" --arg aud "$AUDIENCE" \
        '[{client_id: "aura-gateway", identity_id: $id, audience: $aud}]')"
    cat <<EOF

zauth does not issue this identity $AUDIENCE tokens yet. In Vercel: zauth
project > Settings > Environment Variables, Production. Add (or, if it
exists, add this object to its list):

  Name:  SERVICE_CLIENTS
  Value: $entry

Then Deployments > latest production deployment > Redeploy.
EOF
}

# Step 2: wait until zauth issues the token. Sets TOKEN.
wait_for_token() {
    local status=0
    TOKEN="$(fetch_token)" || status=$?
    while [ "$status" -ne 0 ]; do
        [ "$status" -eq 2 ] || die "could not get a token from $ZAUTH_URL (see above)"
        print_zauth_step
        [ -t 0 ] || die "zauth does not know aura-gateway yet; re-run this after the redeploy"
        read -r -p $'\nPress Enter once the redeploy is live (Ctrl-C to stop) '
        status=0
        TOKEN="$(fetch_token)" || status=$?
        [ "$status" -ne 2 ] || echo "zauth still refuses aura-gateway (403)."
    done
    echo "zauth issues aura-gateway a $AUDIENCE token."
}

jwt_claims() {
    local payload
    payload="$(cut -d. -f2 <<<"$1" | tr '_-' '/+')"
    while [ $((${#payload} % 4)) -ne 0 ]; do payload="$payload="; done
    base64 -d <<<"$payload"
}

# The status zpay answers; the token goes in on stdin, never in argv.
http_status() {
    printf 'Authorization: Bearer %s\n' "$TOKEN" |
        curl -s -o /dev/null -m 15 -w '%{http_code}' -H @- "$@"
}

# Step 3: what the token says, and what zpay thinks of it. Sets
# ZPAY_TOKEN_OK, ZPAY_ALLOWED and ISSUER.
check_token() {
    local claims session usage
    claims="$(jwt_claims "$TOKEN")"
    ISSUER="$(jq -r '.iss' <<<"$claims")"
    echo
    jq -r '"Token: aud \(.aud | join(",")), iss \(.iss), sub \(.sub), lifetime \(.exp - .iat) s"' <<<"$claims"
    [ "$ISSUER" = "$ZPAY_ISSUER" ] ||
        echo "  Note: zpay expects iss $ZPAY_ISSUER; zpay must set auth_issuer to $ISSUER."

    session="$(http_status "$ZPAY_URL/operator/api/session")"
    case "$session" in
    403) ZPAY_TOKEN_OK=yes && echo "zpay accepts the token (issuer and audience match)." ;;
    401) ZPAY_TOKEN_OK=no && echo "zpay refuses the token: it does not accept audience $AUDIENCE yet, or expects another issuer." ;;
    *) ZPAY_TOKEN_OK=no && echo "zpay answered $session to the token check; try again later." ;;
    esac

    # The body is empty on purpose: zpay checks the caller before the body,
    # so 400/415/422 means "let in" and nothing is read or charged.
    usage="$(http_status -X POST -H 'content-type: application/json' -d '{}' \
        "$ZPAY_URL/v1/usage/check")"
    case "$usage" in
    400 | 415 | 422) ZPAY_ALLOWED=yes && echo "zpay lets aura-gateway call its usage endpoints." ;;
    401 | 403) ZPAY_ALLOWED=no && echo "zpay does not let this identity call its usage endpoints ($usage)." ;;
    *) ZPAY_ALLOWED=no && echo "zpay answered $usage to the usage check; try again later." ;;
    esac
}

print_zpay_step() {
    echo
    if [ "$ZPAY_TOKEN_OK" = yes ] && [ "$ZPAY_ALLOWED" = yes ]; then
        echo "zauth and zpay are ready for aura-gateway."
        return
    fi
    echo "Left for a #zpay agent (one PR in zpay's settings):"
    [ "$ZPAY_TOKEN_OK" = yes ] || echo "  - PRODUCTION.auth_audience = \"$AUDIENCE\""
    [ "$ISSUER" = "$ZPAY_ISSUER" ] || echo "  - PRODUCTION.auth_issuer = Some(\"$ISSUER\")"
    [ "$ZPAY_ALLOWED" = yes ] || echo "  - AURA_GATEWAY.identity_id = $(identity_id)"
    echo "Re-run this script after zpay deploys to confirm."
}

# Step 4: the gateway's Vercel settings. Never ZAUTH_AUDIENCE: in the
# gateway it is the audience of users' tokens.
print_gateway_step() {
    cat <<EOF

aura-gateway's Vercel project (Production, and Preview if it bills), from a
checkout linked to it (\`vercel link\` in repos/aura-gateway):

  sed -n 's/^ZAUTH_IDENTITY_ID=//p' "$CREDENTIAL" | tr -d '\n' | vercel env add ZAUTH_IDENTITY_ID production
  sed -n 's/^ZAUTH_MACHINE_ID=//p' "$CREDENTIAL" | tr -d '\n' | vercel env add ZAUTH_MACHINE_ID production
  sed -n 's/^ZAUTH_MACHINE_KEY=//p' "$CREDENTIAL" | tr -d '\n' | vercel env add ZAUTH_MACHINE_KEY production --sensitive

ZAUTH_URL and ZPAY_URL default to $ZAUTH_URL and $ZPAY_URL; set them only
for other deployments. Do not set ZAUTH_AUDIENCE=zpay on the gateway.
Then redeploy the gateway. Keep $CREDENTIAL somewhere safe (a password
manager) or delete it once the settings are in.
EOF
}

main() {
    local tool
    for tool in git cargo curl jq base64; do
        command -v "$tool" >/dev/null || die "$tool is required"
    done
    ensure_credential
    check_identity
    ensure_zauth_checkout
    wait_for_token
    check_token
    print_zpay_step
    print_gateway_step
}

main "$@"

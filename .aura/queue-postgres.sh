#!/usr/bin/env bash
# queue-postgres.sh: a throwaway Postgres for one queue check, sourced by
# .aura/queue-check.sh before it runs tests that use a live Postgres
# (aura-db and its harness users).
#
# `queue_postgres_start` starts `postgres:17` (AURA_QUEUE_PG_IMAGE) in a
# container of its own, with Docker or podman (AURA_QUEUE_CONTAINER names
# one, `none` turns it off), and exports:
#
#   AURA_DB_TEST_URL        the database `aura_test` as the role `aura_test`:
#                           LOGIN, CREATEROLE, NOSUPERUSER, NOCREATEDB,
#                           NOBYPASSRLS. It owns the database, so it makes
#                           each test's schema, and makes the test's own
#                           ordinary roles (Postgres 16+ lets a CREATEROLE
#                           role make none above itself: no superuser, no
#                           BYPASSRLS), whom row-level security applies to
#   AURA_DB_TEST_ADMIN_URL  the same database as the superuser, for setup
#
# Each check gets its own container, endpoint and database, so checks running
# at once (a batch, another queue) never share one. It is removed when the
# check's shell exits; one a killed check left is removed by the next
# check on the same host, once the shell that started it is gone.
#
# On Linux Postgres has no network: the tests reach it through a Unix
# socket in a private directory mounted into its container. Elsewhere,
# or when the engine rejects the mount, it publishes a loopback port.
#
# Without a container engine, when Postgres doesn't come up, or when its
# published port doesn't answer from this host (where the tests connect
# from: a VPN or firewall that drops the host's traffic to the engine's
# network lets the proxy take the connection and never answer, so each
# test would wait out its pool's 30 seconds and fail), the live tests
# skip: both URLs and DATABASE_URL are unset, so they never reach
# another database. Either way a `queue-check: note:` line says which
# (ran, or skipped and why); the queue adds it to the entry's result and
# its PR's status. A check never fails for a missing database.

PG_LABEL=aura.queue-check
PG_IMAGE=${AURA_QUEUE_PG_IMAGE:-postgres:17}
# Seconds Postgres may take to come up (the first run pulls the image).
PG_UP_SECS=${AURA_QUEUE_PG_UP_SECS:-180}
# Seconds a published port may take, once up, to answer from this host.
PG_HOST_SECS=${AURA_QUEUE_PG_HOST_SECS:-15}
pg_engine=''
pg_name=''
pg_dir=''

# `$@` under a limit of `$1` seconds, where `timeout` exists.
pg_limited() {
    local secs=$1
    shift
    if command -v timeout >/dev/null 2>&1; then
        timeout "$secs" "$@"
    else
        "$@"
    fi
}

# The container engine to use, on stdout; fails when none answers.
pg_find_engine() {
    local engine=${AURA_QUEUE_CONTAINER:-}
    if [[ -z "$engine" ]]; then
        for engine in docker podman ''; do
            [[ -n "$engine" ]] && command -v "$engine" >/dev/null 2>&1 && break
        done
    fi
    [[ -n "$engine" && "$engine" != none ]] || return 1
    pg_limited 20 "$engine" info >/dev/null 2>&1 || return 1
    printf '%s\n' "$engine"
}

# Remove the containers of checks on this host whose shell is gone.
pg_sweep() {
    local id pid host here
    here=$(hostname)
    for id in $("$pg_engine" ps -aq --filter "label=$PG_LABEL" 2>/dev/null); do
        read -r pid host < <("$pg_engine" inspect -f \
            "{{index .Config.Labels \"$PG_LABEL.pid\"}} {{index .Config.Labels \"$PG_LABEL.host\"}}" \
            "$id" 2>/dev/null) || continue
        [[ "$host" == "$here" && -n "$pid" ]] || continue
        kill -0 "$pid" 2>/dev/null && continue
        "$pg_engine" rm -fv "$id" >/dev/null 2>&1 || true
    done
}

# A random password: hex only, so it needs no quoting in a URL or SQL.
pg_secret() {
    od -An -N16 -tx1 /dev/urandom | tr -d ' \n'
}

# Skip the live tests, saying why in the queue's result.
pg_skip() {
    unset AURA_DB_TEST_URL AURA_DB_TEST_ADMIN_URL DATABASE_URL
    echo "queue-check: note: postgres: $1; the live database tests skipped"
}

# Start Postgres for this check and export its URLs, else skip.
queue_postgres_start() {
    if ! pg_engine=$(pg_find_engine); then
        pg_skip "no Docker or podman here"
        return 0
    fi
    pg_sweep
    pg_name="aura-queue-pg-$$-$RANDOM"
    local admin_pw app_pw
    admin_pw=$(pg_secret)
    app_pw=$(pg_secret)
    trap queue_postgres_stop EXIT
    local -a run=(pg_limited "$PG_UP_SECS" "$pg_engine" run -d --rm --name "$pg_name"
        --label "$PG_LABEL=1" --label "$PG_LABEL.pid=$$" --label "$PG_LABEL.host=$(hostname)"
        -e POSTGRES_USER=aura_admin -e POSTGRES_PASSWORD="$admin_pw")
    local endpoint port
    # The private parent restricts host access; the container's postgres UID
    # needs write access only to the mounted child.
    if [[ $(uname -s) == Linux ]] && pg_dir=$(mktemp -d /tmp/aura-pg.XXXXXXXX) &&
        mkdir -m 777 "$pg_dir/socket" &&
        "${run[@]}" --network none --mount "type=bind,src=$pg_dir/socket,dst=/queue-socket" \
            -e POSTGRES_INITDB_ARGS=--auth-local=scram-sha-256 "$PG_IMAGE" \
            -c unix_socket_directories=/var/run/postgresql,/queue-socket >/dev/null && pg_wait_up; then
        endpoint="localhost/aura_test?host=$pg_dir/socket"
    else
        if [[ -n "$pg_dir" ]]; then
            # A rejected mount can leave the container name in use.
            "$pg_engine" rm -fv "$pg_name" >/dev/null 2>&1 || true
        fi
        if ! "${run[@]}" -p 127.0.0.1::5432 "$PG_IMAGE" >/dev/null; then
            pg_skip "$PG_IMAGE didn't start with $pg_engine"
            return 0
        fi
        if ! pg_wait_up; then
            pg_skip "$PG_IMAGE didn't come up in ${PG_UP_SECS}s"
            return 0
        fi
        port=$("$pg_engine" port "$pg_name" 5432/tcp 2>/dev/null | head -n 1)
        port=${port##*:}
        if [[ ! "$port" =~ ^[0-9]+$ ]]; then
            pg_skip "its test role couldn't be set up"
            return 0
        fi
        if ! pg_wait_host "$port"; then
            pg_skip "$PG_IMAGE is up, but 127.0.0.1:$port doesn't answer from this host (a VPN or firewall dropping its traffic to $pg_engine's network?)"
            return 0
        fi
        endpoint="127.0.0.1:${port}/aura_test"
    fi
    if ! pg_create_role "$app_pw" "$admin_pw"; then
        pg_skip "its test role couldn't be set up"
        return 0
    fi
    unset DATABASE_URL
    export AURA_DB_TEST_URL="postgres://aura_test:${app_pw}@${endpoint}"
    export AURA_DB_TEST_ADMIN_URL="postgres://aura_admin:${admin_pw}@${endpoint}"
    echo "queue-check: postgres: $PG_IMAGE with $pg_engine on $endpoint as aura_test"
    # Said in the entry's result, and so in its PR's status: the live
    # tests ran, not skipped.
    echo "queue-check: note: postgres: the live database tests ran on $PG_IMAGE"
}

# Wait for the server proper: the image's first start runs a temporary
# one on its socket only, so a TCP answer means it is ready.
pg_wait_up() {
    local i
    for ((i = 0; i < PG_UP_SECS; i++)); do
        "$pg_engine" exec "$pg_name" pg_isready -q -h 127.0.0.1 -U aura_admin >/dev/null 2>&1 &&
            return 0
        sleep 1
    done
    return 1
}

# Wait for Postgres to answer on 127.0.0.1:`$1` from this host, as the
# tests reach it; `pg_wait_up` asked from inside the container.
pg_wait_host() {
    local end=$((SECONDS + PG_HOST_SECS))
    until pg_host_answers "$1"; do
        ((SECONDS < end)) || return 1
        sleep 1
    done
}

# Whether Postgres answers on 127.0.0.1:`$1`: an SSLRequest gets its one
# byte back (`S` or `N`). A connect alone tells nothing, as Docker's proxy
# takes it even when it can't reach the container. Bash's own /dev/tcp,
# so no client need be installed on the host.
pg_host_answers() {
    pg_limited 5 bash -c '
        exec 3<>"/dev/tcp/127.0.0.1/$1" || exit 1
        printf "\0\0\0\010\004\322\026\057" >&3
        IFS= read -r -t 2 -n 1 reply <&3 || exit 1
        [[ "$reply" == [SN] ]]' pg-host-probe "$1" 2>/dev/null
}

# Make the non-superuser role and its database, `$1` its password and `$2` the admin password.
pg_create_role() {
    "$pg_engine" exec -i -e PGPASSWORD="$2" "$pg_name" psql -q -v ON_ERROR_STOP=1 -U aura_admin -d postgres >/dev/null <<SQL
CREATE ROLE aura_test LOGIN PASSWORD '$1' CREATEROLE NOSUPERUSER NOCREATEDB NOBYPASSRLS;
CREATE DATABASE aura_test OWNER aura_test;
SQL
}

# Remove this check's Postgres, if it started one. `-v` takes its data
# volume too, which a forced rm leaves behind even under `--rm`.
queue_postgres_stop() {
    if [[ -n "$pg_name" && -n "$pg_engine" ]]; then
        "$pg_engine" rm -fv "$pg_name" >/dev/null 2>&1 || true
        pg_name=''
    fi
    if [[ -n "$pg_dir" ]]; then
        rm -rf -- "$pg_dir"
        pg_dir=''
    fi
}

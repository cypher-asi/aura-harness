#!/usr/bin/env bash
# Local provider fixtures and disposable Git remotes only. The default
# suite needs loopback and a temporary directory outside any Git checkout.
set -euo pipefail
cd "$(dirname "$0")/../repos"
export RUST_TEST_THREADS="${RUST_TEST_THREADS:-4}"

api_unit=()
api_it=(hub_tokens::orchestration:: launch_store::the_memory_store)
db_unit=()
app=()
queue=()
case "${1:-}" in
    --sandbox)
        echo 'Restricted suite. Skipping loopback tests and tests needing a clean temporary root.'
        # The merge tests create disposable worktrees under the user cache.
        test_cache=$(mktemp -d)
        trap 'rm -rf -- "$test_cache"' EXIT
        export XDG_CACHE_HOME="$test_cache"
        api_unit=(--skip github::http::tests::a_bad_code --skip github::http::tests::a_custom_role
                  --skip github::http::tests::a_mint --skip github::http::tests::an_installation
                  --skip github::http::tests::lists_are --skip github::http::tests::the_app
                  --skip fixed_grant_reuses_only_an_exact_ci_capture)
        db_unit=(--skip pool::tests::a_database_nobody_runs --skip pool::tests::a_server_that_never_answers)
        app=(--skip keyless_coordinator_reexchanges_short_tokens_on_recovery
             --skip a_folder_in_no_repo_has_only_its_folder --skip event_loop::tests::cloud_plan_tasks::)
        queue=(--skip push_auth::)
        ;;
    --postgres)
        : "${AURA_DB_TEST_URL:?Set AURA_DB_TEST_URL to a disposable test database}"
        api_it+=(launch_store::the_postgres_store)
        ;;
    '') ;;
    *) echo "Usage: $0 [--sandbox|--postgres]" >&2; exit 2 ;;
esac
if (( $# > 1 )); then echo 'Choose one test mode.' >&2; exit 2; fi
if [[ ${1:-} != --sandbox ]]; then
    api_it+=(cloud_hub::fleet:: github::managed_runner::agents::launches::)
    app+=(cloud::hub_e2e_tests::launch::)
fi

(
    cd aura-db
    cargo test --locked -p aura-db --lib -- "${db_unit[@]}"
    if [[ ${1:-} == --postgres ]]; then
        cargo test --locked -p aura-db --test it -- launches::
    fi
)
(
    cd aura-api
    cargo test --locked -p aura-launch -p aura-hub-client --lib
    cargo test --locked -p aura-launch --test it
    cargo test --locked -p aura-api --lib -- "${api_unit[@]}"
    cargo test --locked -p aura-api --test it -- "${api_it[@]}"
)
(
    cd aura-harness
    cargo test --locked -p aura-app -p aura-engine-cloud -p aura-exec-tools \
        -p aura-cli -p aura-core-auth --lib -- \
        event_loop::{channels,cloud,coordinator_view,factory,inbox,recover}:: \
        event_loop::tests::{always_on_coordinators,boot_records,cancelled_starts,channel_plan,cloud_} \
        event_loop::tests::{held_members,hub_switch_flips,inbox,local_fallback,managed_members} \
        event_loop::tests::{offline_cloud,plan_limited_starts,power_stop,recovery,startup_cloud,workflows} \
        event_loop::tests::{lost_reports,placement_overrides,selected_model_dispatch} \
        hub_client::tests:: hub_switch::tests:: hub_renew::tests:: \
        hub_serve::zid_door:: hub::tests::queue_runner:: hub::place::offline_tests:: \
        hub::tests::local_fallback:: hub_host:: \
        hub::tests::ship_home::an_agent_that_is_not_placed \
        queue_runner::boot:: hub::tests::node_log:: \
        boot::tests:: managed::launch:: managed::candidate:: managed::provision_tests::launch:: \
        managed::provision_tests::model:: \
        github::broker::tests:: repos::read_tests:: git_tool::tests::relay:: \
        only_an_explicit_orchestration_opt_in a_subject_must_name_an_account "${app[@]}"
    cargo test --locked -p aura-node --lib -- queue_managed::
    cargo test --locked -p aura-ui-terminal --lib -- app::host_tab:: renderer::boot:: app::host_chat::copy_tests::
    cargo test --locked -p aura-ui-widgets --lib -- components::boot::
    cargo test --locked -p aura-app --test it -- hub_serve::a_hub_with_no_ui
    cargo test --locked -p aura-exec-merge-queue --lib
    cargo test --locked -p aura-exec-merge-queue --test it -- "${queue[@]}"
)

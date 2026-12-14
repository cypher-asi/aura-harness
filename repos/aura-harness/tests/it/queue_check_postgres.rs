//! `.aura/queue-check.sh` with Postgres (`.aura/queue-postgres.sh`):
//! a test check that runs aura-db or a crate depending on it directly
//! gets a throwaway database named by `AURA_DB_TEST_URL`, as a
//! non-superuser role; any other check, and every build, starts none; and
//! without a container engine the live tests skip with a note, the check
//! passing. A stub `docker` on `PATH` records how it was called.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::queue_check::{make_executable, Repo};
use std::fs;

const STUB_DOCKER: &str = r#"#!/bin/sh
case " $* " in
  *" --mount "*) [ -z "$REJECT_MOUNT" ] || exit 1 ;;
esac
echo "$@" >> "$DOCKER_CALLS"
case "$1" in
  info) [ -z "$DOCKER_DOWN" ] || exit 1 ;;
  run) echo container-id ;;
  port) echo 127.0.0.1:55432 ;;
  exec) case " $* " in *" psql "*) cat > "$DOCKER_SQL" ;; esac ;;
esac
exit 0
"#;

/// A harness with `aura-db`, `aura-cli` (which uses it) and `ui` (which
/// doesn't), under the root package `aura`, which depends on both, and a
/// stub `docker`.
fn harness_with_db() -> Repo {
    let repo = Repo::new(true);
    for dir in [
        "crates/store/aura-db",
        "crates/surface/aura-cli",
        "crates/ui",
    ] {
        repo.write(&format!("{dir}/src/lib.rs"), "//\n");
        repo.write(&format!("{dir}/Cargo.toml"), "[lib]\ndoctest = false\n");
    }
    repo.write(
        "Cargo.toml",
        "[package]\nname = \"aura\"\n\n[lib]\ndoctest = false\n",
    );
    repo.commit("crates");
    repo.workspace(
        &[
            ("aura", ""),
            ("aura-db", "crates/store/aura-db"),
            ("aura-cli", "crates/surface/aura-cli"),
            ("ui", "crates/ui"),
        ],
        // `cargo tree -i aura-db --depth 1`: aura-db and its direct users.
        &[
            ("aura-db", "aura-cli"),
            ("aura-cli", "aura"),
            ("ui", "aura"),
        ],
    );
    // The stubs and what they record are no entry's files.
    let exclude = repo.path().join(".git/info/exclude");
    let mut excluded = fs::read_to_string(&exclude).unwrap_or_default();
    excluded.push_str(".stub-bin/\n.db-urls\n.docker-calls\n.docker-sql\n.cargo-calls\n");
    fs::write(&exclude, excluded).unwrap();
    let bin = repo.path().join(".stub-bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(bin.join("docker"), STUB_DOCKER).unwrap();
    make_executable(&bin.join("docker"));
    repo
}

/// What one check did: passed, cargo's calls, the database URLs each
/// cargo call saw (`AURA_DB_TEST_URL DATABASE_URL`), docker's calls and
/// the script's output.
struct Ran {
    ok: bool,
    cargo: Vec<String>,
    urls: Vec<String>,
    docker: Vec<String>,
    out: String,
}

fn run(repo: &Repo, check: &str, extra: &[(&str, &str)]) -> Ran {
    let at = |name: &str| repo.path().join(name).display().to_string();
    let (urls, docker, sql) = (at(".db-urls"), at(".docker-calls"), at(".docker-sql"));
    let mut env = vec![
        ("AURA_QUEUE_CONTAINER", "docker"),
        ("CARGO_DB_URLS", urls.as_str()),
        ("DOCKER_CALLS", docker.as_str()),
        ("DOCKER_SQL", sql.as_str()),
        (
            "DATABASE_URL",
            "postgres://someone:secret@canonical.example/aura",
        ),
    ];
    env.extend_from_slice(extra);
    let (ok, cargo, out) = repo.check_output(check, &env);
    let lines = |path: &str| -> Vec<String> {
        fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    };
    let ran = Ran {
        ok,
        cargo,
        urls: lines(&urls),
        docker: lines(&docker),
        out,
    };
    for file in [urls, docker] {
        let _ = fs::remove_file(file);
    }
    ran
}

/// The URL reached the tests, as the non-superuser role, and never the
/// canonical database.
fn assert_the_tests_saw_the_test_role(repo: &Repo, ran: &Ran) {
    assert!(!ran.urls.is_empty());
    for seen in &ran.urls {
        let (url, database) = seen.split_once(' ').unwrap();
        assert!(url.starts_with("postgres://aura_test:"), "{seen}");
        assert!(url.ends_with("@127.0.0.1:55432/aura_test"), "{seen}");
        assert_eq!(database, "unset", "DATABASE_URL is cleared: {seen}");
    }
    let sql = fs::read_to_string(repo.path().join(".docker-sql")).unwrap();
    assert!(
        sql.contains("NOSUPERUSER") && sql.contains("NOBYPASSRLS") && sql.contains(" CREATEROLE "),
        "{sql}"
    );
    assert!(
        sql.contains("CREATE DATABASE aura_test OWNER aura_test"),
        "{sql}"
    );
}

#[test]
fn a_test_of_aura_db_or_its_users_gets_its_own_postgres_as_a_non_superuser() {
    for changed in [
        "crates/store/aura-db/src/lib.rs",
        "crates/surface/aura-cli/src/lib.rs",
    ] {
        let repo = harness_with_db();
        repo.merge_entry_changing(&[changed]);

        // Engines without shared host paths still use the published port.
        let ran = run(&repo, "test", &[("REJECT_MOUNT", "1")]);

        assert!(ran.ok, "{changed}: {}", ran.out);
        assert!(
            !ran.cargo.contains(&"test --workspace".to_string()),
            "{:?}",
            ran.cargo
        );
        let started: Vec<&String> = ran
            .docker
            .iter()
            .filter(|c| c.starts_with("run "))
            .collect();
        assert_eq!(started.len(), 1, "{changed}: {:?}", ran.docker);
        assert!(started[0].contains("postgres:17"), "{}", started[0]);
        assert!(started[0].contains("-p 127.0.0.1::5432"), "{}", started[0]);
        assert_the_tests_saw_the_test_role(&repo, &ran);
        assert!(
            ran.out.contains(
                "queue-check: note: postgres: the live database tests ran on postgres:17"
            ),
            "the result says they ran: {}",
            ran.out
        );
        // It is removed, with its volume, when the check ends.
        let name = started[0]
            .split(" --name ")
            .nth(1)
            .unwrap()
            .split(' ')
            .next()
            .unwrap();
        assert!(
            ran.docker
                .last()
                .unwrap()
                .starts_with(&format!("rm -fv {name}")),
            "{:?}",
            ran.docker
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn local_checks_connect_over_the_private_socket_without_port_forwarding() {
    let repo = harness_with_db();
    repo.merge_entry_changing(&["crates/store/aura-db/src/lib.rs"]);
    let ran = run(&repo, "test", &[]);
    assert!(ran.ok, "{}", ran.out);
    let start = ran.docker.iter().find(|c| c.starts_with("run ")).unwrap();
    assert!(start.contains("--network none"));
    assert!(start.contains("--auth-local=scram-sha-256"));
    assert!(!ran.docker.iter().any(|c| c.starts_with("port ")));
    let (socket, _) = start
        .split_once("type=bind,src=")
        .unwrap()
        .1
        .split_once(",dst=/queue-socket")
        .unwrap();
    assert!(!ran.urls.is_empty());
    for seen in ran.urls {
        assert!(seen.starts_with("postgres://aura_test:"));
        assert!(seen.ends_with(&format!("@localhost/aura_test?host={socket} unset")));
    }
    assert!(!std::path::Path::new(socket).exists());
}

#[test]
fn checks_that_dont_use_aura_db_and_every_build_start_no_postgres() {
    let repo = harness_with_db();
    repo.merge_entry_changing(&["crates/ui/src/lib.rs"]);
    let ran = run(&repo, "test", &[]);
    assert!(ran.ok);
    assert_eq!(ran.cargo, ["test -p aura -p ui"]);
    assert!(ran.docker.is_empty(), "{:?}", ran.docker);

    let repo = harness_with_db();
    repo.merge_entry_changing(&["crates/store/aura-db/src/lib.rs"]);
    let ran = run(&repo, "build", &[]);
    assert!(ran.ok);
    assert!(
        ran.docker.is_empty(),
        "a build needs no database: {:?}",
        ran.docker
    );
}

#[test]
fn without_a_container_engine_the_live_tests_skip_with_a_note_and_the_check_passes() {
    for extra in [[("DOCKER_DOWN", "1")], [("AURA_QUEUE_CONTAINER", "none")]] {
        let repo = harness_with_db();
        repo.merge_entry_changing(&["crates/store/aura-db/src/lib.rs"]);

        let ran = run(&repo, "test", &extra);

        assert!(ran.ok, "{extra:?}: {}", ran.out);
        assert!(!ran.cargo.is_empty(), "the tests still run");
        assert!(
            ran.urls.iter().all(|seen| seen == "unset unset"),
            "{:?}",
            ran.urls
        );
        assert!(
            ran.out.contains(
                "queue-check: note: postgres: no Docker or podman here; the live database tests skipped"
            ),
            "{}",
            ran.out
        );
        assert!(!ran.docker.iter().any(|c| c.starts_with("run ")));
        assert!(!ran.out.contains("live tests ran"), "{}", ran.out);
    }
}

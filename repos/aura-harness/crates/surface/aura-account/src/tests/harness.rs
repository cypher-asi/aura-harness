//! A fresh process for each boot also exercises the real persisted records.
//! Only the identity provider and model are substituted.
use super::*;
use std::{path::Path, time::Duration};

#[test]
fn closed_clients_and_server_restart_preserve_a_turn() {
    restart_with(None);
}
#[test]
#[ignore = "requires a disposable PostgreSQL database"]
fn postgres_copy_and_reopened_workspace_have_the_same_agent() {
    restart_with(Some(
        &std::env::var("AURA_ACCOUNT_TEST_DATABASE_URL").unwrap(),
    ));
}
fn restart_with(database: Option<&str>) {
    let root = tempfile::tempdir().unwrap();
    for phase in ["send", "reopen"] {
        let mut process = std::process::Command::new(std::env::current_exe().unwrap());
        if let Some(database) = database {
            process
                .env("DATABASE_URL", database)
                .env("AURA_DB_MODE", "read")
                .env("AURA_VERIFY_PG", "1");
        } else {
            process.env("AURA_DB_MODE", "off");
        }
        let output = process
            .args(["--exact", "tests::harness::isolated_boot", "--nocapture"])
            .current_dir(root.path())
            .env("AURA_ACCOUNT_TEST_PHASE", phase)
            .env("AURA_DEFAULT_MODEL", "mock/echo")
            .env("AURA_HOME", root.path().join("home"))
            .env("AURA_STATE_KEY_FILE", root.path().join("store.key"))
            .env("AURA_DATA_DIR", root.path().join("data"))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{phase}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)] // This child performs one complete boot against a persisted harness store.
async fn isolated_boot() {
    let Ok(phase) = std::env::var("AURA_ACCOUNT_TEST_PHASE") else {
        return;
    };
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_max_level(tracing_subscriber::filter::LevelFilter::INFO)
        .try_init();
    let dir = std::env::current_dir().unwrap().join("data");
    let pool = if std::env::var_os("AURA_VERIFY_PG").is_some() {
        let config = aura_db::DbConfig::from_env().unwrap().unwrap();
        let pool = aura_db::connect(&config).await.unwrap();
        aura_db::migrate(&pool).await.unwrap();
        Some(pool)
    } else {
        None
    };
    let (svc, task) = boot(&dir).await;
    let mut snapshots = svc.state.subscribe();
    let agent = tokio::time::timeout(
        Duration::from_secs(20),
        snapshots.wait_for(|s| !s.account.coordinator.is_empty()),
    )
    .await
    .unwrap()
    .unwrap()
    .account
    .coordinator
    .clone();
    if phase == "send" {
        std::fs::write(dir.join("expected-id"), &agent).unwrap();
        let req = Command {
            id: Uuid::new_v4(),
            agent: agent.clone(),
            action: Action::Send {
                uploads: vec![],
                text: "Native account test".into(),
                draft_version: 0,
            },
        };
        commands::command(State(svc.clone()), axum::Json(req))
            .await
            .unwrap();
    } else {
        assert_eq!(
            std::fs::read_to_string(dir.join("expected-id")).unwrap(),
            agent
        );
    }
    let finished = tokio::time::timeout(
        Duration::from_secs(25),
        snapshots.wait_for(|s| {
            s.account.agents.get(&agent).is_some_and(|c| {
                !c.busy
                    && c.messages
                        .iter()
                        .any(|m| m.author == "AURA" && !m.text.is_empty())
            })
        }),
    )
    .await;
    assert!(
        finished.is_ok(),
        "No completed reply: {:?}",
        svc.state.borrow().account.agents[&agent]
    );
    drop(finished);
    assert_eq!(
        svc.state.borrow().account.agents[&agent]
            .messages
            .iter()
            .filter(|m| m.author == "You" && m.text == "Native account test")
            .count(),
        1
    );
    if let Some(pool) = pool {
        assert_record_in_postgres(&pool, &agent).await;
    }
    task.finish().await.unwrap();
}

async fn boot(dir: &Path) -> (Shared, session::SessionTask) {
    let file = dir.join("native-account.json");
    let journal = commands::Journal::load(&file).unwrap();
    let opts = SessionOptions {
        dir: Some(dir.to_owned()),
        provider: "mock".into(),
        approval: Some(ApprovalLevel::Ask),
        open_on: journal.coordinator.clone().map(session::OpenOn::Agent),
        ..Default::default()
    };
    let session = session::start_account(&opts, "account-a").await.unwrap();
    let (state, _) = watch::channel(Snapshot {
        revision: Uuid::new_v4(),
        account: Account {
            location: Some(Location::Cloud),
            ..Default::default()
        },
    });
    let svc = Arc::new(Service {
        epoch: Uuid::new_v4(),
        owner: auth::Owner::new("a".into(), Box::new(Identities)),
        host: placement::Host::cloud(),
        events: session.events,
        state,
        journal: Mutex::new(journal),
        file,
    });
    tokio::spawn(project(svc.clone(), session.commands));
    (svc, session.task)
}

async fn assert_record_in_postgres(pool: &aura_db::PgPool, agent: &str) {
    tokio::time::timeout(Duration::from_secs(35), async {
        loop {
            if let Some(tenant) = aura_db::find_personal_org(pool, "account-a").await.unwrap() {
                let mut tx = aura_db::TenantTx::begin(pool, tenant).await.unwrap();
                let heads = aura_db::heads(&mut tx).await.unwrap();
                if heads.iter().any(|(key, head)| {
                    head.seq > 0
                        && key.0.iter().map(|b| format!("{b:02x}")).collect::<String>() == agent
                }) {
                    return;
                }
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    })
    .await
    .expect("account owner and agent record should be present in PostgreSQL");
}

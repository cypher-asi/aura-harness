//! The queue's git signs in to GitHub with the token its `gh` uses, and
//! nothing else: against a local server that demands a login, as
//! GitHub does, git sends that token, the user's own helper is never
//! asked, the token shows nowhere, and a refused login holds the queue
//! with "run `gh auth login`" instead of failing the entry.
//!
//! Git runs apart from the machine's own setup ([`apart_from_machine`]):
//! a credential helper, `.netrc` or askpass there answered the login
//! ("Authentication failed", q851) or never answered it (a 5-minute
//! hang, q853).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support::*;
use async_trait::async_trait;
use aura_exec_merge_queue::credentials::{GitCredentials, GitToken};
use aura_exec_merge_queue::{Integrator, LOGIN_EXPIRED};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Mutex;

const TOKEN: &str = "gho_queueToken123";

/// Whether this process's environment rewrites push URLs
/// (`GIT_CONFIG_*` setting `url.<x>.pushInsteadOf`, as an agent's
/// sandbox does): then no push reaches the test's server.
fn pushes_rewritten() -> bool {
    let rewritten = std::env::vars().any(|(key, value)| {
        key.starts_with("GIT_CONFIG_KEY_") && value.to_ascii_lowercase().ends_with(".pushinsteadof")
    });
    if rewritten {
        eprintln!("skipped: this environment rewrites push URLs");
    }
    rewritten
}

/// A server that answers every request 401 with a Basic challenge, as
/// GitHub does for a missing or refused login, and keeps the
/// `Authorization` headers it was sent.
struct Refusing {
    url: String,
    seen: Arc<Mutex<Vec<String>>>,
}

fn refusing_server() -> Refusing {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|n| n > 0) && line != "\r\n" {
                if let Some(value) = line.strip_prefix("Authorization: ") {
                    kept.lock().unwrap().push(value.trim().to_string());
                }
                line.clear();
            }
            let _ = stream.write_all(
                b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"GitHub\"\r\n\
                  Content-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
    });
    Refusing { url, seen }
}

/// The token the queue's `gh` would give, for `url`.
struct Credentials {
    url: String,
    token: Option<&'static str>,
}

#[async_trait]
impl GitCredentials for Credentials {
    fn url(&self) -> &str {
        &self.url
    }

    async fn git_token(&self) -> Option<GitToken> {
        self.token.and_then(GitToken::new)
    }
}

/// What git runs with so that only the test's repo config and the
/// queue's own login can answer a login: a home of its own (no global
/// config, `.netrc` or XDG config), no system config, none of the config
/// the environment passes (`GIT_CONFIG_COUNT`, `GIT_CONFIG_PARAMETERS`),
/// no askpass, and no proxy for the local server.
fn apart_from_machine(root: &Path) -> Vec<(String, String)> {
    let home = root.join("git-home");
    std::fs::create_dir_all(&home).unwrap();
    let global = home.join("gitconfig");
    std::fs::write(&global, "").unwrap();
    let path = |path: &Path| path.display().to_string();
    [
        ("HOME", path(&home)),
        ("XDG_CONFIG_HOME", path(&home.join(".config"))),
        ("NETRC", path(&home.join("netrc"))),
        ("GIT_CONFIG_GLOBAL", path(&global)),
        ("GIT_CONFIG_NOSYSTEM", "1".to_string()),
        ("GIT_CONFIG_COUNT", "0".to_string()),
        ("GIT_CONFIG_PARAMETERS", String::new()),
        ("GIT_ASKPASS", String::new()),
        ("SSH_ASKPASS", String::new()),
        ("NO_PROXY", "*".to_string()),
        ("no_proxy", "*".to_string()),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value))
    .collect()
}

/// `x-access-token:<token>` as HTTP Basic sends it.
fn basic(text: &str) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::from("Basic ");
    for chunk in text.as_bytes().chunks(3) {
        let bytes = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = u32::from_be_bytes([0, bytes[0], bytes[1], bytes[2]]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The hub's clone pointed at `server`, with a user credential helper
/// that would answer, and say it was asked, if git asked it.
async fn integrator_on(
    world: &World,
    server: &Refusing,
    token: Option<&'static str>,
) -> GitIntegrator {
    let remote = format!("{}/o/r.git", server.url);
    git(&world.hub, &["remote", "set-url", "origin", &remote]);
    let asked = world.root.path().join("user-helper-asked");
    let helper = format!(
        "!f() {{ echo \"$1\" >> '{}'; echo username=me; echo password=userpw; }}; f",
        asked.display()
    );
    git(&world.hub, &["config", "credential.helper", &helper]);
    let credentials = Arc::new(Credentials {
        url: server.url.clone(),
        token,
    });
    GitIntegrator::new(repo(world).await, QueueConfig::unchecked("main"))
        .with_git_credentials(credentials)
        .with_git_env(apart_from_machine(world.root.path()))
}

#[tokio::test]
async fn a_push_signs_in_with_the_queues_token_and_never_asks_the_users_helper() {
    if !has_git() || pushes_rewritten() {
        return;
    }
    let world = world();
    let server = refusing_server();
    let integrator = integrator_on(&world, &server, Some(TOKEN)).await;

    let hold = integrator
        .push_access()
        .await
        .expect("the login is refused");

    let seen = server.seen.lock().unwrap().clone();
    assert_eq!(seen, [basic(&format!("x-access-token:{TOKEN}"))]);
    assert!(
        !world.root.path().join("user-helper-asked").exists(),
        "the user's helper was neither asked nor told to store the token"
    );
    assert_eq!(hold.reason, LOGIN_EXPIRED);
    let shown = format!("{hold:?}");
    assert!(!shown.contains(TOKEN), "{shown}");
    let config = std::fs::read_to_string(world.hub.join(".git/config")).unwrap();
    assert!(!config.contains(TOKEN), "nothing is written to disk");
}

#[tokio::test]
async fn without_a_token_git_cant_sign_in_and_the_queue_holds_saying_so() {
    if !has_git() || pushes_rewritten() {
        return;
    }
    let world = world();
    let server = refusing_server();
    let integrator = integrator_on(&world, &server, None).await;
    // No token: git is left to its own config; with no helper it can't
    // ask anyone, exactly as in the failed landings.
    git(&world.hub, &["config", "--unset", "credential.helper"]);

    let hold = integrator
        .push_access()
        .await
        .expect("the login is missing");

    assert_eq!(
        hold.reason,
        "GitHub login for the queue has expired: run `gh auth login`"
    );
    let excerpt = hold.excerpt.unwrap_or_default();
    assert!(excerpt.contains("could not read Username"), "{excerpt}");
}

#[tokio::test]
async fn a_prompt_program_in_the_repos_config_is_never_run_and_the_queue_holds() {
    if !has_git() || pushes_rewritten() {
        return;
    }
    let world = world();
    let server = refusing_server();
    // The test's isolation minus its own empty `GIT_ASKPASS`: only the
    // queue's git can then be what keeps the prompt program from running.
    let env = apart_from_machine(world.root.path())
        .into_iter()
        .filter(|(key, _)| key != "GIT_ASKPASS")
        .collect();
    let integrator = integrator_on(&world, &server, None).await.with_git_env(env);
    git(&world.hub, &["config", "credential.helper", ""]);
    // A prompt program that answers at once and says it was asked. Git
    // runs `core.askPass` before the terminal prompt, and one nobody
    // answers held a push until git's timeout (q853).
    let asked = world.root.path().join("askpass-asked");
    let askpass = world.root.path().join("askpass.sh");
    let script = format!("#!/bin/sh\necho \"$1\" >> '{}'\necho me\n", asked.display());
    // On Unix written from a child process, so no fork here holds it
    // open ("Text file busy").
    #[cfg(unix)]
    aura_core_types::test_support::write_executable(&askpass, &script).unwrap();
    #[cfg(not(unix))]
    std::fs::write(&askpass, script).unwrap();
    let program = askpass.display().to_string();
    git(&world.hub, &["config", "core.askPass", &program]);

    let hold = integrator
        .push_access()
        .await
        .expect("the login is missing");

    assert!(!asked.exists(), "the prompt program was run");
    assert!(server.seen.lock().unwrap().is_empty(), "no login was sent");
    assert_eq!(hold.reason, LOGIN_EXPIRED);
    let excerpt = hold.excerpt.unwrap_or_default();
    assert!(excerpt.contains("could not read Username"), "{excerpt}");
}

#[tokio::test]
async fn an_entry_that_meets_a_refused_login_keeps_its_place_and_holds() {
    if !has_git() || pushes_rewritten() {
        return;
    }
    let world = world();
    let request = agent_pushes(&world, "aura/a", "a.txt", "a\n");
    let server = refusing_server();
    let integrator = Arc::new(integrator_on(&world, &server, Some(TOKEN)).await);
    let queue = MergeQueue::open(repo(&world).await, integrator, Limits::default())
        .await
        .unwrap();
    queue.enqueue(request).await.unwrap();
    let processor = queue.processor().await.unwrap().unwrap();

    let entry = processor.process_next().await.unwrap().unwrap();

    assert_eq!(entry.status, MergeStatus::Queued);
    assert_eq!(entry.attempts, 0, "not charged an attempt");
    let page = queue.page(0).await;
    assert_eq!(page.held.as_deref(), Some(LOGIN_EXPIRED));
    assert!(!format!("{page:?}").contains(TOKEN));
}

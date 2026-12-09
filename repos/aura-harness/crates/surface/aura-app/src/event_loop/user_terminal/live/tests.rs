use super::*;
use crate::event_loop::user_terminal::Terminals;
use std::time::Duration;

fn size() -> Size {
    Size::new(80, 24)
}

/// Terminals and a UI that takes whatever the shells say.
fn terminals() -> (Arc<Terminals>, mpsc::Sender<UiCommand>) {
    let (tx, mut rx) = mpsc::channel(64);
    tokio::spawn(async move { while rx.recv().await.is_some() {} });
    (Arc::new(Terminals::default()), tx)
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_keeps_one_shell_until_its_folder_moves() {
    let (terminals, ui) = terminals();
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let agent = AgentId::generate();

    let first = terminals
        .open_live(agent, a.path(), size(), ui.clone())
        .await
        .unwrap();
    let again = terminals
        .open_live(agent, a.path(), Size::new(100, 30), ui.clone())
        .await
        .unwrap();
    assert!(first.same(&again), "the running shell is handed over again");
    assert_eq!(again.size(), Size::new(100, 30), "made the size asked");

    let moved = terminals
        .open_live(agent, b.path(), size(), ui.clone())
        .await
        .unwrap();
    assert!(!moved.same(&first), "a new shell in the new folder");
    terminals.end_live();
    for shell in [&first, &moved] {
        wait_until_exited(shell).await;
    }
}

#[cfg(unix)]
async fn wait_until_exited(session: &Session) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    while session.is_running() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the shell never ended"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn the_folder_a_shell_reports_becomes_the_terminals() {
    let (terminals, ui) = terminals();
    let home = tempfile::tempdir().unwrap();
    let sub = home.path().join("sub");
    let agent = AgentId::generate();
    assert_eq!(terminals.dir(agent, home.path()).await, home.path());

    let events = LiveEvents {
        commands: ui,
        agent,
        home: home.path().to_path_buf(),
        terminals: Arc::downgrade(&terminals),
        runtime: tokio::runtime::Handle::current(),
    };
    events.cwd_changed(&sub);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while terminals.dir(agent, home.path()).await != sub {
        assert!(tokio::time::Instant::now() < deadline, "never moved");
        tokio::task::yield_now().await;
    }
}

#[test]
fn the_home_of_a_terminal_here_is_known_and_a_cloud_ones_is_not() {
    let terminals = Terminals::default();
    let (here, cloud) = (AgentId::generate(), AgentId::generate());
    terminals
        .places
        .lock()
        .insert(here, Place::on(Machine::Here, Path::new("/p/here")));
    terminals
        .places
        .lock()
        .insert(cloud, Place::on(Machine::Cloud, Path::new("/p/cloud")));
    assert_eq!(terminals.home_here(here), Some(PathBuf::from("/p/here")));
    assert_eq!(terminals.home_here(cloud), None);
    assert_eq!(terminals.home_here(AgentId::generate()), None);
}

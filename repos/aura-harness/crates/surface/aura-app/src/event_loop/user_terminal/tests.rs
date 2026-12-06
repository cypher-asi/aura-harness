use super::*;
use tempfile::TempDir;

#[test]
fn a_terminal_keeps_its_folder_until_its_home_moves() {
    let (a, b) = (Path::new("/p/a"), Path::new("/p/b"));
    let in_a = |cwd: &str| Place {
        home: a.to_path_buf(),
        cwd: PathBuf::from(cwd),
    };
    // (before, the chat's folder now, after)
    let cases = [
        (Place::new(a), a, Place::new(a)),
        (in_a("/p/a/src"), a, in_a("/p/a/src")),
        (in_a("/p/a/src"), b, Place::new(b)),
        (in_a("/tmp"), b, Place::new(b)),
    ];
    for (mut place, home, after) in cases {
        place.follow(home);
        assert_eq!(place, after, "following {}", home.display());
    }
}

#[test]
fn each_chat_has_its_own_terminal() {
    let terminals = Terminals::default();
    let (one, two) = (AgentId::generate(), AgentId::generate());
    assert_eq!(terminals.dir(one, Path::new("/p/a")), Path::new("/p/a"));
    assert_eq!(terminals.dir(two, Path::new("/p/b")), Path::new("/p/b"));
    assert_eq!(terminals.dir(one, Path::new("/p/a")), Path::new("/p/a"));
}

#[cfg(unix)]
#[tokio::test]
async fn cd_carries_over_to_the_next_line_and_a_move_resets_it() {
    let (a, b) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    std::fs::create_dir(a.path().join("sub")).unwrap();
    let terminals = Terminals::default();
    let agent = AgentId::generate();
    let pwd = |home: PathBuf| {
        let terminals = &terminals;
        async move {
            let ran = terminals
                .run(agent, &home, "pwd", 80, LiveOutput::default())
                .await
                .unwrap();
            PathBuf::from(ran.run.output.trim()).canonicalize().unwrap()
        }
    };

    let ran = terminals
        .run(agent, a.path(), "cd sub", 80, LiveOutput::default())
        .await
        .unwrap();
    assert_eq!(ran.run.exit_code, 0, "{ran:?}");
    let sub = a.path().join("sub").canonicalize().unwrap();
    assert_eq!(pwd(a.path().to_path_buf()).await, sub);

    assert_eq!(
        pwd(b.path().to_path_buf()).await,
        b.path().canonicalize().unwrap(),
        "the terminal moved with its chat"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_folder_removed_since_sends_the_terminal_home() {
    let home = TempDir::new().unwrap();
    let gone = home.path().join("gone");
    std::fs::create_dir(&gone).unwrap();
    let terminals = Terminals::default();
    let agent = AgentId::generate();
    terminals
        .run(agent, home.path(), "cd gone", 80, LiveOutput::default())
        .await
        .unwrap();
    std::fs::remove_dir(&gone).unwrap();

    let ran = terminals
        .run(agent, home.path(), "pwd", 80, LiveOutput::default())
        .await
        .unwrap();
    assert_eq!(
        PathBuf::from(ran.run.output.trim()).canonicalize().unwrap(),
        home.path().canonicalize().unwrap()
    );
}

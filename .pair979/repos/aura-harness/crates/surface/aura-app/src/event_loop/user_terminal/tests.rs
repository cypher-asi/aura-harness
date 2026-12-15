use super::*;
use tempfile::TempDir;

#[test]
fn a_terminal_keeps_its_folder_until_its_home_or_machine_moves() {
    let (a, b) = (Path::new("/p/a"), Path::new("/p/b"));
    let in_a = |cwd: &str| Place {
        cwd: PathBuf::from(cwd),
        env: aura_exec_tools::ShellEnv::parse(b"FOO=bar\0"),
        ..Place::new(a)
    };
    let here = Machine::Here;
    // (before, the chat's folder now and its machine, after)
    let cases = [
        (Place::new(a), a, here, Place::new(a)),
        (in_a("/p/a/src"), a, here, in_a("/p/a/src")),
        (in_a("/p/a/src"), b, here, Place::new(b)),
        (in_a("/tmp"), b, here, Place::new(b)),
        (
            in_a("/p/a/src"),
            a,
            Machine::Cloud,
            Place::on(Machine::Cloud, a),
        ),
    ];
    for (mut place, home, machine, after) in cases {
        place.follow(machine, home);
        assert_eq!(place, after, "following {} on {machine:?}", home.display());
    }
}

#[tokio::test]
async fn each_chat_has_its_own_terminal() {
    let terminals = Terminals::default();
    let (one, two) = (AgentId::generate(), AgentId::generate());
    let (a, b) = (Path::new("/p/a"), Path::new("/p/b"));
    assert_eq!(terminals.dir(one, a).await, a);
    assert_eq!(terminals.dir(two, b).await, b);
    assert_eq!(terminals.dir(one, a).await, a);
}

/// What `line` prints in `agent`'s terminal of `terminals`.
#[cfg(unix)]
async fn printed(terminals: &Terminals, agent: AgentId, home: &Path, line: &str) -> String {
    let ran = terminals
        .run(agent, home, line, 80, LiveOutput::default())
        .await
        .unwrap();
    assert_eq!(ran.run.exit_code, 0, "{line}: {ran:?}");
    ran.run.output.trim().to_string()
}

/// One shell session: `cd` and `export` on one line are there on the
/// next, in that chat's terminal alone, until its home moves.
#[cfg(unix)]
#[tokio::test]
async fn cd_and_exported_variables_carry_over_to_the_next_line() {
    let (a, b) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    std::fs::create_dir(a.path().join("sub")).unwrap();
    let terminals = Terminals::default();
    let (agent, other) = (AgentId::generate(), AgentId::generate());
    let show = "basename \"$PWD\"; echo \"[${AURA_T_FOO-unset}]\"";

    printed(
        &terminals,
        agent,
        a.path(),
        "cd sub && export AURA_T_FOO=bar",
    )
    .await;
    assert_eq!(
        printed(&terminals, agent, a.path(), show).await,
        "sub\n[bar]"
    );
    assert_eq!(
        printed(
            &terminals,
            other,
            a.path(),
            "echo \"[${AURA_T_FOO-unset}]\""
        )
        .await,
        "[unset]",
        "another chat's terminal"
    );

    printed(&terminals, agent, a.path(), "cd - >/dev/null").await;
    assert_eq!(
        terminals.dir(agent, a.path()).await.canonicalize().unwrap(),
        a.path().canonicalize().unwrap(),
        "cd - went back"
    );

    let moved = printed(
        &terminals,
        agent,
        b.path(),
        "echo \"[${AURA_T_FOO-unset}]\"",
    )
    .await;
    assert_eq!(
        moved, "[unset]",
        "the variables of the old home are dropped"
    );
}

/// A line that ends its shell leaves the terminal as it was.
#[cfg(unix)]
#[tokio::test]
async fn exit_keeps_the_folder_and_variables_from_before() {
    let home = TempDir::new().unwrap();
    std::fs::create_dir(home.path().join("sub")).unwrap();
    let terminals = Terminals::default();
    let agent = AgentId::generate();
    printed(
        &terminals,
        agent,
        home.path(),
        "cd sub; export AURA_T_FOO=bar",
    )
    .await;

    let exited = terminals
        .run(
            agent,
            home.path(),
            "cd ..; exit 3",
            80,
            LiveOutput::default(),
        )
        .await
        .unwrap();
    assert_eq!(exited.run.exit_code, 3);

    let show = "basename \"$PWD\"; echo \"$AURA_T_FOO\"";
    assert_eq!(
        printed(&terminals, agent, home.path(), show).await,
        "sub\nbar"
    );
}

/// After a restart the terminal is in the folder it was in; what it had
/// exported is gone, and nothing of it was written.
#[cfg(unix)]
#[tokio::test]
async fn the_folder_survives_a_restart_and_the_variables_do_not() {
    let (data, home) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    std::fs::create_dir(home.path().join("sub")).unwrap();
    let agent = AgentId::generate();
    let before = Terminals::kept_under(data.path());
    printed(
        &before,
        agent,
        home.path(),
        "cd sub; export AURA_T_FOO=s3cret",
    )
    .await;
    drop(before);

    let kept = data
        .path()
        .join("sessions")
        .join(agent.to_hex())
        .join("terminal.json");
    let written = std::fs::read_to_string(kept).unwrap();
    assert!(!written.contains("s3cret"), "{written}");

    let after = Terminals::kept_under(data.path());
    let sub = home.path().join("sub").canonicalize().unwrap();
    assert_eq!(
        after.dir(agent, home.path()).await.canonicalize().unwrap(),
        sub
    );
    let show = "basename \"$PWD\"; echo \"[${AURA_T_FOO-unset}]\"";
    assert_eq!(
        printed(&after, agent, home.path(), show).await,
        "sub\n[unset]"
    );
}

/// A kept folder is for the home it was kept in, and only while it is
/// still there.
#[cfg(unix)]
#[tokio::test]
async fn a_restart_opens_home_when_the_home_moved_or_the_folder_is_gone() {
    let (data, home, elsewhere) = (
        TempDir::new().unwrap(),
        TempDir::new().unwrap(),
        TempDir::new().unwrap(),
    );
    let sub = home.path().join("sub");
    std::fs::create_dir(&sub).unwrap();
    let (moved, gone) = (AgentId::generate(), AgentId::generate());
    let before = Terminals::kept_under(data.path());
    printed(&before, moved, home.path(), "cd sub").await;
    printed(&before, gone, home.path(), "cd sub").await;
    drop(before);

    let after = Terminals::kept_under(data.path());
    assert_eq!(
        after.dir(moved, elsewhere.path()).await,
        elsewhere.path(),
        "its chat works elsewhere now"
    );
    std::fs::remove_dir(&sub).unwrap();
    assert_eq!(after.dir(gone, home.path()).await, home.path());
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

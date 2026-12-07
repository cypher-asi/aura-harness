use super::*;

#[test]
fn a_command_past_its_deadline_is_listed_until_it_ends() {
    let agent = "agent-past-deadline-listed";
    let listed = |agent: &str| {
        commands_past_deadline()
            .into_iter()
            .any(|command| command.agent_id == agent)
    };
    assert!(!listed(agent));
    let held = register_past_deadline(agent);
    assert!(listed(agent));
    assert_eq!(stop_commands(agent), 1);
    assert!(command_was_stopped(agent));
    drop(held);
    assert!(!listed(agent));
    assert!(!command_was_stopped(agent));
}

#[test]
fn the_first_stop_s_cause_is_kept() {
    let agent = "agent-first-cause-kept";
    let held = register_tool_command(agent);
    assert!(has_running_command(agent));
    assert_eq!(interrupt_commands(agent), 1);
    assert_eq!(stop_commands(agent), 1, "a second stop escalates");
    assert!(command_was_interrupted(agent));
    assert!(!command_was_stopped(agent));
    drop(held);
    assert!(!has_running_command(agent));
    assert!(!command_was_interrupted(agent));
}

#[test]
fn commands_without_an_agent_are_not_registered() {
    assert!(
        Registration::new(&ProcessTags::default(), Some(1), Duration::from_secs(1))
            .0
            .is_none()
    );
}

#[cfg(unix)]
mod processes {
    use super::*;
    use crate::fs_tools::cmd::{pty, wait};
    use crate::sandbox::Sandbox;
    use aura_core_types::AgentId;
    use std::thread;

    /// Tags of a command an agent's tool call runs, or the user's own
    /// terminal line when `tool_call` is false.
    fn tags_for(tool_call: bool) -> ProcessTags {
        ProcessTags {
            agent_id: Some(AgentId::generate().to_hex()),
            tool_use_id: tool_call.then(|| "toolu_stop".into()),
            ..ProcessTags::default()
        }
    }

    fn tags() -> ProcessTags {
        tags_for(true)
    }

    /// Wait until `agent`'s command runs, give it a moment, then `stop`
    /// it, expecting `stopped` commands.
    fn soon(agent: String, stop: fn(&str) -> usize, stopped: usize) -> thread::JoinHandle<()> {
        thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !has_running_command(&agent) {
                assert!(Instant::now() < deadline, "command never registered");
                thread::sleep(Duration::from_millis(10));
            }
            thread::sleep(Duration::from_millis(300));
            assert_eq!(stop(&agent), stopped);
        })
    }

    /// Stop `agent`'s command once it has run for a moment.
    fn stop_soon(agent: String) -> thread::JoinHandle<()> {
        soon(agent, stop_commands, 1)
    }

    fn noted(result: &ToolResult, key: &str, note: &str) -> bool {
        result.metadata.get(key).map(String::as_str) == Some("true")
            && String::from_utf8_lossy(&result.stderr).contains(note)
    }

    fn stopped_note(result: &ToolResult) -> bool {
        noted(result, "stopped_by_user", "[STOPPED]")
    }

    fn run_script(sandbox: &Sandbox, script: &str, tags: &ProcessTags) -> ToolResult {
        wait::cmd_run_shell_script(sandbox, script, None, 60_000, tags).unwrap()
    }

    #[test]
    fn stopping_returns_the_output_so_far() {
        let dir = tempfile::tempdir().unwrap();
        let sandbox = Sandbox::new(dir.path()).unwrap();
        let tags = tags();
        let agent = tags.agent_id.clone().unwrap();
        let stopper = stop_soon(agent.clone());
        let start = Instant::now();

        let result = run_script(&sandbox, "echo started; sleep 30", &tags);

        stopper.join().unwrap();
        assert!(start.elapsed() < Duration::from_secs(10));
        assert!(!result.ok);
        assert!(stopped_note(&result), "{result:?}");
        assert!(String::from_utf8_lossy(&result.stderr).contains("started"));
        assert!(!has_running_command(&agent));
    }

    #[test]
    fn a_new_message_cuts_a_silent_command_short() {
        let dir = tempfile::tempdir().unwrap();
        let sandbox = Sandbox::new(dir.path()).unwrap();
        let tags = tags();
        let agent = tags.agent_id.clone().unwrap();
        let interrupter = soon(agent.clone(), interrupt_commands, 1);
        let start = Instant::now();

        let result = run_script(&sandbox, "sleep 30", &tags);

        interrupter.join().unwrap();
        assert!(start.elapsed() < Duration::from_secs(10));
        assert!(!result.ok);
        assert!(
            noted(&result, "interrupted_by_message", "[INTERRUPTED]"),
            "{result:?}"
        );
        assert!(!result.metadata.contains_key("stopped_by_user"));
        assert!(!has_running_command(&agent));
    }

    #[test]
    fn a_command_that_finishes_is_not_interrupted() {
        let dir = tempfile::tempdir().unwrap();
        let sandbox = Sandbox::new(dir.path()).unwrap();
        let tags = tags();
        let agent = tags.agent_id.clone().unwrap();

        let result = run_script(&sandbox, "echo done", &tags);

        assert!(result.ok, "{result:?}");
        assert!(String::from_utf8_lossy(&result.stdout).contains("done"));
        assert!(!String::from_utf8_lossy(&result.stderr).contains("[INTERRUPTED]"));
        assert!(!result.metadata.contains_key("interrupted_by_message"));
        assert_eq!(interrupt_commands(&agent), 0, "nothing left to cut");
    }

    #[test]
    fn a_message_leaves_the_user_s_own_terminal_line_running() {
        let dir = tempfile::tempdir().unwrap();
        let sandbox = Sandbox::new(dir.path()).unwrap();
        let tags = tags_for(false);
        let agent = tags.agent_id.clone().unwrap();
        let interrupter = soon(agent.clone(), interrupt_commands, 0);
        let stopper = thread::spawn(move || {
            interrupter.join().unwrap();
            assert_eq!(stop_commands(&agent), 1, "Stop still stops it");
        });

        let result = run_script(&sandbox, "sleep 30", &tags);

        stopper.join().unwrap();
        assert!(stopped_note(&result), "{result:?}");
        assert!(!result.metadata.contains_key("interrupted_by_message"));
    }

    #[test]
    fn a_command_ignoring_term_is_killed_after_the_grace() {
        let dir = tempfile::tempdir().unwrap();
        let sandbox = Sandbox::new(dir.path()).unwrap();
        let tags = tags();
        let stopper = stop_soon(tags.agent_id.clone().unwrap());
        let start = Instant::now();

        let result = run_script(&sandbox, "trap '' TERM; echo started; sleep 30", &tags);

        stopper.join().unwrap();
        assert!(start.elapsed() >= STOP_GRACE);
        assert!(start.elapsed() < Duration::from_secs(10));
        assert!(stopped_note(&result), "{result:?}");
    }

    #[test]
    fn a_quit_kills_a_command_ignoring_term_without_waiting_the_grace() {
        let dir = tempfile::tempdir().unwrap();
        let sandbox = Sandbox::new(dir.path()).unwrap();
        let tags = tags();
        let killer = soon(tags.agent_id.clone().unwrap(), kill_commands, 1);
        let start = Instant::now();

        let result = run_script(&sandbox, "trap '' TERM; echo started; sleep 30", &tags);

        killer.join().unwrap();
        assert!(start.elapsed() < STOP_GRACE, "{:?}", start.elapsed());
        assert!(!result.ok);
    }

    #[test]
    fn stopping_a_terminal_command_keeps_its_output() {
        let dir = tempfile::tempdir().unwrap();
        let sandbox = Sandbox::new(dir.path()).unwrap();
        let tags = tags();
        let stopper = stop_soon(tags.agent_id.clone().unwrap());

        let result = pty::cmd_run_in_pty(
            &sandbox,
            &pty::PtyCommand::ShellScript("echo started; sleep 30"),
            None,
            80,
            60_000,
            &tags,
        )
        .expect("pseudo-terminal available")
        .unwrap();

        stopper.join().unwrap();
        assert!(!result.ok);
        assert!(stopped_note(&result), "{result:?}");
        assert!(String::from_utf8_lossy(&result.stdout).contains("started"));
    }
}

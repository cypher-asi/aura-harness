//! The tail of a placed agent's node log, read from its machine as
//! [`CloudHub::unsaved_work`] reads its workspace: through boxd's exec
//! API, without waking the machine or claiming its node, so a node that
//! refuses connections can still say why.

use std::time::Duration;

use aura_core_types::AgentId;

use super::unsaved::unreadable;
use super::CloudHub;

/// Most lines read of it.
pub const MAX_NODE_LOG_LINES: usize = 200;

// Only the node's stdout and inherited stderr for this boot. Older guests
// keep their file until their installed service has switched to the journal.
fn read_log(lines: usize) -> String {
    let lines = lines.clamp(1, MAX_NODE_LOG_LINES);
    format!(
        r#"case "$(systemctl show --value -p StandardOutput aura-node.service 2>/dev/null)" in
    journal*) sudo -n journalctl --quiet --no-pager --boot -o cat -n {lines} _SYSTEMD_UNIT=aura-node.service _TRANSPORT=stdout ;;
    *) tail -n {lines} /var/log/aura/node.log ;;
esac"#
    )
}

impl CloudHub {
    /// The last `lines` lines of placed `agent`'s node log (at most
    /// [`MAX_NODE_LOG_LINES`]), read from its machine within `timeout`.
    ///
    /// # Errors
    /// Why it wasn't read: `agent` runs on no machine of its own, the
    /// machine sleeps or is going away, or its shell didn't answer.
    pub async fn node_log(
        &self,
        agent: AgentId,
        lines: usize,
        timeout: Duration,
    ) -> Result<String, String> {
        let Some((machine, _)) = self.loss_without_copy(agent) else {
            return Err("it doesn't run on a cloud machine of its own".to_string());
        };
        let state = self.fleet.view(&agent.to_hex()).map(|view| view.state);
        if let Some(why) = state.as_ref().and_then(unreadable) {
            return Err(why);
        }
        let command = read_log(lines);
        let provider = self.fleet.provider();
        let ran = provider.exec(&machine, &command, None, timeout);
        match tokio::time::timeout(timeout, ran).await {
            Err(_) => Err(format!("its shell didn't answer in {}s", timeout.as_secs())),
            Ok(Err(error)) => Err(format!("its shell can't be reached: {error}")),
            Ok(Ok(output)) if !output.success() => Err(format!(
                "its node log couldn't be read (exit {}): {}",
                output.exit_code,
                String::from_utf8_lossy(&output.stderr).trim()
            )),
            Ok(Ok(output)) => Ok(output.stdout_text()),
        }
    }
}

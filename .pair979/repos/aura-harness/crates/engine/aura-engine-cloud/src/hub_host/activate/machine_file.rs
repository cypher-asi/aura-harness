//! The hub machine's own name, written for the hub at hand-over, so a
//! cloud hub can check at start that its key can't reach that machine
//! (`docs/aura-in-the-cloud.md` P6a, "A hub whose own boxd key reaches
//! `HUB1` refuses to start").
//!
//! The name isn't secret, but it goes on `Exec` stdin like the key, so
//! no machine name is ever put into a shell command.

use super::{run_step, ActivationError};
use crate::hub_host::{HUB_DATA_DIR, HUB_USER};
use crate::provider::VmProvider;

/// Where the hub reads its own machine's name: `0600`, owned by
/// [`HUB_USER`], in its data folder.
pub const HUB_MACHINE_FILE: &str = "/var/lib/aura-hub/machine";

/// The command that writes the name given on its stdin into
/// [`HUB_MACHINE_FILE`].
#[must_use]
pub fn hub_machine_file_script() -> String {
    format!(
        "set -e; umask 077; sudo install -d -o {HUB_USER} -g {HUB_USER} -m 0700 {HUB_DATA_DIR}; \
         sudo install -o {HUB_USER} -g {HUB_USER} -m 0600 /dev/stdin {HUB_MACHINE_FILE}"
    )
}

/// Tell the hub on `machine` that `machine` is its own, as the device.
///
/// # Errors
///
/// When boxd's `Exec` fails or the write exits with an error.
pub async fn tell_hub_its_machine(
    device: &dyn VmProvider,
    machine: &str,
) -> Result<(), ActivationError> {
    let stdin = Some(format!("{machine}\n").into_bytes());
    run_step(
        device,
        machine,
        "telling the hub its machine's name",
        &hub_machine_file_script(),
        stdin,
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeProvider;
    use crate::provider::{MachineOrigin, NewMachine};
    use std::sync::Arc;

    #[tokio::test]
    async fn the_name_goes_on_stdin_into_the_hub_users_file() {
        let fake = FakeProvider::new();
        fake.create(&NewMachine::named("aura-hub-x"), &MachineOrigin::Fresh)
            .await
            .expect("create");
        let seen = Arc::new(parking_lot::Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        fake.on_exec(Arc::new(move |_, command, stdin| {
            log.lock()
                .push((command.to_string(), stdin.map(<[u8]>::to_vec)));
            crate::provider::ExecOutput::default()
        }));
        tell_hub_its_machine(&fake, "aura-hub-x")
            .await
            .expect("written");
        let script = hub_machine_file_script();
        assert_eq!(
            *seen.lock(),
            vec![(script.clone(), Some(b"aura-hub-x\n".to_vec()))]
        );
        assert!(!script.contains("aura-hub-x"));
        assert!(script.contains(&format!("-o {HUB_USER} -g {HUB_USER} -m 0600")));
        assert!(HUB_MACHINE_FILE.starts_with(&format!("{HUB_DATA_DIR}/")));
    }
}

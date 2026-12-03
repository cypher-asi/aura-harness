//! The aura binary a base snapshot gets: where the hub finds a build made
//! for the machines, and whether that build can start there.

use std::path::{Path, PathBuf};
use std::time::Duration;

use aura_core_protocol::cloud::NODE_PROTOCOL;

use crate::error::{CloudError, CloudResult};
use crate::glibc::{self, GlibcVersion, MACHINE_GLIBC};
use crate::provider::ExecOutput;

/// How long the binary may take to say its node protocol here.
const PROTOCOL_HERE_TIMEOUT: Duration = Duration::from_secs(10);

/// The first 16 hex characters of `path`'s blake3 hash. Blocking.
///
/// # Errors
///
/// When the file can't be read.
pub fn binary_digest(path: &Path) -> CloudResult<String> {
    let mut file = std::fs::File::open(path)
        .map_err(|err| CloudError::io(format!("open {}", path.display()), err))?;
    let mut hasher = blake3::Hasher::new();
    std::io::copy(&mut file, &mut hasher)
        .map_err(|err| CloudError::io(format!("read {}", path.display()), err))?;
    Ok(hasher.finalize().to_hex()[..16].to_string())
}

/// Where the hub looks for a Linux build of aura made for the machines
/// (`scripts/build-cloud-binary.sh` installs there), under the cloud
/// home (`AURA_HOME/cloud`).
#[must_use]
pub fn cloud_binary_path(home: &Path) -> PathBuf {
    home.join("bin").join("aura")
}

/// Run on a builder right after the binary is installed: fails, with
/// the loader's complaint on stderr, when the binary can't start there.
/// `--help` is handled by argument parsing and exits 0 without touching
/// the machine.
pub const CHECK_BINARY: &str = "/usr/local/bin/aura --help >/dev/null";

/// Run on a builder once [`CHECK_BINARY`] passes: prints the node
/// protocol the binary speaks. A build from before the number fails it
/// as an unknown subcommand.
pub const CHECK_PROTOCOL: &str = "/usr/local/bin/aura node protocol";

/// The node protocol a [`CHECK_PROTOCOL`] run printed: 0 when it failed
/// or printed anything but a number.
pub(super) fn printed_protocol(output: &ExecOutput) -> u32 {
    if !output.success() {
        return 0;
    }
    output.stdout_text().trim().parse().unwrap_or(0)
}

/// The node protocol the binary at `path` says it speaks when run here,
/// as [`CHECK_PROTOCOL`] asks it on a builder; `None` when it can't run
/// here (a build for another architecture), fails, or doesn't answer in
/// time.
async fn protocol_here(path: &Path) -> Option<u32> {
    let run = tokio::process::Command::new(path)
        .args(["node", "protocol"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(PROTOCOL_HERE_TIMEOUT, run)
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout).trim().parse().ok()
}

/// The aura binary to upload, read once for its digest, its glibc needs
/// and the upload itself.
pub(crate) struct LocalBinary {
    pub(super) path: PathBuf,
    pub(crate) bytes: Vec<u8>,
    pub(super) digest: String,
    glibc: Option<GlibcVersion>,
}

impl LocalBinary {
    /// Read and inspect `path`. Blocking.
    pub(super) fn read(path: PathBuf) -> CloudResult<Self> {
        let bytes = std::fs::read(&path)
            .map_err(|err| CloudError::io(format!("read aura binary {}", path.display()), err))?;
        let digest = blake3::hash(&bytes).to_hex()[..16].to_string();
        let glibc = glibc::required_glibc(&bytes);
        Ok(Self {
            path,
            bytes,
            digest,
            glibc,
        })
    }

    /// [`CloudError::StaleBinary`] when it runs here and says it speaks
    /// an older node protocol than the hub. One that can't run here is
    /// left to the builder's check.
    pub(super) async fn ensure_speaks_protocol(&self, home: &Path) -> CloudResult<()> {
        match protocol_here(&self.path).await {
            Some(has) if has < NODE_PROTOCOL => Err(CloudError::StaleBinary {
                path: self.path.clone(),
                has,
                needs: NODE_PROTOCOL,
                install_to: cloud_binary_path(home),
            }),
            _ => Ok(()),
        }
    }

    /// [`CloudError::IncompatibleBinary`] when the machines' glibc is
    /// too old for it.
    pub(crate) fn ensure_loads_on_machines(&self, home: &Path) -> CloudResult<()> {
        match self.glibc {
            Some(needs) if needs > MACHINE_GLIBC => Err(CloudError::IncompatibleBinary {
                path: self.path.clone(),
                needs,
                has: MACHINE_GLIBC,
                install_to: cloud_binary_path(home),
            }),
            needs => {
                tracing::debug!(
                    path = %self.path.display(),
                    needs = ?needs.map(|version| version.to_string()),
                    has = %MACHINE_GLIBC,
                    "aura binary's glibc fits the cloud image"
                );
                Ok(())
            }
        }
    }
}

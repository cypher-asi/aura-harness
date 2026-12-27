/// A step of bringing an agent's machine up or an agent back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BootStage {
    /// Checking for an existing machine.
    CheckPlacement,
    /// Saving local work.
    SaveWork,
    /// Restoring saved work.
    RestoreWork,
    /// Finishing local work.
    QueueDrain,
    /// Handing off queue.
    QueueTransfer,
    /// Reach boxd and take back the machines placed agents had.
    Connect,
    /// Hand the owner's plan secrets to boxd.
    Plans,
    /// Hand the project's GitHub token to boxd.
    Repo,
    /// Find or build the project snapshot.
    Snapshot,
    /// Check the org has room for another machine.
    Quota,
    /// Create the machine.
    Create,
    /// Set its bot protection and hibernation backstop.
    Configure,
    /// Give its node the hub's tokens.
    Claim,
    /// Confirm the node can serve its role, such as handling turns or owning the queue.
    Readiness,
    /// Bring the project files up to date on it.
    SyncFiles,
    /// Give its node the agent's record.
    ImportRecord,
    /// Wake a sleeping machine.
    Wake,
    /// Stop the agent writing on its node.
    Seal,
    /// Copy what the node wrote back here.
    CopyRecord,
    /// Apply the machine's changes to the project folder.
    PullChanges,
    /// Destroy the machine.
    Destroy,
    /// See whether the node runs the hub's aura build, and may be
    /// updated now.
    CheckVersion,
    /// Send the hub's cloud build to the machine.
    UploadBuild,
    /// Check the new build starts on the machine.
    CheckBuild,
    /// Put the new build in place.
    InstallBuild,
    /// Restart the node on the new build.
    RestartNode,
    /// Give the restarted node the hub's tokens again.
    Reclaim,
    /// Attach to the turn its machine runs, or collect the reply of one
    /// that ended meanwhile.
    Reattach,
    /// Make, finish or check the user's cloud hub (`hub_host::activate`),
    /// when a coordinator's switch is flipped to the cloud.
    CloudHub,
}

impl BootStage {
    /// Stable key, for matching updates to a stage.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::CheckPlacement => "check_placement",
            Self::SaveWork => "save_work",
            Self::RestoreWork => "restore_work",
            Self::QueueDrain => "queue_drain",
            Self::QueueTransfer => "queue_transfer",
            Self::Connect => "connect",
            Self::Plans => "plans",
            Self::Repo => "repo",
            Self::Snapshot => "snapshot",
            Self::Quota => "quota",
            Self::Create => "create",
            Self::Configure => "configure",
            Self::Claim => "claim",
            Self::Readiness => "readiness",
            Self::SyncFiles => "sync_files",
            Self::ImportRecord => "import_record",
            Self::Wake => "wake",
            Self::Seal => "seal",
            Self::CopyRecord => "copy_record",
            Self::PullChanges => "pull_changes",
            Self::Destroy => "destroy",
            Self::CheckVersion => "check_version",
            Self::UploadBuild => "upload_build",
            Self::CheckBuild => "check_build",
            Self::InstallBuild => "install_build",
            Self::RestartNode => "restart_node",
            Self::Reclaim => "reclaim",
            Self::Reattach => "reattach",
            Self::CloudHub => "cloud_hub",
        }
    }

    /// What the stage does, for the checklist.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::CheckPlacement => "Checking for an existing machine",
            Self::SaveWork => "Saving local work",
            Self::RestoreWork => "Restoring saved work",
            Self::QueueDrain => "Finishing local work",
            Self::QueueTransfer => "Handing off queue",
            Self::Connect => "Connecting to boxd",
            Self::Plans => "Selecting model access",
            Self::Repo => "Sharing GitHub access",
            Self::Snapshot => "Preparing project snapshot",
            Self::Quota => "Checking machine quota",
            Self::Create => "Creating machine",
            Self::Configure => "Configuring machine",
            Self::Claim => "Claiming aura node",
            Self::Readiness => "Checking VM readiness",
            Self::SyncFiles => "Syncing project files",
            Self::ImportRecord => "Importing agent record",
            Self::Wake => "Waking machine",
            Self::Seal => "Sealing agent on its node",
            Self::CopyRecord => "Copying record back",
            Self::PullChanges => "Pulling changes",
            Self::Destroy => "Destroying machine",
            Self::CheckVersion => "Checking its aura version",
            Self::UploadBuild => "Uploading build",
            Self::CheckBuild => "Checking the build starts",
            Self::InstallBuild => "Installing build",
            Self::RestartNode => "Restarting node",
            Self::Reclaim => "Claiming node again",
            Self::Reattach => "Reattaching to its turn",
            Self::CloudHub => "Connecting to your hub",
        }
    }
}

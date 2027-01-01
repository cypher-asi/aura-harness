//! What waits on the user or the host: tool approvals, confirmations
//! asked for with `y`, and requests the event loop has not taken yet.

use std::collections::VecDeque;
use std::path::PathBuf;

use super::context_menu::AgentAction;
use super::file_links::FileLinkState;
use super::remote_files::PendingFile;
use super::{PendingApproval, WorkspaceMove};

/// Things waiting on the user or the host.
#[derive(Debug, Default)]
pub(crate) struct Pending {
    /// Chat videos awaiting one matching reply before opening in the player.
    pub(crate) videos: std::collections::HashSet<String>,
    /// Identity of the latest external Queue click; unsolicited replies do not open pages.
    pub(crate) queue_page: Option<String>,
    /// Calls waiting for an answer, oldest first; the front one is shown.
    /// Calls of one turn ask together, so one prompt must not replace
    /// another.
    pub(crate) approvals: VecDeque<PendingApproval>,
    /// Browser sign-in that also accepts a Grok authorization code.
    pub(crate) grok: super::profile::grok::SignIn,
    /// Cloud model to select once the in-chat login completes
    pub(crate) model: Option<String>,
    /// Agent (hex id) whose queue the last key put a message in. The next
    /// key, if it is Enter on an empty prompt, sends that message now even
    /// before the event loop's `SetQueue` shows it, and whatever panel has
    /// the keys; any other key clears it.
    pub(crate) just_queued: Option<String>,
    /// File to open in the editor before the next frame
    pub(crate) editor_request: Option<PathBuf>,
    /// Temp file holding the input while Ctrl+G has it in the editor
    pub(crate) input_editor_file: Option<PathBuf>,
    /// Permanent agent waiting for `y` to confirm its deletion
    pub(crate) delete: Option<String>,
    /// Agent whose project waits for `y` to confirm removing it
    pub(crate) remove_project: Option<String>,
    /// The channel edit last sent, opened again should the session
    /// refuse its slug (`channel_form::app`)
    pub(crate) sent_channel_edit: Option<Box<super::channel_form::ChannelForm>>,
    /// Id of the channel waiting for `y` to be archived
    pub(crate) archive_channel: Option<String>,
    /// Id of the channel whose merge queue history waits for `y` to be
    /// cleared
    pub(crate) clear_queue_history: Option<String>,
    /// Id of the channel whose move of its merges to the cloud waits for
    /// `y` to stop the merge landing here, or another key to let it end
    pub(crate) runner_move: Option<String>,
    /// A move to another workspace the menu asked for, until the host
    /// takes it
    pub(crate) workspace_move: Option<WorkspaceMove>,
    /// Agent and queued message waiting for `y` to confirm deletion
    pub(crate) delete_queued: Option<(String, u64)>,
    /// An agent's Stop or Archive, from its menu, waiting for `y`, with
    /// the agent's id
    pub(crate) agent_action: Option<(AgentAction, String)>,
    /// Process waiting for `y` to confirm killing it
    pub(crate) kill: Option<String>,
    /// Node to select once the requested graph loads.
    pub(crate) graph_node: Option<String>,
    /// A file asked of the active agent's machine, shown once read
    pub(crate) file: Option<PendingFile>,
    /// File links looked up past their plain reading: the list of files,
    /// a link waiting on it and the files a menu offers
    pub(crate) file_link: FileLinkState,
}

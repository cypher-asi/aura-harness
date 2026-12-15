//! The rig transfer tests run in: a session with a workspace, an
//! advancing fake keeping its parts and outputs in a [`MemoryMover`],
//! and the ends of transfers as they are told.

use super::support::{session, transfers, TOKEN};
use crate::render_network::fake::FakeRender;
use crate::render_network::transfer::{MemoryMover, TransferEnd, TransferNotifier};
use crate::render_network::RenderSession;
use std::sync::Arc;
use std::time::Duration;

/// What a transfer test runs with.
pub(super) struct Rig {
    pub(super) session: RenderSession,
    pub(super) fake: Arc<FakeRender>,
    pub(super) store: Arc<MemoryMover>,
    pub(super) workspace: tempfile::TempDir,
    ends: tokio::sync::mpsc::UnboundedReceiver<TransferEnd>,
}

struct Ends(tokio::sync::mpsc::UnboundedSender<TransferEnd>);

impl TransferNotifier for Ends {
    fn ended(&self, end: &TransferEnd) {
        let _ = self.0.send(end.clone());
    }
}

/// A rig on an advancing fake planning 40-byte parts, with `free`
/// bytes on disk (`None`: unknown).
pub(super) fn rig(free: Option<u64>) -> Rig {
    let store = Arc::new(MemoryMover::new());
    let fake = Arc::new(
        FakeRender::new(TOKEN)
            .advancing()
            .with_store(Arc::clone(&store), 40),
    );
    let mut session = session(&fake);
    let workspace = tempfile::tempdir().unwrap();
    session.workspace = Some(workspace.path().to_path_buf());
    session.transfers = transfers(Arc::clone(&store), free);
    let (tx, ends) = tokio::sync::mpsc::unbounded_channel();
    session.transfers.set_notifier(Arc::new(Ends(tx)));
    Rig {
        session,
        fake,
        store,
        workspace,
        ends,
    }
}

impl Rig {
    /// Write `bytes` at `path` in the workspace.
    pub(super) fn write(&self, path: &str, bytes: &[u8]) {
        let path = self.workspace.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    /// The next transfer to end, within 5 seconds; checked to hold no
    /// part of the token.
    pub(super) async fn ended(&mut self) -> TransferEnd {
        let end = tokio::time::timeout(Duration::from_secs(5), self.ends.recv())
            .await
            .expect("a transfer should end")
            .expect("the notifier is kept");
        assert!(!end.summary.contains(&TOKEN[5..]), "{}", end.summary);
        end
    }
}

/// A packed Cycles scene: a `.blend` and a texture in a folder.
pub(super) fn cycles_zip() -> Vec<u8> {
    crate::render_network::transfer::zip_testing::zip_bytes(
        &[
            ("shot.blend", b"BLENDER-v400"),
            ("textures/wood.png", b"png"),
        ],
        false,
    )
}

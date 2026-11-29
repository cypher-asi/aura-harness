//! A builder boxd answers for while it is still pending is waited for
//! before its first step, instead of failing it as `wake timed out`.

use super::tests::{builder, project};
use crate::boot::{BootEvent, BootReporter};
use crate::fake::FakeProvider;

#[tokio::test]
async fn a_pending_builder_is_waited_for_then_builds() {
    let dir = project();
    let home = tempfile::tempdir().expect("home");
    let fake = FakeProvider::new();
    fake.boot_slowly(3);
    let (builder, _) = builder(&fake, home.path());
    let (boot, mut events) = BootReporter::channel();
    builder
        .ensure_project_reported("p1", dir.path(), None, false, &boot)
        .await
        .expect("built once its builders were up");
    drop(boot);
    let mut waited = false;
    while let Some(event) = events.recv().await {
        if let BootEvent::Log { line, .. } = event {
            waited |= line.contains("still pending; waiting for it to run");
        }
    }
    assert!(waited, "the wait shows");
    assert!(
        !fake
            .calls()
            .iter()
            .any(|c| c.starts_with("Exec(") && c.contains("still pending")),
        "{:?}",
        fake.calls()
    );
    assert_eq!(fake.calls_matching("SaveSnapshot(").len(), 2);
}

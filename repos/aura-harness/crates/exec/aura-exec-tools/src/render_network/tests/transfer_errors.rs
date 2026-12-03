//! Transfers that are refused or fail: each says why, none carries the
//! token or a signed URL, and a refused one leaves nothing running.

use super::rig::*;
use super::support::*;
use crate::render_network::api::{JobState, Renderer};
use crate::render_network::transfer::{
    zip_testing::zip_bytes, MoveError, OutputFile, TransferKind, TransferLimits,
};
use crate::render_network::{AccessToken, RenderOp};
use serde_json::json;

#[tokio::test]
async fn no_workspace_means_no_transfers() {
    let mut rig = rig(None);
    rig.session.workspace = None;
    for (op, args) in [
        (RenderOp::UploadScene, json!({"path": "shot.zip"})),
        (RenderOp::DownloadOutputs, json!({"job_id": "job-1"})),
    ] {
        let error = call_err(&rig.session, op, args).await;
        assert!(error.contains("has no workspace"), "{error}");
    }
}

#[tokio::test]
async fn a_rejected_token_starts_nothing() {
    let mut rig = rig(None);
    rig.write("shot.zip", &cycles_zip());
    rig.session.token = AccessToken::new("rndr_some_other_token").unwrap();
    let error = call_err(
        &rig.session,
        RenderOp::UploadScene,
        json!({"path": "shot.zip"}),
    )
    .await;
    assert!(
        error.contains("rejected the access token (HTTP 401)"),
        "{error}"
    );
    assert!(
        rig.session.transfers.of_agent(AGENT).is_empty(),
        "abandoned, not failed"
    );
    assert_eq!(rig.store.puts(), 0);
}

#[tokio::test]
async fn archives_are_checked_inside_the_workspace_before_render_is_asked() {
    let rig = rig(None);
    rig.write(
        "nested.zip",
        &zip_bytes(&[("project/shot.blend", b"x")], false),
    );
    rig.write("shot.blend", b"BLENDER");
    let cases = [
        (
            json!({"path": "nested.zip"}),
            "no .blend, .orbx or .c4d at its top level",
        ),
        (json!({"path": "shot.blend"}), "a .zip or an .orbx"),
        (
            json!({"path": "../outside.zip"}),
            "outside the agent's workspace",
        ),
        (
            json!({"path": "/etc/passwd"}),
            "outside the agent's workspace",
        ),
        (json!({"path": "missing.zip"}), "doesn't exist"),
        (
            json!({"path": "nested.zip", "renderer": "maya"}),
            "cycles, octane or redshift",
        ),
    ];
    for (args, expected) in cases {
        let error = call_err(&rig.session, RenderOp::UploadScene, args.clone()).await;
        assert!(error.contains(expected), "{args}: {error}");
    }
    assert_eq!(
        rig.fake.count(crate::render_network::ApiCall::StartUpload),
        0
    );
}

#[tokio::test]
async fn an_upload_over_the_size_limit_is_refused() {
    let mut rig = rig(None);
    rig.write("shot.zip", &cycles_zip());
    rig.session.transfer_limits = TransferLimits {
        max_upload_bytes: 10,
        ..TransferLimits::default()
    };
    let error = call_err(
        &rig.session,
        RenderOp::UploadScene,
        json!({"path": "shot.zip"}),
    )
    .await;
    assert!(error.contains("max_upload_gb"), "{error}");
}

#[tokio::test]
async fn an_upload_whose_retries_run_out_fails_and_is_told() {
    let mut rig = rig(None);
    rig.write("shot.zip", &cycles_zip());
    rig.store
        .fail_puts(vec![MoveError::Server { status: 500 }; 4]);
    call_ok(
        &rig.session,
        RenderOp::UploadScene,
        json!({"path": "shot.zip"}),
    )
    .await;
    let end = rig.ended().await;
    assert!(!end.ok && end.kind == TransferKind::Upload);
    let parts = cycles_zip().len().div_ceil(40);
    let expected = format!("part 1 of {parts} failed after 4 tries");
    assert!(end.summary.contains(&expected), "{}", end.summary);
    assert!(rig.fake.scenes().is_empty(), "never finished");
}

#[tokio::test]
async fn a_download_needs_a_known_job_and_plain_file_names() {
    let rig = rig(None);
    let error = call_err(
        &rig.session,
        RenderOp::DownloadOutputs,
        json!({"job_id": "job-404"}),
    )
    .await;
    assert!(error.contains("job job-404 not found"), "{error}");

    let rig = rig_with_outputs(None, "../../evil.sh", Some(4));
    let error = call_err(
        &rig.session,
        RenderOp::DownloadOutputs,
        json!({"job_id": "job-x"}),
    )
    .await;
    assert!(error.contains("isn't a plain file name"), "{error}");
    assert!(error.contains("unexpected response"), "{error}");
}

/// A rig whose fake has job `job-x` with one approved output `name`.
fn rig_with_outputs(free: Option<u64>, name: &str, size: Option<u64>) -> Rig {
    let mut rig = rig(free);
    let fake = crate::render_network::fake::FakeRender::new(TOKEN)
        .with_job(job("job-x", JobState::Finished, None))
        .with_outputs(
            "job-x",
            vec![OutputFile {
                name: name.to_string(),
                size,
                url: "mem://render/outputs/job-x/f".to_string(),
                frame: Some(1),
                approved: true,
            }],
        );
    let fake = std::sync::Arc::new(fake);
    rig.session.api = fake.clone() as std::sync::Arc<dyn crate::render_network::RenderApi>;
    rig.fake = fake;
    rig
}

#[tokio::test]
async fn a_download_too_big_for_the_limit_or_the_disk_is_refused() {
    let rig = rig_with_outputs(Some(1_000), "f.exr", Some(2_000));
    let error = call_err(
        &rig.session,
        RenderOp::DownloadOutputs,
        json!({"job_id": "job-x"}),
    )
    .await;
    assert!(error.contains("2200 bytes free"), "{error}");

    let mut rig = rig_with_outputs(None, "f.exr", Some(2_000));
    rig.session.transfer_limits.max_download_bytes = 1_000;
    let error = call_err(
        &rig.session,
        RenderOp::DownloadOutputs,
        json!({"job_id": "job-x"}),
    )
    .await;
    assert!(error.contains("max_download_gb"), "{error}");
    assert!(rig.session.transfers.of_agent(AGENT).is_empty());
}

#[tokio::test]
async fn the_transfer_caps_are_checked_before_render_is_asked() {
    let rig = rig(None);
    rig.write("shot.zip", &cycles_zip());
    let held: Vec<_> = (0..2)
        .map(|n| {
            rig.session
                .transfers
                .begin(
                    AGENT,
                    TransferKind::Download,
                    &format!("job {n}"),
                    (None, None),
                )
                .unwrap()
        })
        .collect();
    let error = call_err(
        &rig.session,
        RenderOp::UploadScene,
        json!({"path": "shot.zip"}),
    )
    .await;
    assert!(error.contains("2 transfers are already running"), "{error}");
    assert!(error.contains("Nothing was sent"), "{error}");
    assert_eq!(
        rig.fake.count(crate::render_network::ApiCall::StartUpload),
        0
    );
    drop(held);
}

#[tokio::test]
async fn an_orbx_goes_up_as_octane_and_status_finds_one_transfer() {
    let mut rig = rig(None);
    rig.write("scene.orbx", b"orbx-package");
    let started = call_ok(
        &rig.session,
        RenderOp::UploadScene,
        json!({"path": "scene.orbx", "name": "Hero shot"}),
    )
    .await;
    assert_eq!(started["renderer"], "octane");
    assert!(rig.ended().await.ok);
    assert_eq!(rig.fake.scenes()[0].renderer, Some(Renderer::Octane));
    assert_eq!(rig.fake.scenes()[0].name, "Hero shot");

    let id = started["transfer_id"].as_str().unwrap();
    let one = call_ok(
        &rig.session,
        RenderOp::TransferStatus,
        json!({"transfer_id": id}),
    )
    .await;
    assert_eq!(one["transfers"].as_array().unwrap().len(), 1);
    let none = call_err(
        &rig.session,
        RenderOp::TransferStatus,
        json!({"transfer_id": "tr-99"}),
    )
    .await;
    assert!(none.contains("not found"), "{none}");
}

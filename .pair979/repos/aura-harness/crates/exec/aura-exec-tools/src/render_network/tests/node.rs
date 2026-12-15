//! Phase R4: a cloud machine's transfers, its half ([`node`]) talking to
//! the hub's half (a session marked from the cloud) through a
//! [`HubLink`]. Bytes go between the machine and the stand-in store; the
//! hub only plans and finishes.

use super::rig::*;
use super::support::*;
use crate::render_network::fake::FakeRender;
use crate::render_network::node::{self, HubLink, NodeCall};
use crate::render_network::transfer::{OutputFile, TransferLimits};
use crate::render_network::{RenderApi, RenderOp, RenderSession};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

/// The hub as a machine reaches it: `op` run by a session from the cloud,
/// every argument it was sent kept.
struct Hub {
    session: RenderSession,
    op: RenderOp,
    sent: Arc<Mutex<Vec<Value>>>,
}

#[async_trait]
impl HubLink for Hub {
    async fn ask(&self, args: Value) -> Result<Value, String> {
        self.sent.lock().unwrap().push(args.clone());
        self.session
            .call(self.op, &args)
            .await
            .map_err(|e| e.to_string())
    }
}

/// The hub's session for `rig` (from the cloud, no workspace), and a
/// call of `op` from the machine, whose workspace and transfers are the
/// rig's.
fn machine(rig: &Rig, op: RenderOp) -> (NodeCall, Arc<Mutex<Vec<Value>>>) {
    let mut hub = rig.session.clone();
    hub.from_cloud = true;
    hub.workspace = None;
    let sent = Arc::default();
    let link = Hub {
        session: hub,
        op,
        sent: Arc::clone(&sent),
    };
    let call = NodeCall {
        link: Arc::new(link),
        transfers: Arc::clone(&rig.session.transfers),
        agent: AGENT.to_string(),
        workspace: rig.workspace.path().to_path_buf(),
    };
    (call, sent)
}

fn hub(rig: &Rig) -> RenderSession {
    let mut hub = rig.session.clone();
    hub.from_cloud = true;
    hub.workspace = None;
    hub
}

#[tokio::test]
async fn a_machine_uploads_and_downloads_with_the_hub_only_planning() {
    let mut rig = rig(None);
    let zip = cycles_zip();
    rig.write("shot.zip", &zip);
    let (upload, sent) = machine(&rig, RenderOp::UploadScene);
    let started = node::upload(upload, &json!({"path": "shot.zip"}))
        .await
        .unwrap();
    assert_eq!(started["bytes"], zip.len());
    let end = rig.ended().await;
    assert!(end.ok && end.summary.contains("scene-1"), "{}", end.summary);
    let steps: Vec<Value> = sent
        .lock()
        .unwrap()
        .iter()
        .map(|a| a["node"]["step"].clone())
        .collect();
    assert_eq!(steps, [json!("plan"), json!("finish")]);
    assert!(
        sent.lock().unwrap().iter().all(|a| a.get("path").is_none()),
        "the machine's paths stay on the machine"
    );

    // Spending runs on the hub, as for any cloud call.
    let hub = hub(&rig);
    let job = json!({"scene_id": "scene-1", "tier": "economy", "first_frame": 1,
                     "last_frame": 2, "seconds_per_frame": 36});
    hub.call(RenderOp::CreateJob, &job).await.unwrap();
    for _ in 0..2 {
        hub.call(RenderOp::JobStatus, &json!({"job_id": "job-1"}))
            .await
            .unwrap();
    }
    let all = json!({"job_id": "job-1", "frames": "all"});
    hub.call(RenderOp::ApproveFrames, &all).await.unwrap();

    let (download, _) = machine(&rig, RenderOp::DownloadOutputs);
    let started = node::download(download, &json!({"job_id": "job-1"}))
        .await
        .unwrap();
    assert_eq!(started["files"], 2);
    assert!(rig.ended().await.ok);
    let frame = rig.workspace.path().join("renders/job-1/frame_0002.png");
    assert_eq!(std::fs::read(frame).unwrap(), b"job-1:2");
    let status = node::status(&rig.session.transfers, AGENT, &json!({})).unwrap();
    assert_eq!(status["transfers"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn a_machine_without_steps_is_told_to_update_and_steps_stay_off_local_calls() {
    let rig = rig(None);
    let hub = hub(&rig);
    for op in [RenderOp::UploadScene, RenderOp::DownloadOutputs] {
        let args = json!({"path": "shot.zip", "job_id": "job-1"});
        let error = hub.call(op, &args).await.unwrap_err().to_string();
        assert!(error.contains("Update this machine's aura"), "{error}");
    }
    let error = hub
        .call(RenderOp::TransferStatus, &json!({}))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("runs on the machine"), "{error}");

    let local = json!({"path": "shot.zip", "node": {"step": "plan"}});
    let error = rig
        .session
        .call(RenderOp::UploadScene, &local)
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("only from cloud machines"),
        "{error}"
    );
}

#[tokio::test]
async fn the_hub_s_upload_limit_holds_for_machines() {
    let mut rig = rig(None);
    rig.write("shot.zip", &cycles_zip());
    rig.session.transfer_limits = TransferLimits {
        max_upload_bytes: 10,
        ..TransferLimits::default()
    };
    let (upload, _) = machine(&rig, RenderOp::UploadScene);
    let error = node::upload(upload, &json!({"path": "shot.zip"}))
        .await
        .unwrap_err();
    assert!(error.contains("max_upload_gb"), "{error}");
    assert!(
        rig.session.transfers.of_agent(AGENT).is_empty(),
        "nothing left running"
    );
    assert!(rig.fake.scenes().is_empty());
}

#[tokio::test]
async fn a_long_job_s_files_come_to_the_machine_in_pages() {
    let mut rig = rig(None);
    let files: Vec<OutputFile> = (1..=450)
        .map(|frame| {
            let name = format!("f{frame:04}.png");
            let url = format!("mem://render/outputs/job-x/{name}");
            rig.store.seed(&url, vec![1]);
            OutputFile {
                name,
                size: Some(1),
                url,
                frame: Some(frame),
                approved: true,
            }
        })
        .collect();
    let fake = FakeRender::new(TOKEN)
        .with_job(job(
            "job-x",
            crate::render_network::JobState::Finished,
            None,
        ))
        .with_outputs("job-x", files);
    rig.session.api = Arc::new(fake) as Arc<dyn RenderApi>;
    let (download, sent) = machine(&rig, RenderOp::DownloadOutputs);
    let started = node::download(download, &json!({"job_id": "job-x"}))
        .await
        .unwrap();
    assert_eq!(started["files"], 450);
    let offsets: Vec<Value> = sent
        .lock()
        .unwrap()
        .iter()
        .map(|a| a["node"]["offset"].clone())
        .collect();
    assert_eq!(offsets, [json!(0), json!(200), json!(400)]);
    assert!(rig.ended().await.ok);
    assert!(rig
        .workspace
        .path()
        .join("renders/job-x/f0450.png")
        .exists());
}

#[tokio::test]
async fn without_a_hub_answer_nothing_starts() {
    struct Closed;
    #[async_trait]
    impl HubLink for Closed {
        async fn ask(&self, _args: Value) -> Result<Value, String> {
            Err("no link to the app (hub)".to_string())
        }
    }
    let rig = rig(None);
    rig.write("shot.zip", &cycles_zip());
    let call = NodeCall {
        link: Arc::new(Closed),
        transfers: Arc::clone(&rig.session.transfers),
        agent: AGENT.to_string(),
        workspace: rig.workspace.path().to_path_buf(),
    };
    let error = node::upload(call.clone(), &json!({"path": "shot.zip"}))
        .await
        .unwrap_err();
    assert!(error.contains("no link"), "{error}");
    let error = node::download(call, &json!({"job_id": "job-1"}))
        .await
        .unwrap_err();
    assert!(error.contains("no link"), "{error}");
    assert!(rig.session.transfers.of_agent(AGENT).is_empty());
}

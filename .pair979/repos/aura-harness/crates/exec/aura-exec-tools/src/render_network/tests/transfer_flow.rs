//! A scene's whole trip through the stand-in: upload, submit, poll,
//! approve, download. Nothing reaches Render.

use super::rig::*;
use super::support::*;
use crate::render_network::transfer::MoveError;
use crate::render_network::{ApiCall, RenderOp};
use serde_json::{json, Value};

/// Poll `job_id` until it reaches `state`, at most 5 reads.
async fn poll_until(rig: &Rig, job_id: &str, state: &str) -> Value {
    for _ in 0..5 {
        let answer = call_ok(&rig.session, RenderOp::JobStatus, json!({"job_id": job_id})).await;
        if answer["job"]["state"] == state {
            return answer;
        }
    }
    panic!("job {job_id} never reached {state}");
}

/// Upload `scenes/shot.zip`, checked, planned in 40-byte parts and sent
/// in the background, and check what arrived.
async fn upload_shot(rig: &mut Rig) {
    let zip = cycles_zip();
    rig.write("scenes/shot.zip", &zip);
    let started = call_ok(
        &rig.session,
        RenderOp::UploadScene,
        json!({"path": "scenes/shot.zip"}),
    )
    .await;
    let parts = zip.len().div_ceil(40);
    assert_eq!(started["renderer"], "cycles");
    assert_eq!(
        (started["bytes"].clone(), started["parts"].clone()),
        (json!(zip.len()), json!(parts))
    );
    let end = rig.ended().await;
    assert!(end.ok, "{}", end.summary);
    assert!(end.summary.contains("as scene scene-1"), "{}", end.summary);
    let scene = &rig.fake.scenes()[0];
    assert!(scene.ready && scene.name == "shot.zip");
    let sent: Vec<u8> = (1..=parts)
        .flat_map(|n| {
            let url = format!("mem://render/uploads/up-1/part-{n}");
            rig.store.object(&url).unwrap()
        })
        .collect();
    assert_eq!(sent, zip, "the parts put together are the archive");
    let status = call_ok(&rig.session, RenderOp::TransferStatus, json!({})).await;
    assert_eq!(status["transfers"][0]["state"], "done");
    assert_eq!(status["transfers"][0]["result"]["scene"]["id"], "scene-1");
}

/// Submit frames `first..=last` of `scene_id` within the limits, and
/// poll until they are rendered.
async fn render(rig: &Rig, scene_id: &str, (first, last): (u32, u32)) {
    let job = json!({"scene_id": scene_id, "tier": "economy", "first_frame": first,
                     "last_frame": last, "seconds_per_frame": 36});
    let created = call_ok(&rig.session, RenderOp::CreateJob, job).await;
    assert_eq!(created["job"]["id"], "job-1");
    let rendered = poll_until(rig, "job-1", "awaiting_approval").await;
    assert_eq!(rendered["created_by_aura"], true);
    assert_eq!(rendered["job"]["frames_done"], last - first + 1);
}

async fn download(rig: &Rig) -> Value {
    call_ok(
        &rig.session,
        RenderOp::DownloadOutputs,
        json!({"job_id": "job-1"}),
    )
    .await
}

#[tokio::test]
async fn a_scene_goes_up_renders_and_its_frames_come_back() {
    let mut rig = rig(Some(1_000_000));
    upload_shot(&mut rig).await;
    render(&rig, "scene-1", (1, 3)).await;

    let early = call_err(
        &rig.session,
        RenderOp::DownloadOutputs,
        json!({"job_id": "job-1"}),
    )
    .await;
    assert!(early.contains("3 wait for approval"), "{early}");
    let all = json!({"job_id": "job-1", "frames": "all"});
    call_ok(&rig.session, RenderOp::ApproveFrames, all).await;
    poll_until(&rig, "job-1", "finished").await;

    let started = download(&rig).await;
    assert_eq!(
        (started["files"].clone(), started["to"].clone()),
        (json!(3), json!("renders/job-1/"))
    );
    let end = rig.ended().await;
    assert!(
        end.ok && end.summary.contains("downloaded 3 frames"),
        "{}",
        end.summary
    );
    let frames = rig.workspace.path().join("renders/job-1");
    for frame in 1..=3 {
        let bytes = std::fs::read(frames.join(format!("frame_{frame:04}.png"))).unwrap();
        assert_eq!(bytes, format!("job-1:{frame}").into_bytes());
    }

    // Again: every frame is there, so no transfer starts.
    let again = download(&rig).await;
    assert_eq!(
        (again["transfer_id"].clone(), again["already_there"].clone()),
        (Value::Null, json!(3))
    );
    let rows = rig.session.ledger.rows().await.unwrap();
    assert_eq!((rows.len(), rows[0].job_id.as_str()), (1, "job-1"));
    assert_eq!(rig.fake.count(ApiCall::JobOutputs), 3);
}

#[tokio::test]
async fn a_failed_download_resumes_without_fetching_frames_again() {
    let mut rig = rig(None);
    render(&rig, "scene-9", (1, 4)).await;
    let three = json!({"job_id": "job-1", "frames": [1, 2, 3]});
    call_ok(&rig.session, RenderOp::ApproveFrames, three).await;

    // Frame 2's link has expired: frame 1 stays, the rest wait.
    rig.store.fail_get_of(
        "mem://render/outputs/job-1/frame_0002.png",
        MoveError::Expired { status: 403 },
    );
    let first = download(&rig).await;
    assert_eq!(
        (
            first["files"].clone(),
            first["waiting_for_approval"].clone()
        ),
        (json!(3), json!(1))
    );
    let end = rig.ended().await;
    assert!(
        !end.ok && end.summary.contains("expired"),
        "{}",
        end.summary
    );
    let frames = rig.workspace.path().join("renders/job-1");
    assert!(frames.join("frame_0001.png").exists());

    let second = download(&rig).await;
    assert_eq!(
        (second["files"].clone(), second["already_there"].clone()),
        (json!(2), json!(1))
    );
    assert!(rig.ended().await.ok);
    assert!(frames.join("frame_0003.png").exists());
    assert!(
        !frames.join("frame_0004.png").exists(),
        "frame 4 isn't approved"
    );
    assert_eq!(rig.store.gets(), 4, "frame 1 was fetched once");
}

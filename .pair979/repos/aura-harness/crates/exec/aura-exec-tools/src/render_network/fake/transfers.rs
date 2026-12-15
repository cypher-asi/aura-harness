//! The fake's stand-ins for Render's transfer endpoints and job
//! progress.

use super::State;
use crate::render_network::api::{FrameSelection, JobState, Scene};
use crate::render_network::transfer::{
    OutputFile, PartReceipt, UploadPart, UploadPlan, UploadRequest,
};
use crate::render_network::RenderError;

/// Where the fake's presigned URLs point: a [`super::MemoryMover`].
pub(super) const BASE: &str = "mem://render";

impl State {
    /// A plan for `request` in parts of `part_bytes`.
    pub(super) fn plan_upload(&mut self, request: &UploadRequest) -> UploadPlan {
        let upload_id = format!("up-{}", self.uploads.len() + 1);
        let mut parts = Vec::new();
        let mut offset = 0u64;
        while offset < request.size {
            let len = self.part_bytes.min(request.size - offset);
            let number = u32::try_from(parts.len() + 1).unwrap_or(u32::MAX);
            parts.push(UploadPart {
                number,
                url: format!("{BASE}/uploads/{upload_id}/part-{number}"),
                offset,
                len,
            });
            offset += len;
        }
        let plan = UploadPlan { upload_id, parts };
        self.uploads.push((plan.clone(), request.clone()));
        plan
    }

    /// The scene upload `upload_id` makes, once every part's receipt is
    /// given and, with a store, every part is in it.
    pub(super) fn finish_upload(
        &mut self,
        upload_id: &str,
        receipts: &[PartReceipt],
    ) -> Result<Scene, RenderError> {
        let refuse = |detail: String| RenderError::Api {
            call: "finish upload",
            status: 400,
            detail,
        };
        let (plan, request) = self
            .uploads
            .iter()
            .find(|(plan, _)| plan.upload_id == upload_id)
            .cloned()
            .ok_or_else(|| RenderError::NotFound {
                call: "finish upload",
                what: format!("upload {upload_id}"),
            })?;
        let numbers: Vec<u32> = receipts.iter().map(|r| r.number).collect();
        let expected: Vec<u32> = plan.parts.iter().map(|p| p.number).collect();
        if numbers != expected || receipts.iter().any(|r| r.etag.is_empty()) {
            return Err(refuse(
                "receipts don't match the upload's parts".to_string(),
            ));
        }
        if let Some(store) = &self.store {
            let sent: u64 = plan
                .parts
                .iter()
                .filter_map(|part| store.object(&part.url))
                .map(|bytes| bytes.len() as u64)
                .sum();
            if sent != request.size {
                return Err(refuse(format!("{sent} of {} bytes arrived", request.size)));
            }
        }
        let scene = Scene {
            id: format!("scene-{}", self.scenes.len() + 1),
            name: request.name.clone(),
            renderer: Some(request.renderer),
            ready: true,
            targets: Vec::new(),
        };
        self.scenes.push(scene.clone());
        Ok(scene)
    }

    /// Move job `job_id` one step; once rendered, its frames become
    /// outputs.
    pub(super) fn advance(&mut self, job_id: &str) {
        let auto_approve = self
            .created
            .iter()
            .any(|(id, request)| id == job_id && request.auto_approve);
        let Some(job) = self.jobs.iter_mut().find(|job| job.id == job_id) else {
            return;
        };
        job.state = match job.state {
            JobState::Queued => JobState::Rendering,
            JobState::Rendering if auto_approve => JobState::Finished,
            JobState::Rendering => JobState::AwaitingApproval,
            other => other,
        };
        let rendered = matches!(job.state, JobState::AwaitingApproval | JobState::Finished);
        if rendered {
            job.frames_done = job.frames_total;
            job.cost_credits = Some(f64::from(job.frames_total.unwrap_or(0)));
            if !self.outputs.contains_key(job_id) {
                self.render_outputs(job_id, auto_approve);
            }
        }
    }

    /// One PNG per frame of `job_id`, kept in the store when there is one.
    fn render_outputs(&mut self, job_id: &str, approved: bool) {
        let Some((_, request)) = self.created.iter().find(|(id, _)| id == job_id) else {
            return;
        };
        let files: Vec<OutputFile> = (request.frames.first..=request.frames.last)
            .map(|frame| {
                let name = format!("frame_{frame:04}.png");
                let bytes = format!("{job_id}:{frame}").into_bytes();
                let url = format!("{BASE}/outputs/{job_id}/{name}");
                if let Some(store) = &self.store {
                    store.seed(&url, bytes.clone());
                }
                OutputFile {
                    name,
                    size: Some(bytes.len() as u64),
                    url,
                    frame: Some(frame),
                    approved,
                }
            })
            .collect();
        self.outputs.insert(job_id.to_string(), files);
    }

    /// Approve `frames` of `job_id`; once all are, the job is finished.
    pub(super) fn approve(&mut self, job_id: &str, frames: &FrameSelection) {
        let Some(files) = self.outputs.get_mut(job_id) else {
            return;
        };
        for file in files.iter_mut() {
            let picked = match frames {
                FrameSelection::All => true,
                FrameSelection::Frames(list) => file.frame.is_some_and(|f| list.contains(&f)),
            };
            file.approved |= picked;
        }
        let all = files.iter().all(|file| file.approved);
        if let Some(job) = self.jobs.iter_mut().find(|job| job.id == job_id) {
            if all && job.state == JobState::AwaitingApproval {
                job.state = JobState::Finished;
            }
        }
    }
}

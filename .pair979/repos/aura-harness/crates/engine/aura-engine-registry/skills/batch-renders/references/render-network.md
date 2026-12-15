# Render Network jobs (Blender 4.2+ LTS)

Render Network renders Blender Cycles (a ZIP of the packed `.blend`), Octane (an ORBX, or a ZIP holding one) and Redshift (a ZIP of a collected Cinema 4D project), paid in prepaid credits (1 credit = 1 EUR). Nothing else: EEVEE, Unreal, Arnold and V-Ray go to RunPod.

1. **Pack.** Run Blender headless on a copy: `bpy.ops.file.pack_all()`, make paths relative, save; put external caches and image sequences beside the `.blend`, and zip the folder so the `.blend` is at the ZIP's top level. Keep it under the integration's `max_upload_gb` (10 GB by default); a larger scene is usually a packing mistake.
2. **Test a frame from the package.** Unzip it to a fresh folder and render one frame there at the job's settings (`blender -b scene.blend -f 1`). A missing texture shows up now, not after credits are spent.
3. **Upload.** `render_network_upload_scene` with the ZIP's path in your workspace (or an `.orbx`). It checks the archive (a Cycles ZIP needs its `.blend` at the top level) and the size limit, then uploads in the background and returns a transfer id. Follow it with `render_network_transfer_status`; you are told when it ends, and the scene then shows in `render_network_list_scenes`. Uploading spends nothing.
4. **Estimate.** Time that frame, then run `render_network_estimate` (OctaneBench score × hours per frame × frames × the tier's rate). Say the estimate in credits, the frames and the tier before submitting anything.
5. **Stay within the limits.** The integration refuses a job over `max_credits_per_job`, the month's `max_credits_per_month`, `max_frames_per_job`, its tiers, GPUs or VRAM, at every approval level. Ask the user before anything over them, and never split a job to get under them. Rendered frames are billed even when a job is cancelled.
6. **Follow, approve and download.** Follow the job with `render_network_job_status`. With auto-approve off, check finished frames before `render_network_approve_frames`: approval may be what charges. Then `render_network_download_outputs` fetches the approved frames into `renders/<job id>/` in the background; it is refused when they would pass `max_download_gb` or the free disk. A failed download run again skips frames already there. On a cloud machine no message comes when a transfer ends: poll `render_network_transfer_status` until it is done.

### Assisted mode
When only `render_network_estimate` is offered (Render's API isn't open to aura yet) or the user prefers to submit, do steps 1, 2 and 4 and stop there. Write a note in the workspace, `renders/RENDER-NETWORK.md`, saying:
- which file to upload (its path and size) and the renderer;
- the job settings: frame range, resolution, output format, tier, GPUs and minimum VRAM;
- the estimate in credits, and how it was worked out;
- where to put the frames once they are downloaded (`renders/<shot>/`).

The user uploads and submits in Render's web app (render.x.io) or the Render Network Manager. Never ask for their OTOY password or a token to do it for them.

# Render Network jobs (Blender 4.2+ LTS)

Render Network renders Blender Cycles (a ZIP of the packed `.blend`), Octane (an ORBX, or a ZIP holding one) and Redshift (a ZIP of a collected Cinema 4D project), paid in prepaid credits (1 credit = 1 EUR). Nothing else: EEVEE, Unreal, Arnold and V-Ray go to RunPod.

1. **Pack.** Run Blender headless on a copy: `bpy.ops.file.pack_all()`, make paths relative, save; put external caches and image sequences beside the `.blend`, and zip the folder so the `.blend` is at the ZIP's top level. Keep it under the integration's `max_upload_gb` (10 GB by default); a larger scene is usually a packing mistake.
2. **Test a frame from the package.** Unzip it to a fresh folder and render one frame there at the job's settings (`blender -b scene.blend -f 1`). A missing texture shows up now, not after credits are spent.
3. **Estimate.** Time that frame, then run `render_network_estimate` (OctaneBench score × hours per frame × frames × the tier's rate). Say the estimate in credits, the frames and the tier before submitting anything.
4. **Stay within the limits.** The integration refuses a job over `max_credits_per_job`, the month's `max_credits_per_month`, `max_frames_per_job`, its tiers, GPUs or VRAM, at every approval level. Ask the user before anything over them, and never split a job to get under them. Rendered frames are billed even when a job is cancelled.
5. **Approve and download.** With auto-approve off, check finished frames before `render_network_approve_frames`: approval may be what charges. Frames go to `renders/<job id>/` in the workspace.

### Assisted mode
When only `render_network_estimate` is offered (Render's API isn't open to aura yet) or the user prefers to submit, do steps 1 to 3 and stop there. Write a note in the workspace, `renders/RENDER-NETWORK.md`, saying:
- which file to upload (its path and size) and the renderer;
- the job settings: frame range, resolution, output format, tier, GPUs and minimum VRAM;
- the estimate in credits, and how it was worked out;
- where to put the frames once they are downloaded (`renders/<shot>/`).

The user uploads and submits in Render's web app (render.x.io) or the Render Network Manager. Never ask for their OTOY password or a token to do it for them.

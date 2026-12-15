---
name: batch-renders
description: "Load when rendering animations, many shots or many files headless: Blender's command line, frame ranges and output paths, resuming, splitting across machines, Render Network jobs (packing, test frame, estimate, approval, download, assisted mode), and renting GPUs on RunPod within their spending limits. Blender 4.2+ LTS."
---
# Batch renders (Blender 4.2+ LTS)

## Command line
```
blender -b shot.blend -o /renders/shot010/frame_#### -F PNG -s 1 -e 240 -a
blender -b shot.blend -o //out/still -f 1             # one frame
blender -b shot.blend -E CYCLES -t 0 -a -- --cycles-device OPTIX
```
- Order matters: options apply to what follows, and `-a` / `-f` render at that point, so put `-o`, `-F`, `-s`, `-e`, `-E` before them.
- `####` in the output path is the zero-padded frame number. Render image sequences, never a movie file directly: a crash then costs one frame, and frames can be re-rendered or split across machines.
- `--cycles-device CPU|CUDA|OPTIX|HIP|ONEAPI|METAL` (after `--`) picks the Cycles device for this run; `-t 0` uses every CPU thread.
- Skip frames already done: set `scene.render.use_overwrite = False` and `use_placeholder = True`, so several machines can share one output folder and a rerun resumes.

## Many shots or files
`references/render_queue.py` (plain Python, no bpy) renders a list of `.blend` files, or a frame range split into chunks, one Blender process each, and reports per job:
```
python3 references/render_queue.py --blender blender --out /renders/{stem}/frame_#### shot010.blend shot020.blend
python3 references/render_queue.py --blender blender --out /renders/{stem}/frame_#### --frames 1-240 --chunk 60 shot010.blend
```
Encode the frames afterwards (`ffmpeg -framerate 24 -i frame_%04d.png -c:v libx264 -pix_fmt yuv420p out.mp4`).

## GPUs on RunPod
When the project has the RunPod integration connected and the user wants a GPU render:
- Use `runpod_list_gpu_types` to pick a GPU, then `runpod_create_pod` with an image that has Blender (or install it in the pod). Copy the `.blend` and its textures over (pack them: `bpy.ops.file.pack_all()`), render with `--cycles-device OPTIX`, and copy the frames back.
- The integration's spending limits apply (by default about $1/hour per pod, 1 GPU, 2 pods): a call over them is refused. Say what it would cost and ask before going past them; never work around them.
- Stop the pod (`runpod_pod_action` stop) as soon as the frames are back, and terminate it when the user is done with it. A running pod bills by the hour.

## Render Network
For Cycles, Octane and Redshift on Render Network, and assisted mode while its API isn't open, follow `references/render-network.md`: pack, test a frame from the package, upload, estimate, say it, stay within the limits, approve, download.

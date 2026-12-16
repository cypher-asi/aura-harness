---
name: blender-render-settings
description: "Load when setting up or tuning a Blender render: Cycles vs EEVEE, the engine id by version, samples and denoising, GPU devices, resolution, file formats and passes. Blender 4.2+ LTS."
---
# Blender render settings (Blender 4.2+ LTS)

## Engine
- Cycles (`"CYCLES"`): path tracing, physically right light; slower. For final stills, product shots, anything with glass, caustics or heavy GI.
- EEVEE (`"BLENDER_EEVEE_NEXT"` in 4.2–4.5; it was `"BLENDER_EEVEE"` before 4.2 and is again from 5.0): real-time, fast previews, stylized work, animation on a budget. 4.2's EEVEE Next has ray-traced reflections and shadows (`scene.eevee.use_raytracing`).
- Check which id the running Blender has instead of hard-coding it: `references/set_render.py` does.
- EEVEE needs a GPU and an OpenGL/EGL context even with `-b`. A headless server without one aborts on an EEVEE render: render with Cycles there, or on a machine with a GPU (see `batch-renders` for RunPod).

## Cycles quality vs time
- `scene.cycles.samples` with adaptive sampling (`use_adaptive_sampling`, `adaptive_threshold` 0.01) and the denoiser (`use_denoising`, OpenImageDenoise on CPU, OptiX on NVIDIA GPU). 128–512 samples denoised covers most work; raise for dark interiors and glass.
- `max_bounces` lower (4–6) for speed; `caustics_reflective`/`refractive` off unless needed.
- Light paths that clamp fireflies: `sample_clamp_indirect` 10.

## GPU
```python
prefs = bpy.context.preferences.addons["cycles"].preferences
prefs.compute_device_type = "OPTIX"   # or "CUDA", "HIP" (AMD), "METAL" (Apple), "ONEAPI" (Intel)
prefs.get_devices()
for d in prefs.devices: d.use = d.type != "CPU"
scene.cycles.device = "GPU"
```
Headless runs read the preferences with `--factory-startup` dropped, or set them in the script as above. A machine without a supported GPU renders on the CPU; check the log for the device in use.

## Output
`scene.render.resolution_x/_y`, `resolution_percentage` (render at 50% for tests), `image_settings.file_format` (`"PNG"`, `"OPEN_EXR"` for compositing and passes, `"FFMPEG"` only for previews: render frames, encode after), `color_depth`, `film_transparent` for a clean alpha. Passes: `view_layer.use_pass_*` (z, normal, mist, cryptomatte via `use_pass_cryptomatte_object`).

`references/set_render.py` sets the engine (by name, whatever its id), samples, device, resolution and format, then renders one frame when asked:
```
blender -b scene.blend --python references/set_render.py -- --engine cycles --samples 128 --gpu --res 1920 1080 --percent 50 --out /tmp/frame.png --render
```

## For Render Network
Cycles only (no EEVEE): set the engine, GPU device, frame range, resolution, format and passes in the file, then pack it as `batch-renders` says.

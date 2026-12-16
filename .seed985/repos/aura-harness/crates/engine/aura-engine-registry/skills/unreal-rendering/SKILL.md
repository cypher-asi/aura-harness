---
name: unreal-rendering
description: "Load when rendering in Unreal Engine: Lumen and its settings, Movie Render Queue (MRQ) for stills and sequences, anti-aliasing and warm-up, and rendering from the command line. UE 5.4+. Untested here: written against the UE 5.4 docs."
---
# Rendering in Unreal (UE 5.4+)

Untested here: Unreal isn't available on the machine these skills were written on. The settings and commands follow the UE 5.4 documentation; check them against the project's engine version and say if something differs.

## Lighting
- Lumen is the default dynamic GI and reflections (Project Settings > Rendering: Global Illumination and Reflections = Lumen). For final renders raise quality in a Post Process Volume: Lumen Scene Lighting Quality, Final Gather Quality, and Reflections Quality, 2–4.
- Hardware ray tracing (Project Settings > Rendering > Support Hardware Ray Tracing, and Lumen > Use Hardware Ray Tracing when available) improves reflections and thin geometry; it needs a supported GPU.
- The Path Tracer (Project Settings > Rendering > Path Tracing, which needs Support Hardware Ray Tracing) gives reference-quality stills in MRQ, at film-render speed.

## Movie Render Queue
- Enable the Movie Render Queue plugin (and Movie Render Queue Additional Render Passes for passes). Render a Level Sequence from Window > Cinematics > Movie Render Queue.
- Settings worth setting in a saved preset (a `MoviePipelinePrimaryConfig` asset):
  - Anti-aliasing: Spatial Sample Count 1, Temporal Sample Count 8–16, Override Anti-Aliasing with None, so samples replace TSR's history.
  - Warm-up: Engine Warm Up Count 32+ and Render Warm Up frames, so Lumen and streaming settle before the first frame.
  - Output: EXR (linear, for compositing) or PNG; resolution and frame rate from the sequence.
  - Console Variables: `r.MotionBlurQuality 4`, `r.Lumen.*` quality variables, `r.ScreenPercentage 100`.
- Color: MRQ writes EXR in scene-linear; set the OCIO configuration (plugin) when the project uses ACES (see `color-management`).

## From the command line
```
UnrealEditor-Cmd.exe "C:/Proj/Proj.uproject" /Game/Maps/L_Shot -game -MoviePipelineConfig="/Game/Cinematics/MRQ_Final.MRQ_Final" -LevelSequence="/Game/Cinematics/SEQ_Shot010.SEQ_Shot010" -windowed -resx=1280 -resy=720 -log -unattended -nosplash
```
On Linux the binary is `Engine/Binaries/Linux/UnrealEditor`. `references/mrq_render.py` queues and renders one sequence from editor Python instead (`-ExecutePythonScript=mrq_render.py`).

GPU machines on RunPod: see `batch-renders`; the same spending limits apply.

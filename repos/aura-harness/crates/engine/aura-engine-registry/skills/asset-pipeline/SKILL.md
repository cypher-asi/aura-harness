---
name: asset-pipeline
description: "Load when setting up or running an asset pipeline: folder layout, source vs exported files, batch-processing many .blend files headless (validate, fix, export), and reporting the results. Blender 4.2+ LTS, UE 5.4+."
---
# Asset pipeline (Blender 4.2+ LTS, UE 5.4+)

Follow the project's layout when it has one. Otherwise a layout that keeps sources and outputs apart:
```
art/source/<Category>/<Asset>/<Asset>.blend     # the editable source, textures beside it
art/export/<Category>/<Asset>.fbx               # generated: never edited by hand
Content/<Category>/...                          # the engine's import (UE)
```
- Sources are the truth; exports are rebuilt from them. Commit sources; commit exports only if the project does (or keep them in Git LFS).
- One asset per `.blend` makes batch jobs and reviews simple.
- Pin the Blender version for a project (note it in the README) and run batch jobs with that binary.

## Batch jobs
Run one script over many files, one Blender process per file, so a crash stops one file, not the batch:
```
python3 references/batch_run.py --blender /path/to/blender --script validate_scene.py --root art/source -- --strict
```
`batch_run.py` is plain Python (no bpy): it runs `blender -b <file> --factory-startup --python-exit-code 1 --python <script> -- <args>` for each `.blend` under `--root`, prints a line per file, and exits 1 if any failed. Chain steps by running it once per script: validate (`scene-validation`), names (`asset-naming`), LODs (`lod-generation`), export (`export-to-unreal`).

Add `--jobs N` to run files in parallel; Blender uses several threads per job, so N about the number of cores divided by 4.

## Reporting
Report counts (files, passed, failed) and each failure's first error line, not whole logs. Keep the logs in a file the user can open (`--log-dir`).

## Engine side
Import the export folder with UE Python (`ue-asset-import`) so re-imports keep their settings, or set up Interchange's import pipelines in the project.

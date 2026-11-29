---
name: blender-python-basics
description: "Load before writing or running any Blender Python (bpy) script, headless or in the UI: data vs operators, context, running `blender -b`, arguments and exit codes. Blender 4.2+ LTS."
---
# Blender Python basics (Blender 4.2+ LTS)

Check the version first: `blender --version`. Everything here holds for 4.2 LTS and later; note anything you rely on that is newer.

## Run headless
```
blender -b --factory-startup --python script.py -- --out /tmp/out.blend
blender -b scene.blend --python script.py -- --check
```
- `-b` runs without a UI. Put the `.blend` before `--python` to open it first.
- `--factory-startup` ignores the user's startup file and add-ons: use it for reproducible runs, drop it when the user's add-ons are needed.
- Arguments after `--` are the script's: `sys.argv[sys.argv.index("--") + 1:]`.
- Blender exits 0 even when a script raises. Use `--python-exit-code 1` or call `sys.exit(1)` yourself, so a failure fails the command.
- `references/headless_template.py` is a tested template with all of this.

## Data first, operators last
- Prefer `bpy.data` and object/mesh APIs: `bpy.data.objects.new`, `mesh.from_pydata`, `obj.modifiers.new`, `bmesh`. They need no context and run the same headless.
- Operators (`bpy.ops.*`) act on the active object and selection, in a mode, in an area. Headless there is no 3D view, so view-dependent operators fail. When you need one, set selection and the active object first: `obj.select_set(True)`, `bpy.context.view_layer.objects.active = obj`, and switch mode with `bpy.ops.object.mode_set(mode="EDIT")`.
- For an operator that needs another context, use `with bpy.context.temp_override(object=obj, active_object=obj, selected_objects=[obj]):` (the old dict override was removed in 4.0).

## Things that changed
- 4.0: dict context overrides removed; Principled BSDF sockets renamed; bone layers replaced by bone collections; node group sockets live in `group.interface`.
- 4.1: mesh Auto Smooth removed; use "Smooth by Angle" (`bpy.ops.object.shade_auto_smooth`, or the modifier).
- 4.2: EEVEE Next; the engine id is `BLENDER_EEVEE_NEXT` in 4.2–4.5.

## Saving
`bpy.ops.wm.save_as_mainfile(filepath=path)` works headless. Save copies with `copy=True` to keep the open file's path. Paths starting with `//` are relative to the `.blend`.

---
name: scene-validation
description: "Load to check a Blender scene or asset before handing it on or exporting: unapplied transforms, missing UVs or materials, n-gons, loose geometry, default names. Blender 4.2+ LTS."
---
# Scene validation (Blender 4.2+ LTS)

Run the check, fix what it finds, run it again, and report what was found and what was left on purpose. What counts as a problem depends on the target: a film asset may keep n-gons, a game asset usually not. The user's or the project's rules win over these defaults.

```
blender -b asset.blend --python references/validate_scene.py -- --json /tmp/report.json
blender -b asset.blend --python references/validate_scene.py -- --strict
```
It checks every mesh object and prints one line per finding. With `--strict` it exits 1 when there is any error, for a pipeline gate. Warnings never fail it.

| Check | Level | Why |
|---|---|---|
| Scale or rotation not applied | error | Exports and modifiers see the wrong size |
| No UV map | error | Can't be textured or baked |
| No material, or an empty slot | error | Engines import it untextured |
| N-gons (faces over 4 sides) | warning | Triangulate differently in engines |
| Loose vertices or edges | warning | Junk that breaks bakes and collisions |
| Default names (`Cube.001`, `Material`) | warning | See `asset-naming` |
| Negative scale | error | Flipped normals after export |

Fix transforms with `bpy.ops.object.transform_apply(location=False, rotation=True, scale=True)` on the selected objects. Remove loose parts in Edit Mode with Mesh > Clean Up > Delete Loose (`bpy.ops.mesh.delete_loose()`).

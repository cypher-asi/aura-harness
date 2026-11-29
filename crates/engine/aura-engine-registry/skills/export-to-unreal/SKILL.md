---
name: export-to-unreal
description: "Load when exporting static meshes from Blender to Unreal or another engine as FBX or glTF: scale, axes, smoothing, LODs, collision and per-asset files. For skeletal meshes and animation use rig-export-unreal. Blender 4.2+ LTS, UE 5.4+."
---
# Export to Unreal (Blender 4.2+ LTS, UE 5.4+)

Before exporting, run `scene-validation` and `asset-naming`: apply rotation and scale, give everything a UV map and a material, and name objects `SM_...`.

## FBX (the usual route for UE)
- Scene units: keep Blender's default (Metric, unit scale 1.0, 1 unit = 1 m). Export with `apply_scale_options="FBX_SCALE_ALL"`; UE imports it at the right size (1 m = 100 UE units).
- Axes: Blender's defaults (`axis_forward="-Z"`, `axis_up="Y"`) import correctly; UE converts them.
- Smoothing: `mesh_smooth_type="FACE"` writes smoothing groups, so UE doesn't warn about missing ones.
- One asset per file: export each object with its LODs and collision. The object's origin becomes the asset's pivot.
- LODs: name them `SM_Name_LOD0`, `_LOD1`… and parent them under an empty named `LOD_SM_Name`, or import each LOD separately in UE.
- Collision: `UCX_SM_Name_00` convex meshes in the same file are imported as collision.
- Static meshes: `bake_anim=False`, `object_types={"MESH", "EMPTY"}`.

```
blender -b asset.blend --python references/export_fbx.py -- --out-dir /tmp/export [--selected]
```
One `.fbx` per mesh object that isn't a LOD or collision piece, with its `_LODn` and `UCX_` pieces included.

## glTF
UE 5.4 imports glTF through Interchange (File > Import Into Level, or the Content Browser). Use `.glb` with `export_apply=True` so modifiers are applied:
```
blender -b asset.blend --python references/export_gltf.py -- --out /tmp/export/asset.glb
```
glTF carries PBR materials (base color, metallic-roughness, normal, emission) better than FBX, but not Blender's node setups beyond those.

## After import
Check in UE: the size (a 2 m cube is 200 units), the pivot, collision (Show > Collision), and material slots. See `ue-asset-import` for scripted imports.

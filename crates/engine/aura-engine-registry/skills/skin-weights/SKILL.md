---
name: skin-weights
description: "Load when skinning a mesh to an armature or fixing weights in Blender: automatic weights, weight painting, normalizing, influence limits for engines, and checking for unweighted vertices. Blender 4.2+ LTS."
---
# Skin weights (Blender 4.2+ LTS)

## Bind
Apply the mesh's rotation and scale first. Select the mesh, then the armature last (active), and Parent > With Automatic Weights:
```python
with bpy.context.temp_override(active_object=rig, object=rig, selected_objects=[mesh, rig], selected_editable_objects=[mesh, rig]):
    bpy.ops.object.parent_set(type="ARMATURE_AUTO")
```
Automatic weights fail ("Bone Heat Weighting: failed") on meshes with overlapping or non-manifold parts: merge by distance, or bind parts separately, or bind with Empty Groups and paint.

## Rules engines care about
- Every vertex weighted, weights normalized (they sum to 1).
- At most 4 influences per vertex for many engine targets and mobile; UE 5.4 supports up to 12 (8 by default in project settings), so ask what the target needs.
- Only deform bones have vertex groups that matter. Delete groups of non-deform bones before export.

## Fixing
- Weight painting needs the UI; for scripted fixes use the data: `mesh.vertices[i].groups` and `obj.vertex_groups[name].add([i], weight, "REPLACE")`.
- Smooth joints: weight paint with the Blur brush, or Weights > Smooth (`bpy.ops.object.vertex_group_smooth()`).
- Test by posing: rotate each joint to its limits and look for collapsing, candy-wrapping (twist) and stray vertices.

`references/check_weights.py` binds a mesh with automatic weights (when asked), limits influences, normalizes, and reports unweighted vertices; `--strict` exits 1 if any are left:
```
blender -b rig.blend --python references/check_weights.py -- --mesh SK_Arm --rig RIG_Arm [--bind] [--max-influences 4] [--strict] [--save]
```

---
name: rig-export-unreal
description: "Load when exporting a rigged character or prop and its animations from Blender to Unreal as FBX: deform bones only, the armature root, leaf bones, scale, actions and morph targets. Blender 4.2+ LTS, UE 5.4+."
---
# Rig export to Unreal (Blender 4.2+ LTS, UE 5.4+)

## Before export
- Apply the rig's and mesh's rotation and scale (scale 1, rotation 0) in rest pose.
- Run `skin-weights`' check: every vertex weighted, influences within the target's limit.
- One root deform bone at the origin. Name the armature object (not "Armature"): UE turns the armature object into an extra root bone named after it, unless it is called `Armature`, in which case it is skipped. Pick one and keep it for the whole project, or UE sees a different skeleton.

## FBX settings
| Setting | Value | Why |
|---|---|---|
| `object_types` | `{"ARMATURE", "MESH"}` | Rig and skin only |
| `add_leaf_bones` | `False` | No `_end` bones in the skeleton |
| `use_armature_deform_only` | `True` | Control bones stay in Blender (the parents of deform bones, such as `root`, are kept) |
| `apply_scale_options` | `"FBX_SCALE_ALL"` | Right size in UE at unit scale 1 |
| `primary_bone_axis` / `secondary_bone_axis` | `"Y"` / `"X"` (defaults) | Match Blender's bones |
| `bake_anim` | `True` for animations | Bakes constraints and drivers into keys |
| `bake_anim_use_all_actions` | `True` to export each action as a take | One UE animation per action |
| `bake_anim_simplify_factor` | `0` for exact keys | Avoids drift on fast moves |

The skeletal mesh and its animations can go in one file, or the mesh first and each animation in its own file imported onto the existing skeleton (Import > Skeleton: the one already in UE).

## In UE
Import with the right Skeleton picked (or none for a new one), `Import Morph Targets` for shape keys, `Import Animations` as needed. Check bone count and names in the Skeleton editor, and play the animation once.

`references/export_skeletal_fbx.py` exports an armature and its skinned meshes with these settings, optionally with every action:
```
blender -b rig.blend --python references/export_skeletal_fbx.py -- --rig RIG_Arm --out /tmp/SK_Arm.fbx [--with-animation]
```

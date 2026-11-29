---
name: armature-basics
description: "Load when building or editing an armature in Blender: bone placement, roll, hierarchy, deform vs control bones, bone collections (4.x), naming and symmetry. Blender 4.2+ LTS."
---
# Armature basics (Blender 4.2+ LTS)

## Build
- Bones are made in Edit Mode on `armature.edit_bones` (`eb = arm.edit_bones.new("spine_01"); eb.head, eb.tail = ...; eb.parent = root`), and posed in Pose Mode on `obj.pose.bones`. `edit_bones` only exists while the armature is in Edit Mode.
- Place joints at the mesh's pivot points (elbow at the bend, knee slightly forward so IK bends the right way).
- Roll: keep the bend axis consistent along a chain; `bpy.ops.armature.calculate_roll(type="GLOBAL_POS_Z")` on selected bones fixes most limbs.
- Name sides with `.L` / `.R` (or `_l` / `_r` for Unreal's mannequin convention) so Symmetrize (`bpy.ops.armature.symmetrize()`) and mirrored weight painting work.

## Deform vs control
- Deform bones (`bone.use_deform = True`) drive the mesh and are what the engine gets.
- Control and mechanism bones (`use_deform = False`) drive the deform ones through constraints. Keep them out of exports (`rig-export-unreal`).

## Bone collections (replaced bone layers and groups in 4.0)
```python
deform = arm.collections.new("DEF")
controls = arm.collections.new("CTRL")
controls.assign(arm.bones["hand_ik.L"])     # works in Object and Pose Mode
deform.is_visible = False
```
Bone colors are per bone now: `bone.color.palette = "THEME04"`.

## For games
One root bone at the origin (`root`), every bone under it, no scale on bones in animation unless the engine supports it. Match the target skeleton's names when retargeting to an existing one (UE Mannequin: `pelvis`, `spine_01`, `thigh_l`...).

`references/build_chain_rig.py` makes an armature with a chain of bones in DEF and CTRL collections, and with `--demo` a cylinder to skin:
```
blender -b --factory-startup --python references/build_chain_rig.py -- --demo --bones 3 --save /tmp/rig.blend
```

---
name: ik-fk-controls
description: "Load when adding IK chains, pole targets, IK/FK switches, constraints or control bones and custom shapes to a Blender rig. Blender 4.2+ LTS."
---
# IK, FK and controls (Blender 4.2+ LTS)

## IK
Add an IK constraint on the last bone of the chain (the forearm for an arm), not on the hand:
```python
ik = rig.pose.bones["forearm.L"].constraints.new("IK")
ik.target, ik.subtarget = rig, "hand_ik.L"
ik.pole_target, ik.pole_subtarget = rig, "elbow_pole.L"
ik.chain_count = 2
ik.pole_angle = math.radians(-90)   # tune until the rest pose doesn't move
```
Place the pole in front of (or behind) the joint, in the plane of the chain. Give the chain a slight bend in rest pose so it solves the right way. Locking axes (`pose_bone.lock_ik_x`) and limits (`use_ik_limit_x`) keep knees and elbows hinged.

## IK/FK switch
Keep a separate FK chain of controls, or switch the IK constraint's influence. A simple switch is a custom property on a control bone driving `influence`:
```python
ctrl["ik_fk"] = 1.0
driver = ik.driver_add("influence").driver
var = driver.variables.new(); var.name = "ik"
var.targets[0].id = rig; var.targets[0].data_path = 'pose.bones["hand_ik.L"]["ik_fk"]'
driver.expression = "ik"
```
For seamless switching (snap FK to IK and back), add a small operator or ask whether the project uses Rigify, which has it built in.

## Controls
- Control bones are non-deform (`bone.use_deform = False`), in a `CTRL` bone collection.
- Custom shapes: `pose_bone.custom_shape = shape_object` (a wire circle), with `custom_shape_scale_xyz`; hide the shape objects in a collection excluded from render.
- Lock what the animator shouldn't move (`lock_location`, `lock_rotation`, `lock_scale`).
- Rigify (Add-ons > Rigify, bundled) generates full human rigs from a metarig; use it when the brief is a standard biped and the user doesn't need a custom rig.

`references/add_ik.py` adds a 2-bone IK with a pole and a driven IK/FK switch property to a chain, and checks the solved pose:
```
blender -b rig.blend --python references/add_ik.py -- --rig RIG_Arm --bone chain_03 --target chain_ik --pole chain_pole [--chain 2] [--save]
```

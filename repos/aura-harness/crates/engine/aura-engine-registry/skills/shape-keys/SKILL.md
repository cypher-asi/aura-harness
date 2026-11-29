---
name: shape-keys
description: "Load when making or driving shape keys (blend shapes, morph targets) in Blender: the Basis, corrective shapes, drivers from bones or properties, and exporting them as morph targets. Blender 4.2+ LTS, UE 5.4+."
---
# Shape keys (Blender 4.2+ LTS, UE 5.4+)

## Make them
- The first key is the Basis, the rest shape: `obj.shape_key_add(name="Basis")`.
- Then one key per expression or correction: `key = obj.shape_key_add(name="Smile", from_mix=False)` and move `key.data[i].co`, or sculpt with the key active in the UI.
- From another mesh with the same vertex count and order: select it, then the target last, and Join as Shapes (`bpy.ops.object.join_shapes()`).
- `key.slider_min`, `key.slider_max` (default 0–1) and `key.value` set the range and the current weight. Mirror a `.L` key to `.R` with `bpy.ops.object.shape_key_mirror()` on a symmetric mesh.

## Drive them
A corrective shape (elbow bulge) follows a bone's rotation; an expression follows a custom property or a face control bone:
```python
fcurve = key.driver_add("value"); driver = fcurve.driver
var = driver.variables.new(); var.type = "TRANSFORMS"
var.targets[0].id = rig; var.targets[0].bone_target = "forearm.L"
var.targets[0].transform_type = "ROT_X"; var.targets[0].transform_space = "LOCAL_SPACE"
driver.expression = "max(0, var / 1.57)"
```

## Export
- FBX: `use_mesh_modifiers` must be off for shape keys to export (Blender can't apply modifiers to a mesh with keys); apply the modifiers before, or keep the ones the engine doesn't need off. Shape keys export as morph targets; enable Import Morph Targets in UE.
- Drivers don't export: rebuild them in the engine (UE: an Anim Blueprint curve or Control Rig), or bake them as animation curves.
- glTF exports shape keys as morph targets (`export_morph=True`).

`references/shape_keys.py` adds a Basis and a key from vertex offsets, and drives it with a custom property:
```
blender -b scene.blend --python references/shape_keys.py -- --object SK_Face --key Puff --offset 0.1 [--driver-object CTRL --driver-prop puff] [--save]
```
With no object it uses the factory cube.

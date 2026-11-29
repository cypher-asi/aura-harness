---
name: texture-baking
description: "Load when baking texture maps in Blender: high-to-low normal maps, ambient occlusion, base color, cage and extrusion, Cycles bake settings headless. Blender 4.2+ LTS."
---
# Texture baking (Blender 4.2+ LTS)

Baking needs Cycles (`scene.render.engine = "CYCLES"`); EEVEE can't bake. It runs headless on the CPU, or on a GPU when `cycles.device = "GPU"` and a device is enabled in the preferences.

## Setup
- The low-poly object has UVs with no overlaps on what you bake (`uv-unwrapping`), and a material whose node tree has an Image Texture node, selected (active), holding the target image. Bakes write into the active image node.
- Data maps (normal, AO, roughness) go into images with `colorspace_settings.name = "Non-Color"`; base color is sRGB.
- High to low: select the high-poly, then the low-poly last (active), and bake with `use_selected_to_active=True`. Set `cage_extrusion` a little past the gap between them (start ~0.02 m), or use a cage object for awkward shapes.

## Settings that matter
- `scene.cycles.samples`: 16–64 for AO, 1 is enough for normals.
- `scene.render.bake.margin`: about 16 px at 2K so mips don't bleed.
- Normal maps: tangent space, `+Y` (OpenGL) is Blender's default. Unreal expects `-Y` (DirectX): flip green in the engine import (`Flip Green Channel`) or bake with `normal_g="NEG_Y"`.

## Calls
```
bpy.ops.object.bake(type="NORMAL", use_selected_to_active=True, cage_extrusion=0.02, normal_space="TANGENT")
bpy.ops.object.bake(type="AO")
bpy.ops.object.bake(type="DIFFUSE", pass_filter={"COLOR"})
image.filepath_raw = "//T_Name_N.png"; image.file_format = "PNG"; image.save()
```

`references/bake_maps.py` bakes AO and a normal map for one object, from itself or from `--high`, and saves PNGs:
```
blender -b asset.blend --python references/bake_maps.py -- --low SM_Crate [--high SM_Crate_High] --size 1024 --out-dir //textures [--directx]
```

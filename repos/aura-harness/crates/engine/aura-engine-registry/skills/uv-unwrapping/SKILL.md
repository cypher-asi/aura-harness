---
name: uv-unwrapping
description: "Load when unwrapping, packing or checking UVs in Blender: seams, Smart UV Project, packing, texel density, lightmap UVs for engines. Blender 4.2+ LTS."
---
# UV unwrapping (Blender 4.2+ LTS)

## Choose the method
- Hard-surface and props: Smart UV Project (`bpy.ops.uv.smart_project(angle_limit=radians(66), island_margin=0.02)`), then fix bad islands by hand.
- Organic and hero assets: mark seams where they hide (under arms, along the back, inside folds), then Unwrap (`bpy.ops.uv.unwrap(method="ANGLE_BASED", margin=0.01)`). Seams: Edge > Mark Seam (`bpy.ops.mesh.mark_seam()`).
- Tiling surfaces (walls, floors): planar or cube projection at a set world scale, so textures tile evenly.

## Pack
`bpy.ops.uv.pack_islands(margin=0.01, rotate=True)` in Edit Mode with everything selected. Margin in UV space: about 2 px at the target texture size (2/1024 ≈ 0.002 for 1K, more for mips that shrink).

## Texel density
Keep it even across an asset and its set: the same pixels per meter (for example 512 px/m for props seen up close). `references/unwrap.py` prints each object's density so you can compare.

## For Unreal
- UV channel 0 is the texture UVs. UE builds lightmap UVs itself on import (`Generate Lightmap UVs`); add your own second UV map only when the project bakes static lighting and needs control.
- No overlapping islands on the lightmap channel; overlaps are fine on channel 0 for mirrored parts.

`references/unwrap.py` Smart-UV-projects meshes without a UV map (or all with `--all`), packs them and prints texel density:
```
blender -b asset.blend --python references/unwrap.py -- [--all] [--texture-size 1024] [--save]
```

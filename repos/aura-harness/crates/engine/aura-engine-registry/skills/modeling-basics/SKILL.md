---
name: modeling-basics
description: "Load when modeling or cleaning up a mesh in Blender, hard surface or organic: topology, scale, shading, modifiers and what to apply before handing on. Blender 4.2+ LTS."
---
# Modeling basics (Blender 4.2+ LTS)

Work to the brief: its style, budget and target (game, film, print) decide the topology. These are defaults for when it says nothing.

## Before you start
- Real-world scale: 1 Blender unit = 1 m. Check a reference (a door ~2 m, a table ~0.75 m).
- Model at the origin, the pivot where the asset is placed from (a crate's base, a door's hinge).

## Hard surface
- Quads on flat and curved areas; triangles are fine on flat faces that won't deform.
- Bevel edges instead of leaving them razor sharp: a Bevel modifier (`limit_method="ANGLE"`, 2–3 segments, `harden_normals=True`) catches light.
- Shading: Smooth by Angle. Auto Smooth was removed in 4.1. Use Object > Shade Auto Smooth, which adds the "Smooth by Angle" modifier, or `bpy.ops.object.shade_smooth_by_angle(angle=radians(30))`, which sets sharp edges without a modifier.
- Add a Weighted Normal modifier (`keep_sharp=True`) after the bevel for clean flat faces.

## Organic
- Even quad flow along forms and deformation lines (eyes, mouth, joints), with edge loops where it bends.
- Sculpt for detail on a subdivided or remeshed copy; bake it down (`texture-baking`) rather than shipping millions of faces, unless the brief wants high poly.

## Handing on
- Apply rotation and scale (`bpy.ops.object.transform_apply(location=False, rotation=True, scale=True)`), then run `scene-validation`.
- Keep modifiers live in the source file; apply them only in an exported copy, or let the exporter apply them.
- Name it (`asset-naming`) and give it UVs (`uv-unwrapping`) and a material (`pbr-materials`).

`references/hard_surface_finish.py` bevels, sets Smooth by Angle and adds Weighted Normal to every mesh, or one object:
```
blender -b asset.blend --python references/hard_surface_finish.py -- [--object SM_Crate] [--angle 30] --save
```

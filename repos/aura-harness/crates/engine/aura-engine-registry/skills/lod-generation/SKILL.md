---
name: lod-generation
description: "Load when making levels of detail (LODs) for game assets in Blender: target triangle counts, Decimate settings, naming for Unreal, and when to let the engine build them instead. Blender 4.2+ LTS, UE 5.4+."
---
# LOD generation (Blender 4.2+ LTS, UE 5.4+)

## Decide where LODs come from
- Unreal can build LODs on import (Static Mesh Editor > LOD Settings, or `Number of LODs`), and Nanite meshes need none. Ask or check the project first: use Nanite for static, opaque high-poly meshes in UE 5.4+, and hand-made LODs for skeletal meshes, foliage cards, mobile and anything with masked or translucent materials.
- Make them in Blender when the project wants control over silhouettes or UVs.

## Budgets
A common start: each LOD about half the triangles of the one before (LOD1 50%, LOD2 25%, LOD3 12%). Keep the silhouette; drop interior and small detail first. Keep UV seams and material slots: a LOD that loses a slot renders untextured.

## Decimate
- `Collapse` (`ratio`) for most meshes. Turn on `use_symmetry` for symmetric assets, and set `use_collapse_triangulate` when the engine triangulates anyway.
- `Planar` (`angle_limit`) for hard-surface pieces with large flat areas.
- Check normals after decimation: a Weighted Normal modifier, or Smooth by Angle (Auto Smooth is gone since 4.1).

## Naming for Unreal FBX
`SM_Crate_LOD0` (the full mesh), `SM_Crate_LOD1`…, in one FBX with `export-to-unreal`; in UE enable `Import Mesh LODs`. Without that, import LOD0 and add the others in the Static Mesh Editor.

`references/make_lods.py` copies a mesh into `_LOD1.._LODn` with Decimate (ratio halved each time) applied, and renames the source `_LOD0`:
```
blender -b asset.blend --python references/make_lods.py -- --object SM_Crate --count 3 [--ratio 0.5] [--save]
```

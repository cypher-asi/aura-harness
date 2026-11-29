---
name: asset-naming
description: "Load when naming or renaming assets, objects, materials and textures, or checking names before export to a game engine. Covers the common Unreal-style prefixes. Blender 4.2+ LTS, UE 5.4+."
---
# Asset naming (Blender 4.2+ LTS, UE 5.4+)

Use the project's convention when it has one: look for a style guide, existing assets, or ask. Otherwise use these widely used Unreal-style prefixes, in `PascalCase` with no spaces:

| Asset | Prefix | Example |
|---|---|---|
| Static mesh | `SM_` | `SM_Crate_Wood` |
| Skeletal mesh | `SK_` | `SK_Hero` |
| Skeleton | `SKEL_` | `SKEL_Hero` |
| Animation | `A_` | `A_Hero_Run` |
| Material | `M_` | `M_Wood` |
| Material instance | `MI_` | `MI_Wood_Dark` |
| Texture | `T_` + suffix | `T_Wood_D`, `T_Wood_N`, `T_Wood_ORM` |
| Blueprint | `BP_` | `BP_Door` |
| Level | `L_` (or `Map_`) | `L_Forest` |

Texture suffixes: `_D` base color, `_N` normal, `_ORM` packed occlusion/roughness/metallic, `_R` roughness, `_M` metallic, `_E` emissive, `_Mask`.

LODs and collision for FBX into Unreal: `SM_Crate_LOD0`, `SM_Crate_LOD1`; collision meshes `UCX_SM_Crate_00` (convex), `UBX_` (box), `USP_` (sphere).

In Blender, keep the object name and its mesh data name the same (`obj.data.name = obj.name`), so exports and scripts agree.

`references/check_names.py` lists objects, materials and images whose names don't match a prefix, and can fix mesh data names:
```
blender -b asset.blend --python references/check_names.py -- [--fix-data-names] [--strict]
```

---
name: ue-asset-import
description: "Load when importing meshes, skeletal meshes, animations or textures into Unreal, by hand or scripted: FBX import options, Interchange, re-import, and checking scale, collision and materials after. UE 5.4+. Untested here: written against the UE 5.4 docs."
---
# Asset import into Unreal (UE 5.4+)

Untested here: Unreal isn't available on the machine these skills were written on. Settings and API follow the UE 5.4 docs; check them against the project's version and say if something differs.

## Interchange vs the legacy FBX importer
UE 5.4 imports through Interchange by default (FBX, glTF, OBJ, USD), with import pipelines that can be saved and reused (Project Settings > Interchange). Scripted imports with `unreal.AssetImportTask` and `unreal.FbxImportUI` still work and are the most direct way to set per-asset options.

## Static meshes
- Combine Meshes off for one asset per mesh; Generate Lightmap UVs on unless the source has its own; Import Mesh LODs for `_LODn` meshes; collision from `UCX_` meshes.
- Uniform scale 1.0 when Blender exported with `FBX_SCALE_ALL` (`export-to-unreal`).
- Nanite: Build Nanite for opaque, static, high-poly meshes (`build_nanite` on import, or in the Static Mesh Editor).

## Skeletal meshes and animation
- Pick the existing Skeleton when the asset shares one; otherwise let the import make a new one (`SKEL_`).
- Import Morph Targets for shape keys; Import Animations for actions. An FBX with only animation imports onto a chosen skeleton.

## Textures
- Normal maps: compression `TC_Normalmap`, sRGB off. Blender bakes OpenGL (+Y) normals: tick Flip Green Channel (or bake DirectX, `texture-baking`).
- Data maps (ORM, roughness, masks): sRGB off, compression `TC_Masks`.

## After import
Check in the editor: size (a 2 m cube is 200 units), pivot, collision (Show > Collision), material slots, and for skeletal meshes the bone count and a played animation. Save the new assets.

`references/import_fbx.py` imports every FBX in a folder as static meshes into a content folder, with these options:
```
UnrealEditor-Cmd Proj.uproject -run=pythonscript -script="import_fbx.py" -- C:/art/export /Game/Props
```

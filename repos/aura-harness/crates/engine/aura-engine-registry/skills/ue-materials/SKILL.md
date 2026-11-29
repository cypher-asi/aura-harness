---
name: ue-materials
description: "Load when building materials in Unreal: master materials and instances, parameters, texture sampler settings for PBR maps, material functions, and scripting them with Python. UE 5.4+. Untested here: written against the UE 5.4 docs."
---
# Materials in Unreal (UE 5.4+)

Untested here: Unreal isn't available on the machine these skills were written on. Nodes and API follow the UE 5.4 docs; check them against the project's version and say if something differs.

## Master materials and instances
- Build a few master materials (`M_Master_Opaque`, `M_Master_Masked`...) with parameters, and give every asset a Material Instance (`MI_`) of one. Instances change without recompiling shaders; masters don't multiply shader permutations.
- Parameters: `TextureSampleParameter2D` (`BaseColor`, `Normal`, `ORM`), `ScalarParameter` (`RoughnessScale`), `VectorParameter` (`Tint`), `StaticSwitchParameter` for optional features (costs a permutation each).
- Group and order parameters (Group, Sort Priority) so artists find them.

## PBR maps
- Base color: sampler type Color, texture sRGB on.
- Normal: sampler type Normal, texture compression Normalmap.
- ORM: sampler type Masks (Linear Color), texture sRGB off; R → Ambient Occlusion, G → Roughness, B → Metallic.
- Blender's Principled values carry over: metallic 0/1, the same roughness (`pbr-materials`).

## Python
`unreal.AssetToolsHelpers.get_asset_tools().create_asset(name, path, unreal.MaterialInstanceConstant, unreal.MaterialInstanceConstantFactoryNew())` creates an instance; `unreal.MaterialEditingLibrary` sets its parent and parameters (`set_material_instance_parent`, `set_material_instance_texture_parameter_value`, `..._scalar_parameter_value`, `..._vector_parameter_value`) and builds master graphs (`create_material_expression`, `connect_material_property`). Call `update_material_instance` after changes and save the asset.

`references/make_instance.py` makes a Material Instance of a master and sets its textures from a texture set by suffix (`T_Name_D`, `_N`, `_ORM`):
```
UnrealEditor-Cmd Proj.uproject -run=pythonscript -script="make_instance.py" -- /Game/Materials/M_Master /Game/Props/T_Crate /Game/Props/MI_Crate
```

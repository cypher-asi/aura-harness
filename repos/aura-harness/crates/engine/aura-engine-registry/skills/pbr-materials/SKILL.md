---
name: pbr-materials
description: "Load when making or fixing PBR materials in Blender: Principled BSDF inputs (4.x names), texture maps and their color spaces, packed ORM maps, and what survives export to engines. Blender 4.2+ LTS."
---
# PBR materials (Blender 4.2+ LTS)

## Principled BSDF inputs (renamed in 4.0)
Use these names in scripts: `Base Color`, `Metallic`, `Roughness`, `IOR`, `Alpha`, `Normal`, `Subsurface Weight`, `Specular IOR Level` (was "Specular"), `Transmission Weight` (was "Transmission"), `Coat Weight` (was "Clearcoat"), `Sheen Weight`, `Emission Color` (was "Emission"), `Emission Strength`. Look a socket up by name, `bsdf.inputs["Base Color"]`, never by index.

## Texture maps
| Map | Into | Color space |
|---|---|---|
| Base color `_D` | Base Color | sRGB |
| Normal `_N` | Normal Map node (Tangent) → Normal | Non-Color |
| Roughness / Metallic / AO | Roughness / Metallic | Non-Color |
| Packed ORM `_ORM` | Separate Color: R=AO, G=Roughness, B=Metallic | Non-Color |
| Emissive `_E` | Emission Color, set Emission Strength | sRGB |

Set the color space on the image: `image.colorspace_settings.name = "Non-Color"`. AO isn't a Principled input; multiply it into base color only when the brief asks, otherwise keep it for the engine.

## Values when there's no texture
Metals are `Metallic` 1 with a colored base; everything else 0 (no in-between for real materials). Roughness carries most of the look: 0.2–0.4 polished, 0.5–0.7 worn, 0.8+ rough.

## Exporting
FBX keeps only the material slots and basic values; rebuild materials in the engine (`ue-materials`). glTF keeps the metallic-roughness setup above if the nodes connect straight from Image Texture to Principled (a Separate Color for ORM is understood).

`references/make_pbr_material.py` builds a material from a texture set by suffix, or from values, and assigns it:
```
blender -b asset.blend --python references/make_pbr_material.py -- --name M_Wood --object SM_Crate [--textures /path/T_Wood] [--color 0.5 0.3 0.1] [--roughness 0.6] --save
```
With `--textures /path/T_Wood` it looks for `T_Wood_D.png`, `_N`, `_ORM` (any of .png .jpg .tga .exr).

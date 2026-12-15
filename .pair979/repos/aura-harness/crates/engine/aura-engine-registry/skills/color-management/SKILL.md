---
name: color-management
description: "Load when choosing or fixing how renders look and are delivered: view transforms (AgX, Filmic, Standard), looks, exposure, sRGB vs linear, ACES via OpenColorIO, and matching Blender with Unreal or compositing apps. Blender 4.2+ LTS, UE 5.4+."
---
# Color management (Blender 4.2+ LTS, UE 5.4+)

## In Blender
- Render in scene-linear; the view transform maps it to the display. Settings live in `scene.view_settings` and `scene.display_settings`.
- AgX is the default view transform since 4.0 (Filmic before): it keeps bright saturated colors from clipping to flat yellow or cyan. `view_transform = "AgX"`, with a look (`look = "AgX - Punchy"`, `"AgX - Base Contrast"`...).
- `"Standard"` shows the values as sRGB without tone mapping: use it for UI art, textures, product shots matched to a brand color, and anything compared pixel for pixel.
- `"Khronos PBR Neutral"` (4.2+) is a neutral tone map for product and e-commerce renders.
- Exposure and gamma (`view_settings.exposure`, `.gamma`) are display adjustments: set lighting right first.

## Delivery
- PNG/JPEG get the view transform baked in: what you see is what's saved (`image_settings.color_management = "FOLLOW_SCENE"`).
- EXR stays scene-linear for compositing and grading elsewhere; the view transform isn't applied. Tell whoever grades it which transform you previewed with.

## ACES
Blender 4.2's bundled config has no ACES view; it needs an ACES OpenColorIO config: set the `OCIO` environment variable to the config's `config.ocio` before starting Blender (`OCIO=/path/aces/config.ocio blender -b ...`). Ask the user which ACES version and output transform the project uses; don't switch a project to ACES on your own.

## Matching Unreal
UE 5.4 tone maps with an ACES-like filmic curve by default; Blender's AgX won't match it exactly. For look-dev parity, compare stills with Standard in Blender and the tone mapper disabled or matched in UE, or agree on ACES on both sides. Textures: base color sRGB, data maps linear (`pbr-materials`).

`references/set_view.py` sets and prints the view transform, look and exposure, listing what this Blender offers:
```
blender -b scene.blend --python references/set_view.py -- --view AgX --look "AgX - Punchy" [--exposure 0] [--save]
```

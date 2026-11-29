---
name: lighting-and-cameras
description: "Load when lighting a scene or setting up cameras in Blender: three-point and product lighting, HDRI worlds, light units, camera focal length, depth of field and framing. Blender 4.2+ LTS."
---
# Lighting and cameras (Blender 4.2+ LTS)

The brief's mood and references decide the light. Without them, start from these and adjust by eye on a render, not the viewport.

## Lights
- Units are physical: Area and Point lights in watts (`light.energy`), Sun in irradiance (W/m², `energy` 1–5 for daylight-ish, up to ~10 for harsh noon). An area light on a small product starts near 50–200 W at 1 m.
- Bigger lights give softer shadows (`light.size` for area/point, `angle` for sun).
- Three-point: key (strongest, 30–45° to the side and above), fill (opposite side, a quarter to half of the key), rim (behind, outlines the silhouette). `references/three_point.py` builds it aimed at a target.
- Products: a large soft key above, white bounce cards (planes with emission or white material), a gradient or seamless backdrop.

## World / HDRI
```python
world = scene.world; world.use_nodes = True
env = world.node_tree.nodes.new("ShaderNodeTexEnvironment")
env.image = bpy.data.images.load("/path/studio.exr")
world.node_tree.links.new(env.outputs["Color"], world.node_tree.nodes["Background"].inputs["Color"])
```
Rotate it with a Mapping node on the vector; set strength on Background. Keep the HDRI's licence with the project.

## Cameras
- Focal length: 35–50 mm for natural views, 85–135 mm for products and portraits (less distortion), 18–24 mm for interiors.
- Aim with a Track To constraint on an empty (`TRACK_NEGATIVE_Z`, up `UP_Y`), so the framing survives moves.
- Depth of field: `cam.data.dof.use_dof = True`, `focus_object` the subject, `aperture_fstop` 2.8–5.6 for products, higher to keep more in focus.
- Match the delivery's aspect: set the scene resolution first, then frame.
- `scene.camera` is the camera that renders; set it explicitly in scripts.

`references/three_point.py` adds a key, fill and rim light and a tracked camera aimed at an object:
```
blender -b scene.blend --python references/three_point.py -- --target SM_Product [--distance 4] [--focal 85] [--save]
```

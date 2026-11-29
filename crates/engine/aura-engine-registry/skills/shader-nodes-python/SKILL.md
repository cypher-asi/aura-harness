---
name: shader-nodes-python
description: "Load when building shader node trees or reusable node groups from Python, or making materials and shaders that must carry over to a game engine. Blender 4.2+ LTS."
---
# Shader nodes from Python (Blender 4.2+ LTS)

## Material node trees
```python
mat = bpy.data.materials.new("M_Name"); mat.use_nodes = True
nodes, links = mat.node_tree.nodes, mat.node_tree.links
bsdf = nodes["Principled BSDF"]          # created with use_nodes
noise = nodes.new("ShaderNodeTexNoise")
links.new(noise.outputs["Fac"], bsdf.inputs["Roughness"])
```
Principled input names changed in 4.0: see `pbr-materials`. Find nodes by type (`node.type == "BSDF_PRINCIPLED"`) rather than by their default name, which is translated in non-English UIs.

## Reusable node groups (4.x interface API)
```python
group = bpy.data.node_groups.new("NG_Tint", "ShaderNodeTree")
group.interface.new_socket("Color", in_out="INPUT", socket_type="NodeSocketColor")
group.interface.new_socket("Amount", in_out="INPUT", socket_type="NodeSocketFloat")
group.interface.new_socket("Color", in_out="OUTPUT", socket_type="NodeSocketColor")
use = mat.node_tree.nodes.new("ShaderNodeGroup"); use.node_tree = group
```
Since 4.0 `ShaderNodeMix` replaced `ShaderNodeMixRGB`: set `data_type = "RGBA"` and use its inputs named "A" and "B"; there are several "A"/"B" sockets, one per data type, so pick the color ones by index (`inputs[6]`, `inputs[7]` for RGBA) or by `socket.type == "RGBA"`.

## What reaches an engine
Engines don't read Blender node trees. For Unreal, keep Blender materials to Principled with textures, bake anything procedural into textures (`texture-baking`), and rebuild the shader in the engine (`ue-materials`). Note which parameters the engine material needs (tint, roughness scale), so the two match.

`references/make_node_group.py` builds an `NG_Tint` group (mix a color toward a tint by an amount), uses it in a material and checks the links:
```
blender -b --factory-startup --python references/make_node_group.py -- [--material M_Tinted]
```

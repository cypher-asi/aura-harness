---
name: geometry-nodes-python
description: "Load when building or editing Geometry Nodes setups, by hand or from Python: node groups, the 4.x interface API for inputs and outputs, scattering and procedural tools, applying them. Blender 4.2+ LTS."
---
# Geometry Nodes from Python (Blender 4.2+ LTS)

## Make a node group and its sockets
Since 4.0 a group's inputs and outputs live in `group.interface` (the old `group.inputs.new` is gone):
```python
group = bpy.data.node_groups.new("GN_Scatter", "GeometryNodeTree")
group.interface.new_socket("Geometry", in_out="INPUT", socket_type="NodeSocketGeometry")
density = group.interface.new_socket("Density", in_out="INPUT", socket_type="NodeSocketFloat")
density.default_value = 10.0
group.interface.new_socket("Geometry", in_out="OUTPUT", socket_type="NodeSocketGeometry")
nodes = group.nodes
inp, out = nodes.new("NodeGroupInput"), nodes.new("NodeGroupOutput")
```
Link by socket name: `links.new(inp.outputs["Geometry"], node.inputs["Mesh"])`. A node's sockets of the same name (for example several "Value") are told apart by index or `identifier`; check them with `[s.name for s in node.inputs]`.

## Use it
```python
mod = obj.modifiers.new("Scatter", "NODES")
mod.node_group = group
mod[density.identifier] = 25.0   # set a group input on the modifier
```
Apply it for export with `bpy.ops.object.modifier_apply(modifier=mod.name)` on the active object, or let the exporter evaluate modifiers (`use_mesh_modifiers=True`).

## Useful node ids
`GeometryNodeDistributePointsOnFaces`, `GeometryNodeInstanceOnPoints`, `GeometryNodeRealizeInstances`, `GeometryNodeObjectInfo`, `GeometryNodeCollectionInfo`, `GeometryNodeJoinGeometry`, `GeometryNodeSetPosition`, `GeometryNodeMeshToPoints`, `FunctionNodeRandomValue`, `ShaderNodeMath`.

## Tools for artists
Expose the parameters an artist changes as group inputs with sensible defaults and min/max (`socket.min_value`); keep the rest inside. Name groups `GN_<What>`. Mark a group as an asset (`group.asset_mark()`) to share it through an asset library.

`references/make_scatter.py` builds a `GN_Scatter` group that scatters one object over another, with Density and Seed inputs, and adds it to a target:
```
blender -b scene.blend --python references/make_scatter.py -- --target Ground --instance Rock [--density 20] [--realize] [--save]
```

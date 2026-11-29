"""Build a GN_Scatter node group and add it to a target object.
Tested on Blender 4.2.9 LTS and 4.5 LTS.

    blender -b scene.blend --python make_scatter.py -- --target Ground --instance Rock
        [--density 20] [--seed 0] [--realize] [--save]

Without a scene, run it with --demo: it makes a plane and a small cube.
"""
import argparse
import sys

import bpy


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(prog="make_scatter")
    parser.add_argument("--target")
    parser.add_argument("--instance")
    parser.add_argument("--density", type=float, default=20.0)
    parser.add_argument("--seed", type=int, default=0)
    parser.add_argument("--realize", action="store_true", help="realize instances")
    parser.add_argument("--demo", action="store_true", help="make a plane and a cube to try it on")
    parser.add_argument("--save", action="store_true")
    return parser.parse_args(argv)


def scatter_group():
    group = bpy.data.node_groups.new("GN_Scatter", "GeometryNodeTree")
    face = group.interface
    face.new_socket("Geometry", in_out="INPUT", socket_type="NodeSocketGeometry")
    face.new_socket("Instance", in_out="INPUT", socket_type="NodeSocketObject")
    density = face.new_socket("Density", in_out="INPUT", socket_type="NodeSocketFloat")
    density.default_value, density.min_value = 20.0, 0.0
    face.new_socket("Seed", in_out="INPUT", socket_type="NodeSocketInt")
    face.new_socket("Realize", in_out="INPUT", socket_type="NodeSocketBool")
    face.new_socket("Geometry", in_out="OUTPUT", socket_type="NodeSocketGeometry")
    nodes, links = group.nodes, group.links
    inp, out = nodes.new("NodeGroupInput"), nodes.new("NodeGroupOutput")
    points = nodes.new("GeometryNodeDistributePointsOnFaces")
    info = nodes.new("GeometryNodeObjectInfo")
    info.transform_space = "RELATIVE"
    place = nodes.new("GeometryNodeInstanceOnPoints")
    realize = nodes.new("GeometryNodeRealizeInstances")
    switch = nodes.new("GeometryNodeSwitch")
    switch.input_type = "GEOMETRY"
    join = nodes.new("GeometryNodeJoinGeometry")
    links.new(inp.outputs["Geometry"], points.inputs["Mesh"])
    links.new(inp.outputs["Density"], points.inputs["Density"])
    links.new(inp.outputs["Seed"], points.inputs["Seed"])
    links.new(inp.outputs["Instance"], info.inputs["Object"])
    links.new(points.outputs["Points"], place.inputs["Points"])
    links.new(points.outputs["Rotation"], place.inputs["Rotation"])
    links.new(info.outputs["Geometry"], place.inputs["Instance"])
    links.new(place.outputs["Instances"], realize.inputs["Geometry"])
    links.new(inp.outputs["Realize"], switch.inputs["Switch"])
    links.new(place.outputs["Instances"], switch.inputs["False"])
    links.new(realize.outputs["Geometry"], switch.inputs["True"])
    links.new(inp.outputs["Geometry"], join.inputs["Geometry"])
    links.new(switch.outputs["Output"], join.inputs["Geometry"])
    links.new(join.outputs["Geometry"], out.inputs["Geometry"])
    return group


def socket_id(group, name):
    return next(i.identifier for i in group.interface.items_tree if i.item_type == "SOCKET" and i.in_out == "INPUT" and i.name == name)


def demo_objects():
    bpy.ops.mesh.primitive_plane_add(size=4)
    bpy.context.active_object.name = "Ground"
    bpy.ops.mesh.primitive_cube_add(size=0.1, location=(0, 0, 3))
    bpy.context.active_object.name = "Rock"
    return "Ground", "Rock"


def main():
    args = parse_args()
    if args.demo:
        args.target, args.instance = demo_objects()
    target = bpy.data.objects.get(args.target or "")
    instance = bpy.data.objects.get(args.instance or "")
    if target is None or instance is None:
        print("make_scatter: --target and --instance must name objects (or use --demo)")
        sys.exit(1)
    group = bpy.data.node_groups.get("GN_Scatter") or scatter_group()
    mod = target.modifiers.new("Scatter", "NODES")
    mod.node_group = group
    mod[socket_id(group, "Instance")] = instance
    mod[socket_id(group, "Density")] = args.density
    mod[socket_id(group, "Seed")] = args.seed
    mod[socket_id(group, "Realize")] = args.realize
    target.update_tag()
    bpy.context.view_layer.update()
    evaluated = target.evaluated_get(bpy.context.evaluated_depsgraph_get())
    print(f"GN_Scatter on {target.name}: {len(evaluated.data.vertices)} vertices after realize={args.realize}")
    if args.save:
        bpy.ops.wm.save_mainfile()


if __name__ == "__main__":
    main()

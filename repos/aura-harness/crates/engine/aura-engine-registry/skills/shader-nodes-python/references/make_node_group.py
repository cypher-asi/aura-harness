"""Build an NG_Tint shader node group and use it in a material.
Tested on Blender 4.2.9 LTS and 4.5 LTS.

    blender -b --factory-startup --python make_node_group.py -- [--material M_Tinted] [--save PATH]
"""
import argparse
import sys

import bpy


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(prog="make_node_group")
    parser.add_argument("--material", default="M_Tinted")
    parser.add_argument("--save", help="save the file here")
    return parser.parse_args(argv)


def tint_group():
    group = bpy.data.node_groups.new("NG_Tint", "ShaderNodeTree")
    face = group.interface
    face.new_socket("Color", in_out="INPUT", socket_type="NodeSocketColor")
    face.new_socket("Tint", in_out="INPUT", socket_type="NodeSocketColor")
    amount = face.new_socket("Amount", in_out="INPUT", socket_type="NodeSocketFloat")
    amount.default_value, amount.min_value, amount.max_value = 0.5, 0.0, 1.0
    face.new_socket("Color", in_out="OUTPUT", socket_type="NodeSocketColor")
    nodes, links = group.nodes, group.links
    inp, out = nodes.new("NodeGroupInput"), nodes.new("NodeGroupOutput")
    mix = nodes.new("ShaderNodeMix")
    mix.data_type = "RGBA"
    color_in = [s for s in mix.inputs if s.type == "RGBA"]
    color_out = next(s for s in mix.outputs if s.type == "RGBA")
    links.new(inp.outputs["Amount"], mix.inputs["Factor"])
    links.new(inp.outputs["Color"], color_in[0])
    links.new(inp.outputs["Tint"], color_in[1])
    links.new(color_out, out.inputs["Color"])
    return group


def main():
    args = parse_args()
    group = bpy.data.node_groups.get("NG_Tint") or tint_group()
    mat = bpy.data.materials.new(args.material)
    mat.use_nodes = True
    nodes, links = mat.node_tree.nodes, mat.node_tree.links
    bsdf = next(n for n in nodes if n.type == "BSDF_PRINCIPLED")
    use = nodes.new("ShaderNodeGroup")
    use.node_tree = group
    use.inputs["Tint"].default_value = (0.8, 0.1, 0.1, 1.0)
    links.new(use.outputs["Color"], bsdf.inputs["Base Color"])
    if not bsdf.inputs["Base Color"].is_linked:
        print("make_node_group: the group's output isn't linked")
        sys.exit(1)
    print(f"{mat.name} uses {group.name} with inputs {[s.name for s in use.inputs]}")
    if args.save:
        bpy.ops.wm.save_as_mainfile(filepath=args.save)


if __name__ == "__main__":
    main()

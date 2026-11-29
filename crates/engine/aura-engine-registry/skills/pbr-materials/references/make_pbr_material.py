"""Build a PBR material from a texture set or values and assign it.
Tested on Blender 4.2.9 LTS and 4.5 LTS.

    blender -b asset.blend --python make_pbr_material.py -- --name M_Wood [--object SM_Crate]
        [--textures /path/T_Wood] [--color R G B] [--metallic 0] [--roughness 0.5] [--save]

--textures looks for <prefix>_D, _N and _ORM with .png/.jpg/.tga/.exr.
"""
import argparse
import os
import sys

import bpy

EXTENSIONS = (".png", ".jpg", ".jpeg", ".tga", ".exr")


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(prog="make_pbr_material")
    parser.add_argument("--name", required=True)
    parser.add_argument("--object", help="assign to this object")
    parser.add_argument("--textures", help="path prefix of the texture set")
    parser.add_argument("--color", type=float, nargs=3, default=(0.8, 0.8, 0.8))
    parser.add_argument("--metallic", type=float, default=0.0)
    parser.add_argument("--roughness", type=float, default=0.5)
    parser.add_argument("--save", action="store_true")
    return parser.parse_args(argv)


def find(prefix, suffix):
    for ext in EXTENSIONS:
        path = f"{prefix}_{suffix}{ext}"
        if os.path.exists(path):
            return path
    return None


def image_node(nodes, path, non_color, x, y):
    node = nodes.new("ShaderNodeTexImage")
    node.image = bpy.data.images.load(path, check_existing=True)
    if non_color:
        node.image.colorspace_settings.name = "Non-Color"
    node.location = (x, y)
    return node


def build(args):
    mat = bpy.data.materials.get(args.name) or bpy.data.materials.new(args.name)
    mat.use_nodes = True
    nodes, links = mat.node_tree.nodes, mat.node_tree.links
    bsdf = next(n for n in nodes if n.type == "BSDF_PRINCIPLED")
    bsdf.inputs["Base Color"].default_value = (*args.color, 1.0)
    bsdf.inputs["Metallic"].default_value = args.metallic
    bsdf.inputs["Roughness"].default_value = args.roughness
    if not args.textures:
        return mat
    if path := find(args.textures, "D"):
        links.new(image_node(nodes, path, False, -500, 300).outputs["Color"], bsdf.inputs["Base Color"])
    if path := find(args.textures, "N"):
        normal = nodes.new("ShaderNodeNormalMap")
        normal.location = (-250, -300)
        links.new(image_node(nodes, path, True, -500, -300).outputs["Color"], normal.inputs["Color"])
        links.new(normal.outputs["Normal"], bsdf.inputs["Normal"])
    if path := find(args.textures, "ORM"):
        split = nodes.new("ShaderNodeSeparateColor")
        split.location = (-250, 0)
        links.new(image_node(nodes, path, True, -500, 0).outputs["Color"], split.inputs["Color"])
        links.new(split.outputs["Green"], bsdf.inputs["Roughness"])
        links.new(split.outputs["Blue"], bsdf.inputs["Metallic"])
    return mat


def main():
    args = parse_args()
    mat = build(args)
    if args.object:
        obj = bpy.data.objects.get(args.object)
        if obj is None or obj.type != "MESH":
            print(f"make_pbr_material: no mesh named {args.object!r}")
            sys.exit(1)
        obj.data.materials.clear()
        obj.data.materials.append(mat)
    linked = [n.bl_idname for n in mat.node_tree.nodes if n.type == "TEX_IMAGE"]
    print(f"material {mat.name}: {len(linked)} texture(s)")
    if args.save:
        bpy.ops.wm.save_mainfile()


if __name__ == "__main__":
    main()

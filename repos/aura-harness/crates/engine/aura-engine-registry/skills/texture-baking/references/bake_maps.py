"""Bake AO and a tangent-space normal map for one object with Cycles.
Tested on Blender 4.2.9 LTS and 4.5 LTS (CPU).

    blender -b asset.blend --python bake_maps.py -- --low SM_Crate [--high SM_Crate_High]
        [--size 1024] [--samples 32] [--out-dir //textures] [--directx]

The low object needs a UV map and a material. Saves T_<name>_AO.png and
T_<name>_N.png. --directx bakes the normal map for Unreal (green flipped).
"""
import argparse
import os
import sys

import bpy


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(prog="bake_maps")
    parser.add_argument("--low", required=True)
    parser.add_argument("--high")
    parser.add_argument("--size", type=int, default=1024)
    parser.add_argument("--samples", type=int, default=32)
    parser.add_argument("--out-dir", default="//textures")
    parser.add_argument("--directx", action="store_true")
    return parser.parse_args(argv)


def target_image(low, name, size):
    image = bpy.data.images.new(name, size, size, alpha=False)
    image.colorspace_settings.name = "Non-Color"
    tree = low.active_material.node_tree
    node = tree.nodes.get("Bake Target") or tree.nodes.new("ShaderNodeTexImage")
    node.name = "Bake Target"
    node.image = image
    tree.nodes.active = node
    return image


def bake(kind, low, high, args, short):
    base = low.name[3:] if low.name.startswith("SM_") else low.name
    image = target_image(low, f"T_{base}_{short}", args.size)
    bpy.ops.object.select_all(action="DESELECT")
    if high:
        high.select_set(True)
    low.select_set(True)
    bpy.context.view_layer.objects.active = low
    options = {"type": kind, "margin": 16, "use_selected_to_active": high is not None}
    if high:
        options["cage_extrusion"] = 0.02
    if kind == "NORMAL":
        options["normal_space"] = "TANGENT"
        options["normal_g"] = "NEG_Y" if args.directx else "POS_Y"
    bpy.ops.object.bake(**options)
    out_dir = bpy.path.abspath(args.out_dir)
    os.makedirs(out_dir, exist_ok=True)
    image.filepath_raw = os.path.join(out_dir, f"{image.name}.png")
    image.file_format = "PNG"
    image.save()
    print(f"baked {kind} to {image.filepath_raw}")


def main():
    args = parse_args()
    low = bpy.data.objects.get(args.low)
    high = bpy.data.objects.get(args.high) if args.high else None
    if low is None or not low.data.uv_layers or low.active_material is None:
        print(f"bake_maps: {args.low!r} needs to exist with a UV map and a material")
        sys.exit(1)
    if args.high and high is None:
        print(f"bake_maps: no object named {args.high!r}")
        sys.exit(1)
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.samples = args.samples
    scene.cycles.device = "CPU"
    bake("AO", low, high, args, "AO")
    bake("NORMAL", low, high, args, "N")


if __name__ == "__main__":
    main()

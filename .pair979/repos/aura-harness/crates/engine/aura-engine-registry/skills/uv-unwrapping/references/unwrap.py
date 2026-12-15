"""Smart UV project and pack meshes, and print their texel density.
Tested on Blender 4.2.9 LTS and 4.5 LTS.

    blender -b asset.blend --python unwrap.py -- [--all] [--texture-size 1024] [--margin 0.01] [--save]

Without --all, only meshes that have no UV map are unwrapped.
"""
import argparse
import math
import sys

import bmesh
import bpy


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(prog="unwrap")
    parser.add_argument("--all", action="store_true", help="unwrap meshes that have UVs too")
    parser.add_argument("--texture-size", type=int, default=1024)
    parser.add_argument("--margin", type=float, default=0.01)
    parser.add_argument("--save", action="store_true")
    return parser.parse_args(argv)


def unwrap(obj, margin):
    if not obj.data.uv_layers:
        obj.data.uv_layers.new(name="UVMap")
    bpy.ops.object.select_all(action="DESELECT")
    obj.select_set(True)
    bpy.context.view_layer.objects.active = obj
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.smart_project(angle_limit=math.radians(66), island_margin=margin)
    bpy.ops.uv.pack_islands(margin=margin, rotate=True)
    bpy.ops.object.mode_set(mode="OBJECT")


def texel_density(obj, texture_size):
    """Pixels per meter: sqrt(UV area / world area) times the texture size."""
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    bm.transform(obj.matrix_world)
    uv = bm.loops.layers.uv.active
    world = uv_area = 0.0
    for face in bm.faces:
        world += face.calc_area()
        coords = [loop[uv].uv for loop in face.loops]
        uv_area += abs(sum(a.x * b.y - b.x * a.y for a, b in zip(coords, coords[1:] + coords[:1]))) / 2
    bm.free()
    return math.sqrt(uv_area / world) * texture_size if world > 0 else 0.0


def main():
    args = parse_args()
    meshes = [o for o in bpy.context.scene.objects if o.type == "MESH"]
    for obj in meshes:
        if args.all or not obj.data.uv_layers:
            unwrap(obj, args.margin)
            print(f"unwrapped {obj.name}")
    for obj in meshes:
        if obj.data.uv_layers:
            print(f"{obj.name}: {texel_density(obj, args.texture_size):.0f} px/m at {args.texture_size}px")
    if args.save:
        bpy.ops.wm.save_mainfile()


if __name__ == "__main__":
    main()

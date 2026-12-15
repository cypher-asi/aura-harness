"""Make decimated LOD copies of a mesh. Tested on Blender 4.2.9 LTS and 4.5 LTS.

    blender -b asset.blend --python make_lods.py -- --object SM_Crate [--count 3] [--ratio 0.5] [--save]

The source becomes <name>_LOD0; each LODn keeps ratio**n of its faces.
Prints the triangle count of each LOD.
"""
import argparse
import sys

import bpy


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(prog="make_lods")
    parser.add_argument("--object", required=True)
    parser.add_argument("--count", type=int, default=3, help="LODs besides LOD0")
    parser.add_argument("--ratio", type=float, default=0.5)
    parser.add_argument("--save", action="store_true")
    return parser.parse_args(argv)


def triangles(obj):
    return sum(len(p.vertices) - 2 for p in obj.data.polygons)


def make_lod(source, base, level, ratio):
    lod = source.copy()
    lod.data = source.data.copy()
    lod.name = lod.data.name = f"{base}_LOD{level}"
    for collection in source.users_collection:
        collection.objects.link(lod)
    decimate = lod.modifiers.new("Decimate", "DECIMATE")
    decimate.ratio = ratio ** level
    decimate.use_collapse_triangulate = True
    with bpy.context.temp_override(object=lod, active_object=lod, selected_objects=[lod]):
        bpy.ops.object.modifier_apply(modifier=decimate.name)
    return lod


def main():
    args = parse_args()
    source = bpy.data.objects.get(args.object)
    if source is None or source.type != "MESH":
        print(f"make_lods: no mesh named {args.object!r}")
        sys.exit(1)
    base = args.object.removesuffix("_LOD0")
    source.name = source.data.name = f"{base}_LOD0"
    lods = [source] + [make_lod(source, base, n, args.ratio) for n in range(1, args.count + 1)]
    for lod in lods:
        print(f"{lod.name}: {triangles(lod)} triangles")
    if args.save:
        bpy.ops.wm.save_mainfile()


if __name__ == "__main__":
    main()

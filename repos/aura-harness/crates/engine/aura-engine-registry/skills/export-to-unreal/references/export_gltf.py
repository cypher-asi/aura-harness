"""Export the open file (or the selection) as one binary glTF.
Tested on Blender 4.2.9 LTS and 4.5 LTS.

    blender -b asset.blend --python export_gltf.py -- --out /tmp/asset.glb [--selected]
"""
import argparse
import os
import sys

import bpy


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(prog="export_gltf")
    parser.add_argument("--out", required=True)
    parser.add_argument("--selected", action="store_true")
    return parser.parse_args(argv)


def main():
    args = parse_args()
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    bpy.ops.export_scene.gltf(
        filepath=args.out,
        export_format="GLB",
        use_selection=args.selected,
        export_apply=True,
    )
    if not os.path.exists(args.out):
        print(f"export_gltf: {args.out} was not written")
        sys.exit(1)
    print(f"exported {args.out} ({os.path.getsize(args.out)} bytes)")


if __name__ == "__main__":
    main()

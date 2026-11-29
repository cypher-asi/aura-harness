"""Template for a headless Blender script. Tested on Blender 4.2.9 LTS and 4.5 LTS.

    blender -b --factory-startup --python headless_template.py -- --out /tmp/out.blend

Exits 1 on any error, so a shell or CI sees the failure.
"""
import argparse
import sys
import traceback

import bpy


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(prog="headless_template")
    parser.add_argument("--out", help="where to save the .blend (optional)")
    return parser.parse_args(argv)


def build():
    """The work: here, add a mesh object from data, no operators needed."""
    mesh = bpy.data.meshes.new("SM_Example")
    verts = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0)]
    mesh.from_pydata(verts, [], [(0, 1, 2, 3)])
    mesh.validate()
    obj = bpy.data.objects.new("SM_Example", mesh)
    bpy.context.scene.collection.objects.link(obj)
    return obj


def main():
    args = parse_args()
    obj = build()
    print(f"built {obj.name} with {len(obj.data.vertices)} vertices on Blender {bpy.app.version_string}")
    if args.out:
        bpy.ops.wm.save_as_mainfile(filepath=args.out)
        print(f"saved {args.out}")


if __name__ == "__main__":
    try:
        main()
    except Exception:
        traceback.print_exc()
        sys.exit(1)

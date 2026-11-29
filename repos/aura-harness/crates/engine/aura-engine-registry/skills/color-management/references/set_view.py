"""Set the view transform, look and exposure; list what this Blender offers.
Tested on Blender 4.2.9 LTS and 4.5 LTS.

    blender -b scene.blend --python set_view.py -- [--view AgX] [--look "AgX - Punchy"]
        [--exposure 0] [--list] [--save]
"""
import argparse
import sys

import bpy


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(prog="set_view")
    parser.add_argument("--view", default="AgX")
    parser.add_argument("--look", default="None")
    parser.add_argument("--exposure", type=float, default=0.0)
    parser.add_argument("--list", action="store_true", help="list views and looks")
    parser.add_argument("--save", action="store_true")
    return parser.parse_args(argv)


def options(owner, prop):
    """The values `prop` takes. Views and looks come from the OpenColorIO
    config, so they are a dynamic enum: Blender lists them in the error it
    raises for a value that isn't one."""
    current = getattr(owner, prop)
    try:
        setattr(owner, prop, "\x01not a value")
    except TypeError as error:
        listed = str(error).rsplit("(", 1)[-1].rstrip(")")
        return [part.strip(" '") for part in listed.split("', '")]
    finally:
        setattr(owner, prop, current)
    return [current]


def main():
    args = parse_args()
    view = bpy.context.scene.view_settings
    views = options(view, "view_transform")
    if args.list:
        print(f"views: {views}")
    if args.view not in views:
        print(f"set_view: no view {args.view!r} here; there are {views}")
        sys.exit(1)
    view.view_transform = args.view
    looks = options(view, "look")
    if args.list:
        print(f"looks for {args.view}: {looks}")
    if args.look not in looks:
        print(f"set_view: no look {args.look!r} for {args.view}; there are {looks}")
        sys.exit(1)
    view.look = args.look
    view.exposure = args.exposure
    print(f"view: {view.view_transform}, look {view.look}, exposure {view.exposure}, "
          f"display {bpy.context.scene.display_settings.display_device}")
    if args.save:
        bpy.ops.wm.save_mainfile()


if __name__ == "__main__":
    main()

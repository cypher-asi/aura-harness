"""Check object, material and image names against Unreal-style prefixes.
Tested on Blender 4.2.9 LTS and 4.5 LTS.

    blender -b asset.blend --python check_names.py -- [--fix-data-names] [--strict]

--fix-data-names renames each mesh's data to its object's name.
--strict exits 1 when a name doesn't match.
"""
import argparse
import re
import sys

import bpy

OBJECT = re.compile(r"^(SM|SK|UCX|UBX|USP|UCP)_[A-Z][A-Za-z0-9]*(_[A-Za-z0-9]+)*$")
MATERIAL = re.compile(r"^MI?_[A-Z][A-Za-z0-9]*(_[A-Za-z0-9]+)*$")
TEXTURE = re.compile(r"^T_[A-Z][A-Za-z0-9]*(_[A-Za-z0-9]+)*$")


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(prog="check_names")
    parser.add_argument("--fix-data-names", action="store_true")
    parser.add_argument("--strict", action="store_true")
    return parser.parse_args(argv)


def main():
    args = parse_args()
    bad = []
    for obj in bpy.context.scene.objects:
        if obj.type in {"MESH", "ARMATURE"}:
            if obj.type == "MESH" and not OBJECT.match(obj.name):
                bad.append(("object", obj.name))
            if args.fix_data_names and obj.data.name != obj.name:
                obj.data.name = obj.name
    for mat in bpy.data.materials:
        if mat.users and not mat.is_grease_pencil and not MATERIAL.match(mat.name):
            bad.append(("material", mat.name))
    for image in bpy.data.images:
        if image.users and image.source == "FILE" and not TEXTURE.match(image.name.rsplit(".", 1)[0]):
            bad.append(("texture", image.name))
    for kind, name in bad:
        print(f"NAME    {kind} {name!r} doesn't match the convention")
    print(f"check_names: {len(bad)} name(s) to fix")
    if args.strict and bad:
        sys.exit(1)


if __name__ == "__main__":
    main()

"""Validate every mesh object in the open scene. Tested on Blender 4.2.9 LTS and 4.5 LTS.

    blender -b asset.blend --python validate_scene.py -- [--json report.json] [--strict]

Prints one line per finding. With --strict, exits 1 when any error is found.
"""
import argparse
import json
import re
import sys

import bpy

DEFAULT_NAME = re.compile(r"^(Cube|Sphere|Plane|Cylinder|Cone|Torus|Suzanne|Material|Mesh|Object)(\.\d{3})?$")


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(prog="validate_scene")
    parser.add_argument("--json", help="write the findings to this file")
    parser.add_argument("--strict", action="store_true", help="exit 1 when there are errors")
    return parser.parse_args(argv)


def check_object(obj):
    found = []

    def add(level, what):
        found.append({"object": obj.name, "level": level, "check": what})

    if any(abs(s - 1.0) > 1e-4 for s in obj.scale):
        add("error", f"scale not applied {tuple(round(s, 3) for s in obj.scale)}")
    if any(abs(r) > 1e-4 for r in obj.rotation_euler):
        add("error", "rotation not applied")
    if any(s < 0 for s in obj.scale):
        add("error", "negative scale")
    mesh = obj.data
    if not mesh.uv_layers:
        add("error", "no UV map")
    if not obj.material_slots or any(slot.material is None for slot in obj.material_slots):
        add("error", "no material or an empty material slot")
    ngons = sum(1 for poly in mesh.polygons if poly.loop_total > 4)
    if ngons:
        add("warning", f"{ngons} n-gon(s)")
    used = set()
    for poly in mesh.polygons:
        used.update(poly.vertices)
    edge_verts = set()
    face_edges = {key for poly in mesh.polygons for key in poly.edge_keys}
    loose_edges = [e for e in mesh.edges if e.key not in face_edges]
    for e in mesh.edges:
        edge_verts.update(e.vertices)
    loose_verts = len(mesh.vertices) - len(used | edge_verts)
    if loose_verts:
        add("warning", f"{loose_verts} loose vertex(es)")
    if loose_edges:
        add("warning", f"{len(loose_edges)} loose edge(s)")
    names = [obj.name] + [slot.material.name for slot in obj.material_slots if slot.material]
    for name in names:
        if DEFAULT_NAME.match(name):
            add("warning", f"default name {name!r}")
    return found


def main():
    args = parse_args()
    findings = []
    for obj in bpy.context.scene.objects:
        if obj.type == "MESH":
            findings.extend(check_object(obj))
    for f in findings:
        print(f"{f['level'].upper():7} {f['object']}: {f['check']}")
    errors = sum(1 for f in findings if f["level"] == "error")
    print(f"validate_scene: {errors} error(s), {len(findings) - errors} warning(s)")
    if args.json:
        with open(args.json, "w", encoding="utf-8") as out:
            json.dump(findings, out, indent=2)
    if args.strict and errors:
        sys.exit(1)


if __name__ == "__main__":
    main()

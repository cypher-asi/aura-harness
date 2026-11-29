#!/usr/bin/env bash
# Run every Blender script the built-in 3D skills ship with, headless, on the
# Blender given as $BLENDER (default: `blender` on PATH), in a scratch folder.
# Fails on the first script that errors. Not part of `cargo test`: it needs
# Blender. Usage:
#
#   BLENDER=/opt/blender-4.2.9-linux-x64/blender bash scripts/test_blender_skills.sh
set -euo pipefail

B="${BLENDER:-blender}"
S="$(cd "$(dirname "$0")/.." && pwd)/crates/engine/aura-engine-registry/skills"
W="$(mktemp -d)"
trap 'rm -rf "$W"' EXIT
run() { "$B" -b --factory-startup --python-exit-code 1 "$@" >"$W/last.log" 2>&1 || { cat "$W/last.log"; echo "FAILED: $*"; exit 1; }; }
open() { "$B" -b "$1" --python-exit-code 1 "${@:2}" >"$W/last.log" 2>&1 || { cat "$W/last.log"; echo "FAILED: $*"; exit 1; }; }
step() { echo "== $1"; }

"$B" --version | head -1

step "blender-python-basics"
run --python "$S/blender-python-basics/references/headless_template.py" -- --out "$W/template.blend"

step "scene-validation (a bad file must fail --strict)"
run --python-expr "
import bpy
c = bpy.data.objects['Cube']; c.scale = (2, 2, 2)
c.data.uv_layers.remove(c.data.uv_layers[0]); c.data.materials.clear()
bpy.ops.wm.save_as_mainfile(filepath='$W/bad.blend')"
if "$B" -b "$W/bad.blend" --python "$S/scene-validation/references/validate_scene.py" -- --strict >/dev/null 2>&1; then
  echo "FAILED: validate_scene passed a bad file"; exit 1
fi
open "$W/bad.blend" --python "$S/scene-validation/references/validate_scene.py" -- --json "$W/report.json"

step "asset-naming"
run --python "$S/asset-naming/references/check_names.py" -- --fix-data-names

step "export-to-unreal"
run --python "$S/export-to-unreal/references/export_fbx.py" -- --out-dir "$W/export"
run --python "$S/export-to-unreal/references/export_gltf.py" -- --out "$W/export/scene.glb"

step "modeling-basics"
run --python "$S/modeling-basics/references/hard_surface_finish.py" -- --angle 30

step "uv-unwrapping"
open "$W/bad.blend" --python "$S/uv-unwrapping/references/unwrap.py" -- --texture-size 1024

step "pbr-materials"
mkdir -p "$W/tex"
run --python-expr "
import bpy
for s, c in [('D', (0.5, 0.3, 0.1, 1)), ('N', (0.5, 0.5, 1, 1)), ('ORM', (1, 0.6, 0, 1))]:
    i = bpy.data.images.new('T_Wood_' + s, 8, 8); i.pixels = list(c) * 64
    i.filepath_raw = '$W/tex/T_Wood_' + s + '.png'; i.file_format = 'PNG'; i.save()"
run --python "$S/pbr-materials/references/make_pbr_material.py" -- --name M_Wood --object Cube --textures "$W/tex/T_Wood"

step "texture-baking"
run --python-expr "
import bpy
bpy.ops.mesh.primitive_uv_sphere_add(radius=1.05); bpy.context.active_object.name = 'SM_Crate_High'
bpy.data.objects['Cube'].name = 'SM_Crate'
bpy.ops.wm.save_as_mainfile(filepath='$W/bake.blend')"
open "$W/bake.blend" --python "$S/texture-baking/references/bake_maps.py" -- --low SM_Crate --high SM_Crate_High --size 128 --samples 2 --out-dir "$W/baked" --directx
test -s "$W/baked/T_Crate_N.png"

step "geometry-nodes-python"
run --python "$S/geometry-nodes-python/references/make_scatter.py" -- --demo --density 5 --realize

step "shader-nodes-python"
run --python "$S/shader-nodes-python/references/make_node_group.py"

step "lod-generation"
run --python-expr "
import bpy
bpy.ops.mesh.primitive_uv_sphere_add(segments=64, ring_count=32); bpy.context.active_object.name = 'SM_Ball'
bpy.ops.wm.save_as_mainfile(filepath='$W/ball.blend')"
open "$W/ball.blend" --python "$S/lod-generation/references/make_lods.py" -- --object SM_Ball --count 3

step "asset-pipeline"
mkdir -p "$W/batch"; cp "$W/ball.blend" "$W/batch/"
python3 "$S/asset-pipeline/references/batch_run.py" --blender "$B" --script "$S/asset-naming/references/check_names.py" --root "$W/batch"

step "armature-basics"
run --python "$S/armature-basics/references/build_chain_rig.py" -- --demo --bones 3 --save "$W/rig.blend"

step "skin-weights"
open "$W/rig.blend" --python "$S/skin-weights/references/check_weights.py" -- --mesh SK_Arm --rig RIG_Arm --bind --strict --save

step "ik-fk-controls"
open "$W/rig.blend" --python "$S/ik-fk-controls/references/add_ik.py" -- --rig RIG_Arm --bone chain_03 --target chain_ik --pole chain_pole

step "shape-keys"
run --python "$S/shape-keys/references/shape_keys.py" -- --object Cube --key Puff --driver-object Cube --driver-prop puff

step "rig-export-unreal"
open "$W/rig.blend" --python "$S/rig-export-unreal/references/export_skeletal_fbx.py" -- --rig RIG_Arm --out "$W/export/SK_Arm.fbx"

step "blender-render-settings (Cycles on the CPU)"
run --python "$S/blender-render-settings/references/set_render.py" -- --engine cycles --samples 4 --res 160 90 --out "$W/frame.png" --render
test -s "$W/frame.png"
run --python "$S/blender-render-settings/references/set_render.py" -- --engine eevee --samples 4

step "color-management"
run --python "$S/color-management/references/set_view.py" -- --view AgX --look "AgX - Punchy"

step "lighting-and-cameras"
run --python "$S/lighting-and-cameras/references/three_point.py" -- --target Cube

step "batch-renders"
run --python-expr "
import bpy
s = bpy.context.scene; s.render.engine = 'CYCLES'; s.cycles.samples = 2
s.render.resolution_x, s.render.resolution_y = 64, 36; s.frame_end = 2
bpy.ops.wm.save_as_mainfile(filepath='$W/shot010.blend')"
python3 "$S/batch-renders/references/render_queue.py" --blender "$B" --out "$W/renders/{stem}/frame_####" --frames 1-2 --chunk 1 --device CPU "$W/shot010.blend"

step "Unreal scripts compile (untested in Unreal)"
for f in "$S"/ue-*/references/*.py "$S"/unreal-rendering/references/*.py; do
  python3 -c "import ast, sys; ast.parse(open(sys.argv[1]).read())" "$f"
done

echo "all Blender skill scripts passed on $("$B" --version | head -1)"

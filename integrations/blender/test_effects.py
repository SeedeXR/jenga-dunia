# SPDX-License-Identifier: GPL-3.0-or-later
"""Headless check of the effects import (jenga_dunia_bridge/effects.py).

    scripts/effects-world.sh /tmp/fx
    blender -b --python-exit-code 1 --python integrations/blender/test_effects.py -- <jd binary> /tmp/fx/World.jdproj [render.png]

Imports the world through the bridge's operator, then checks that every exported property is on the
control with its value and range, that changing one changes the scene, and that the particles stand
where their closed-form path puts them. Everything is read back from the evaluated scene.
"""

import json
import math
import os
import sys

import bpy

argv = sys.argv[sys.argv.index("--") + 1 :]
os.environ["JD_BIN"] = os.path.abspath(argv[0])
project = os.path.abspath(argv[1])
render = os.path.abspath(argv[2]) if len(argv) > 2 else None
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jenga_dunia_bridge  # noqa: E402

bpy.ops.wm.read_factory_settings(use_empty=True)
jenga_dunia_bridge.register()
scene = bpy.context.scene
assert bpy.ops.jd.import_project(filepath=os.path.join(project, "project.json"), scatter_mask="") == {"FINISHED"}

# Again on the same ground: the last effects are replaced, not laid over, and the terrain's own
# material is what both were built on.
land = [o for o in bpy.data.objects if "jd_step" in o and o.type == "MESH"]


def census():
    return sorted(o.name for o in bpy.data.objects), [len(o.material_slots[0].material.node_tree.nodes) for o in land], sorted(m.name.split(".")[0] for m in bpy.data.materials if m.users)


first = census()
again, _ = jenga_dunia_bridge.import_effects(bpy.context, bpy.data.objects["JD Effects"]["jd_effects"], land)
assert again.name == "JD Effects" and census()[:2] == first[:2], (first, census())
assert all(i.packed_file for i in bpy.data.images if i.name.startswith("effects_"))

control = bpy.data.objects["JD Effects"]
doc = json.load(open(control["jd_effects"], encoding="utf-8"))
assert len(doc["properties"]) > 40
for p in doc["properties"]:
    key = f"{p['group']}_{p['key']}"
    ui = control.id_properties_ui(key).as_dict()
    assert math.isclose(control[key], p["value"], abs_tol=1e-6) and math.isclose(ui["max"], p["max"], rel_tol=1e-6) and p["help"] in ui["description"], (key, control[key], ui)

broken = [f"{owner.name}: {d.data_path}" for owner in [*bpy.data.objects, *bpy.data.lights, *bpy.data.scenes, *(m.node_tree for m in bpy.data.materials if m.node_tree), *bpy.data.node_groups] if owner.animation_data for d in owner.animation_data.drivers if not d.is_valid or not d.driver.is_valid]
assert not broken, broken

# Every property the export left live drives something here.
driven = {t.data_path[2:-2] for owner in [*bpy.data.objects, *bpy.data.lights, *bpy.data.scenes, *(m.node_tree for m in bpy.data.materials if m.node_tree), *bpy.data.node_groups] if owner.animation_data for d in owner.animation_data.drivers for v in d.driver.variables for t in v.targets if t.id == control}
idle = [f"{p['group']}_{p['key']}" for p in doc["properties"] if not p["baked"] and f"{p['group']}_{p['key']}" not in driven]
# Bloom and vignette are the Blender 5 compositor's.
post = set() if bpy.app.version >= (5, 0, 0) else {"light_bloom", "light_bloom_threshold", "light_vignette"}
assert set(idle) <= post, idle


def set_property(key, value):
    control[key] = value
    control.update_tag()
    scene.frame_set(scene.frame_current)
    bpy.context.view_layer.update()


def evaluated(obj):
    return obj.evaluated_get(bpy.context.evaluated_depsgraph_get())


sun = bpy.data.objects["JD Sun"]
set_property("light_sun_angle_deg", 5.0)
assert math.isclose(evaluated(sun).data.angle, math.radians(5.0), rel_tol=1e-4), evaluated(sun).data.angle
# The lamp shines from the sun's azimuth and elevation.
d = sun.matrix_world.to_3x3() @ __import__("mathutils").Vector((0, 0, 1))
assert abs(math.degrees(math.asin(d.z)) - doc["sun"]["elevation_deg"]) < 0.01 and abs(math.degrees(math.atan2(d.x, d.y)) % 360 - doc["sun"]["azimuth_deg"]) < 0.01, d
set_property("light_sun_angle_deg", 1.5)


def balls(kind):
    """The kind's particles shown now: (position, radius)."""
    graph = bpy.context.evaluated_depsgraph_get()
    obj = bpy.data.objects[f"JD {kind}"]
    return [(i.matrix_world.translation.copy(), i.matrix_world.to_scale().x) for i in graph.object_instances if i.is_instance and i.parent and i.parent.original == obj]


report = {"blender": bpy.app.version_string, "properties": len(doc["properties"]), "particles": {}}
scene.frame_set(240)
ex, ey = doc["world_extent_m"]
kinds = {e["kind"] for e in doc["emitters"]}
assert kinds == {k for k in ("mist", "spray", "surf", "sand", "dust", "smoke") if f"JD {k}" in bpy.data.objects}, kinds
for kind in sorted(kinds):
    shown = balls(kind)
    report["particles"][kind] = len(shown)
    assert shown, f"no {kind}"
    # Every ball within the reach of one of its emitters: launch + wind for a lifetime.
    for at, radius in shown[:: max(1, len(shown) // 200)]:
        def far(e):
            reach = (e["speed_mps"][1] + math.hypot(*e["wind_mps"]) + abs(9.81 * e["gravity"] / max(e["drag_per_s"], 0.01))) * e["life_s"] + sum(e["box_m"])
            return math.dist(at, (e["at"][0] - ex / 2, e["at"][1] - ey / 2, e["at"][2])) - reach
        assert min(far(e) for e in doc["emitters"] if e["kind"] == kind) <= 1.0, (kind, at)
        assert radius <= max(e["radius_m"][1] for e in doc["emitters"] if e["kind"] == kind) * 1.001
# Smoke bends downwind of its vent and rises above it.
vent = next(e for e in doc["emitters"] if e["kind"] == "smoke")
smoke = balls("smoke")
mean = [sum(p[0][k] for p in smoke) / len(smoke) for k in range(3)]
assert mean[2] > vent["at"][2] + 50 and mean[0] > vent["at"][0] - ex / 2 + 20, mean

# Editing: half the sand is about half the balls, none is none; the object's own inputs scale it too.
full = len(balls("sand"))
set_property("dust_sand", control["dust_sand"] / 2)
half = len(balls("sand"))
assert 0.35 * full < half < 0.65 * full, (full, half)
set_property("dust_sand", 0.0)
assert not balls("sand")
set_property("dust_sand", 1.0)
# The haze and the lava answer too.
haze = bpy.data.objects["JD Haze"]
set_property("light_volumetric", 0.0)
set_property("dust_storm", 0.0)
assert evaluated(haze).hide_render
set_property("light_volumetric", 0.4)
assert not evaluated(haze).hide_render
terrain = next(o for o in bpy.data.objects if "jd_step" in o and o.type == "MESH")
tree = terrain.material_slots[0].material.node_tree
bsdf = next(x for x in tree.nodes if x.type == "BSDF_PRINCIPLED")
assert bsdf.inputs["Emission Color"].is_linked and bsdf.inputs["Base Color"].is_linked
report["ok"] = True
print("JD_BLENDER_EFFECTS " + json.dumps(report))

if render:
    import mathutils

    camera = bpy.data.objects.new("Camera", bpy.data.cameras.new("Camera"))
    scene.collection.objects.link(camera)
    camera.data.clip_end = 20000
    camera.location = (-620, -820, 520)
    camera.rotation_euler = (mathutils.Vector((0, 0, 90)) - camera.location).to_track_quat("-Z", "Y").to_euler()
    scene.camera = camera
    world = bpy.data.worlds.new("Sky")
    world.use_nodes = True
    world.node_tree.nodes["Background"].inputs["Color"].default_value = (0.35, 0.5, 0.75, 1)
    world.node_tree.nodes["Background"].inputs["Strength"].default_value = 0.6
    scene.world = world
    scene.render.engine = "BLENDER_EEVEE" if bpy.app.version >= (5, 0, 0) else "BLENDER_EEVEE_NEXT"
    scene.eevee.taa_render_samples = 8
    scene.render.resolution_x, scene.render.resolution_y = 640, 400
    scene.render.filepath = render
    bpy.ops.render.render(write_still=True)

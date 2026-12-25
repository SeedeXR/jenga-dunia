# SPDX-License-Identifier: GPL-3.0-or-later
"""Headless test of the Mimea plugin's Blender add-on (needs MIMEA_BIN, MIMEA_PRESETS, MIMEA_BLENDER):

    blender -b --python-exit-code 1 --python plugins/mimea/blender/test_mimea.py -- <jd binary>

A fresh 2 048 m / 256² project imported with the Jenga Dunia Bridge, then planted with the add-on
on the imported terrain: both of Mimea's paths (exact copies below its threshold, Geometry Nodes
instances above) hold every plant and none floats over the terrain; on a mesh imported at grid
step 2 the plants stand on that coarser mesh; on a region import they stay inside the region.
"""

import json
import os
import resource
import subprocess
import sys
import tempfile
import time

import bpy
import mathutils

argv = sys.argv[sys.argv.index("--") + 1 :]
jd = os.path.abspath(argv[0])
os.environ["JD_BIN"] = jd
here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(here, "../../../integrations/blender"))
sys.path.insert(0, here)
import jenga_dunia_bridge  # noqa: E402
import jenga_dunia_mimea  # noqa: E402

bpy.ops.wm.read_factory_settings(use_empty=True)
jenga_dunia_bridge.register()
jenga_dunia_mimea.register()

work = tempfile.mkdtemp(prefix="jd-mimea-blender-")
project = os.path.join(work, "Plants.jdproj")
subprocess.run([jd, "new", project, "--extent", "2048", "--resolution", "256"], check=True, capture_output=True)
subprocess.run([jd, "--json", "op", "graph.evaluate", "--project", project], check=True, capture_output=True)


def terrain_of(objects):
    return next(o for o in objects if o.type == "MESH")


def feet(meadow):
    """Every plant's foot: the instancer point clouds, or the visible copies."""
    holders = [o for o in meadow.objects if o.type == "MESH" and o.name.endswith("_instances")]
    if holders:
        return "instanced", [tuple(h.matrix_world @ v.co) for h in holders for v in h.data.vertices]
    shown = [o for o in meadow.objects if o.type == "MESH" and not o.hide_render]
    return "copies", sorted({tuple(round(c, 3) for c in o.matrix_world.translation) for o in shown})


def against(t, points):
    """(highest float, deepest sink) of `points` against the terrain object `t` (rays straight down)."""
    inv = t.matrix_world.inverted()
    errs = []
    for x, y, z in points[:: max(1, len(points) // 60)]:
        ok, loc, *_ = t.ray_cast(inv @ mathutils.Vector((x, y, 10_000.0)), inv.to_3x3() @ mathutils.Vector((0, 0, -1)))
        if ok:
            errs.append(z - (t.matrix_world @ loc).z)
    assert len(errs) >= 20, len(errs)
    return max(errs), -min(errs)


summary = {}
# The whole world at full resolution: both of Mimea's paths.
terrain, _, _ = jenga_dunia_bridge.import_project(bpy.context, jd, project, "height", 0, False, "", 64.0, 1, caves=False, water=False)
t = terrain_of(terrain)
assert t["jd_step"] == 1 and t["jd_layer"] == "height", dict(t)
bpy.context.view_layer.update()
for spacing, species in ((64.0, "oak, grass"), (40.0, "oak,grass")):  # spaces are not another species list; ≈ 1 000 plants (copies), ≈ 2 700 (instanced)
    started = time.perf_counter()
    meadow, report = jenga_dunia_mimea.plant(bpy.context, t, species, spacing_m=spacing, seed=3)
    seconds = time.perf_counter() - started
    bpy.context.view_layer.update()
    kind, pts = feet(meadow)
    assert len(pts) == report["count"], (kind, len(pts), report["count"])
    up, down = against(t, pts)
    assert up < 0.003 and down < 2.0, (kind, up, down)  # never above (mm rounding × slope); sunk ≤ a cell's other split
    summary[f"{report['count']}_plants"] = {"path": kind, "seconds": round(seconds, 2), "max_float_m": round(up, 4), "max_sink_m": round(down, 3),
                                            "peak_rss_mb": round(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 2**20)}
    # The files stay in the project (a saved scene keeps its textures), and the second planting replaced the first.
    assert os.path.realpath(report["path"]).startswith(os.path.realpath(project) + os.sep), report["path"]
    assert sum("mimea_meadow" in c for c in bpy.data.collections) == 1, "planting again must replace"
other, _ = jenga_dunia_mimea.plant(bpy.context, t, "oak", spacing_m=64.0)
assert sum("mimea_meadow" in c for c in bpy.data.collections) == 2, "other species must be a second planting"
for c in (meadow, other):
    bpy.data.collections.remove(c)
for o in terrain:
    bpy.data.objects.remove(o)

# A mesh at grid step 2: the plants stand on that coarser mesh, not on the full-resolution ground.
terrain, _, rep = jenga_dunia_bridge.import_project(bpy.context, jd, project, "height", 2, False, "", 64.0, 1, caves=False, water=False)
t = terrain_of(terrain)
assert t["jd_step"] == 2 == rep["step"], dict(t)
bpy.context.view_layer.update()
meadow, report = jenga_dunia_mimea.plant(bpy.context, t, "oak", spacing_m=64.0)
up, down = against(t, feet(meadow)[1])
assert up < 0.003, ("step 2: a plant floats over the coarse mesh", up)
summary["step_2"] = {"plants": report["count"], "max_float_m": round(up, 4), "max_sink_m": round(down, 3)}
bpy.data.collections.remove(meadow)
for o in terrain:
    bpy.data.objects.remove(o)

# A region import (512..1024 m): the plants stay on its patch.
region = (512.0, 512.0, 1024.0, 1024.0)
terrain, _, _ = jenga_dunia_bridge.import_project(bpy.context, jd, project, "height", 0, False, "", 64.0, 1, caves=False, water=False, region=region)
t = terrain_of(terrain)
assert list(t["jd_region"]) == list(region), list(t["jd_region"])
bpy.context.view_layer.update()
meadow, report = jenga_dunia_mimea.plant(bpy.context, t, "oak", spacing_m=16.0)
pts = feet(meadow)[1]
# Blender x = u − 1024, y = v − 1024.
assert pts and all(512 - 1024 <= x <= 1024 - 1024 and 512 - 1024 <= y <= 1024 - 1024 for x, y, _ in pts), pts[:3]
up, _ = against(t, pts)
assert up < 0.003, ("region: a plant floats", up)
summary["region"] = {"plants": report["count"], "max_float_m": round(up, 4)}
print("MIMEA BLENDER OK " + json.dumps(summary))

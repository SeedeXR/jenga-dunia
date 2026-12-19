# SPDX-License-Identifier: MIT
# Part of the Mimea plugin (plugins/mimea): its Unreal add-on.
"""Place a Jenga Dunia world's Mimea vegetation (`terrain.mimea` → a mimea-instances file, its
weather and the plants' assets) in the open Unreal level, through Mimea's own importer so its wind
and water motion runs: one HISM per variant, each plant's local wind and water in its custom data.

    import jd_mimea
    jd_mimea.place("/path/to/exports/veg/coast.json")            # beside the Landscape
    Tools ▸ Execute Python Script… with JD_MIMEA set to the instances file

Mimea's Unreal module (`mimea_unreal.py`, Mimea's integrations/unreal) must be importable: on the
editor's Python path, or its folder in MIMEA_UNREAL. The plants are in the world-centred export
frame (+x east, +z south, +y up, metres), which Mimea maps to X, Y, Z centimetres; the Landscape's
location is its north-west corner, so the plants go to the Landscape's location + (extent_x × 50,
extent_y × 50, 0) cm, as the caves and the water do. `verify(path)` places them with the Landscape
at the origin (the check builds none) and measures every instance against its row.
"""
import json
import math
import os
import sys
import time

import unreal


def mimea_unreal():
    folder = os.environ.get("MIMEA_UNREAL", "")
    if folder and folder not in sys.path:
        sys.path.insert(0, folder)
    import mimea_unreal as m  # noqa: E402
    return m


def landscape_origin():
    """The level's Landscape location — its north-west corner, where the exported frame's X and Y
    start (Jenga Dunia's integrations/unreal/jd_nav.py reads it the same way) — or the origin."""
    for a in unreal.get_editor_subsystem(unreal.EditorActorSubsystem).get_all_level_actors():
        if isinstance(a, unreal.LandscapeProxy):
            loc = a.get_actor_location()
            return loc.x, loc.y, loc.z
    return 0.0, 0.0, 0.0


def offset_cm(meta, landscape_location_cm=None):
    """Where the world centre sits: the Landscape's location (or the level's Landscape, or the
    origin) + half the world's extent."""
    if landscape_location_cm is None:
        landscape_location_cm = landscape_origin()
    ex, ey = meta["world_extent_m"]
    lx, ly, lz = landscape_location_cm
    return unreal.Vector(lx + ex * 50.0, ly + ey * 50.0, lz)


def place(path, landscape_location_cm=None, dest="/Game/JengaDunia/Mimea"):
    """Import the plants (Mimea's import_meadow) and move them onto the Landscape; returns the actors."""
    meta = json.load(open(path))
    if "world_extent_m" not in meta:
        raise RuntimeError(f"{os.path.basename(path)} has no world_extent_m: re-plant with a jd that writes it")
    actors = mimea_unreal().import_meadow(path, dest=dest)
    at = offset_cm(meta, landscape_location_cm)
    for a in actors:
        a.set_actor_location(at, False, False)
        a.set_folder_path("JengaDunia/" + meta["name"])
    return actors


def verify(path):
    """Place with the Landscape at the origin and compare every instance with its row: position to
    0.1 cm, yaw, scale and the four custom data floats; returns a report (and the time it took)."""
    t0 = time.perf_counter()
    actors = place(path, landscape_location_cm=(0.0, 0.0, 0.0))
    seconds = time.perf_counter() - t0
    meta = json.load(open(path))
    cols = meta["columns"]
    rows = [dict(zip(cols, r)) for r in meta["instances"]]
    ex, ey = meta["world_extent_m"]
    by_variant = {}
    for r in rows:
        by_variant.setdefault(int(r["variant"]), []).append(r)
    worst = {"position_cm": 0.0, "yaw_deg": 0.0, "scale": 0.0, "custom": 0.0}
    placed = 0
    for a in actors:
        hism = a.get_component_by_class(unreal.HierarchicalInstancedStaticMeshComponent)
        name = a.get_actor_label()
        vi = next(i for i, v in enumerate(meta["variants"]) if name == f"{meta['name']}_{v}")  # the whole label: kelp_v0 is not giant_kelp_v0
        mine = by_variant[vi]
        n = hism.get_instance_count()
        assert n == len(mine), (name, n, len(mine))
        for k, r in enumerate(mine):
            t = hism.get_instance_transform(k, True)
            want = ((ex / 2 + r["x"]) * 100.0, (ey / 2 + r["z"]) * 100.0, r["y"] * 100.0)
            got = (t.translation.x, t.translation.y, t.translation.z)
            worst["position_cm"] = max(worst["position_cm"], max(abs(a_ - b_) for a_, b_ in zip(got, want)))
            dyaw = (t.rotation.rotator().yaw - math.degrees(r["yaw"]) + 180.0) % 360.0 - 180.0
            worst["yaw_deg"] = max(worst["yaw_deg"], abs(dyaw))
            worst["scale"] = max(worst["scale"], abs(t.scale3d.x - r["scale"]))
        data = hism.get_editor_property("per_instance_sm_custom_data")
        for k, r in enumerate(mine):
            for c, key in enumerate(("wind", "wind_dir", "water", "water_dir")):
                worst["custom"] = max(worst["custom"], abs(data[k * 4 + c] - r[key]))
        placed += n
    ok = placed == len(rows) and worst["position_cm"] < 0.1 and worst["yaw_deg"] < 0.01 and worst["scale"] < 1e-4 and worst["custom"] < 1e-4
    return {"ok": ok, "plants": len(rows), "placed": placed, "actors": len(actors), "worst": worst, "seconds": round(seconds, 2)}


if __name__ == "__main__" and os.environ.get("JD_MIMEA"):
    report = verify(os.environ["JD_MIMEA"]) if os.environ.get("JD_MIMEA_VERIFY") else {"actors": len(place(os.environ["JD_MIMEA"]))}
    out = os.environ.get("JD_OUT")
    if out:
        json.dump(report, open(out, "w"), indent=1)
    print("JD_MIMEA " + json.dumps(report))

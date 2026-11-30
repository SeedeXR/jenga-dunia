# SPDX-License-Identifier: MIT
"""Place a Jenga Dunia profile's navigation blocks in the Unreal editor: one NavModifierVolume
(NavArea_Null) per box of `nav.json` — water, holes and painted no-go areas that the navmesh, which
judges slope by itself, cannot see.

    Tools ▸ Execute Python Script… with JD_PROFILE set to the profile folder, or
    import jd_nav; jd_nav.build("/path/to/exports/unreal")

`nav.json` is in metres: u east, v north from the south-west corner, z up (absolute). The Landscape's
frame is X east, Y south (the heightmap's row 0 is north), Z up, in centimetres, from the Landscape's
location (its north-west corner; the world origin when the level has no Landscape yet). A spawned volume
carries the editor's 200 cm cube brush, so each box is that cube scaled to its size. Rebuild the
navigation (Build ▸ Build Paths) afterwards.
"""

import json
import os

import unreal


def landscape_origin():
    """The level's Landscape location — its north-west corner, where the exported frame's X and Y
    start — or the world origin when there is none yet."""
    for a in unreal.get_editor_subsystem(unreal.EditorActorSubsystem).get_all_level_actors():
        if isinstance(a, unreal.LandscapeProxy):
            loc = a.get_actor_location()
            return loc.x, loc.y
    return 0.0, 0.0


def _centre_cm(lo, hi, extent_v, origin=(0.0, 0.0)):
    return unreal.Vector(origin[0] + (lo[0] + hi[0]) / 2 * 100, origin[1] + (extent_v - (lo[1] + hi[1]) / 2) * 100,
                         (lo[2] + hi[2]) / 2 * 100)


def build(profile):
    """Spawn `JD_Nav_<n>` volumes for nav.json's boxes; returns a summary."""
    doc = json.load(open(os.path.join(profile, "nav.json")))
    acts = unreal.get_editor_subsystem(unreal.EditorActorSubsystem)
    for old in acts.get_all_level_actors():
        if old.get_actor_label().startswith("JD_Nav_"):
            acts.destroy_actor(old)
    ev, origin = float(doc["extent_m"][1]), landscape_origin()
    for i, b in enumerate(doc["boxes"]):
        lo, hi = b["min_m"], b["max_m"]
        v = acts.spawn_actor_from_class(unreal.NavModifierVolume, _centre_cm(lo, hi, ev, origin))
        v.set_actor_label(f"JD_Nav_{i}")
        v.set_actor_scale3d(unreal.Vector((hi[0] - lo[0]) / 2, (hi[1] - lo[1]) / 2, (hi[2] - lo[2]) / 2))
        v.set_area_class(unreal.NavArea_Null)
    # The file's slope on the level's navmesh (RecastNavMesh actors), else on the class default
    # for this session — Project Settings ▸ Navigation Mesh ▸ Agent Max Slope keeps it.
    navmeshes = [a for a in acts.get_all_level_actors() if isinstance(a, unreal.RecastNavMesh)]
    for target in navmeshes or [unreal.get_default_object(unreal.RecastNavMesh)]:
        target.set_editor_property("agent_max_slope", float(doc["max_slope_deg"]))
    slope = (navmeshes or [unreal.get_default_object(unreal.RecastNavMesh)])[0].get_editor_property("agent_max_slope")
    return {"volumes": len(doc["boxes"]), "max_slope_deg": doc["max_slope_deg"], "agent_max_slope": float(slope),
            "slope_set_on": "level navmesh" if navmeshes else "class default (this session)",
            "landscape_origin_cm": list(origin)}


def verify(profile):
    """The check's test: build, then read every volume back — its bounds must be its box (to a
    centimetre) and its area NavArea_Null. The navmesh itself builds in editor ticks a one-shot
    headless script does not get; the Unity check proves the blocking on a built navmesh."""
    summary = build(profile)
    doc = json.load(open(os.path.join(profile, "nav.json")))
    ev = float(doc["extent_m"][1])
    acts = unreal.get_editor_subsystem(unreal.EditorActorSubsystem)
    vols = {a.get_actor_label(): a for a in acts.get_all_level_actors() if a.get_actor_label().startswith("JD_Nav_")}
    placed = 0
    for i, b in enumerate(doc["boxes"]):
        v = vols.get(f"JD_Nav_{i}")
        if v is None:
            continue
        origin, half = v.get_actor_bounds(False)
        want = _centre_cm(b["min_m"], b["max_m"], ev, landscape_origin())
        size = [(b["max_m"][k] - b["min_m"][k]) * 50 for k in range(3)]
        ok = (origin - want).length() < 1 and all(abs(h - s) < 1 for h, s in zip((half.x, half.y, half.z), size))
        placed += ok and v.get_editor_property("area_class") == unreal.NavArea_Null.static_class()
    return dict(summary, placed=placed)


if __name__ == "__main__" and os.environ.get("JD_PROFILE"):
    print(json.dumps(build(os.environ["JD_PROFILE"])))

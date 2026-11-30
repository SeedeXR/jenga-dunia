"""Place Jenga Dunia region meshes (`terrain.export_mesh {region_m}` → `<file>.jd-region.json`) in
the open Unreal level, where they sit in the world.

    import jd_region
    jd_region.place("/path/to/region.glb.jd-region.json", landscape_location_cm=(0, 0, 0))

Interchange maps the file's +x → X (east), +z → Y (south), +y → Z (up), metres → cm (measured
headlessly on the caves, water, roads and cliffs). A region in the world's frame goes where the
caves go — the Landscape's location + (extent_x × 50, extent_y × 50, 0) cm; a centred one
(`region_centred`) at the Landscape's location + ((extent_x / 2 + x) × 100, (extent_y / 2 + z) × 100, 0) cm,
(x, z) its `region_centre_m`, with the world's extent. `verify(dir)` places every region sidecar in
a folder and measures each against its probes (the region's corner samples).
"""
import hashlib, json, os, re
import unreal


def location_cm(doc, landscape_location_cm=(0.0, 0.0, 0.0)):
    ex, ey = doc["world_extent_m"]
    x, z = doc["region_centre_m"] if doc["centred"] else (0.0, 0.0)
    lx, ly, lz = landscape_location_cm
    return unreal.Vector(lx + (ex / 2 + x) * 100.0, ly + (ey / 2 + z) * 100.0, lz)


def place(sidecar, landscape_location_cm=(0.0, 0.0, 0.0), dest="/Game/JengaDunia/Regions"):
    # Each region in its own folder (named by a hash of its file): Interchange may name the asset
    # after the glTF node, which every export shares, so two regions must never meet in one folder.
    """Import the region's mesh and spawn it at its place; returns (actor, static mesh, sidecar doc)."""
    with open(sidecar, encoding="utf-8") as f:
        doc = json.load(f)
    path = os.path.join(os.path.dirname(sidecar), os.path.basename(doc["file"]))
    if not os.path.exists(path):
        raise RuntimeError(f"{os.path.basename(sidecar)} names {doc['file']}, which is not beside it")
    task = unreal.AssetImportTask()
    folder = dest + "/R_" + hashlib.md5(doc["file"].encode()).hexdigest()[:8]
    for k, v in (("filename", path), ("destination_path", folder), ("automated", True), ("replace_existing", True), ("save", False),
                 ("destination_name", "SM_" + re.sub(r"[^A-Za-z0-9_]", "_", os.path.splitext(doc["file"])[0]))):
        task.set_editor_property(k, v)
    unreal.AssetToolsHelpers.get_asset_tools().import_asset_tasks([task])
    meshes = [unreal.EditorAssetLibrary.load_asset(p) for p in task.get_editor_property("imported_object_paths") or []]
    mesh = next((m for m in meshes if m and m.get_class().get_name() == "StaticMesh"), None)
    if mesh is None:
        raise RuntimeError(f"Unreal made no StaticMesh from {path}")
    actors = unreal.get_editor_subsystem(unreal.EditorActorSubsystem)
    actor = actors.spawn_actor_from_object(mesh, location_cm(doc, landscape_location_cm), unreal.Rotator(0, 0, 0))
    actor.set_actor_label("JD region " + os.path.splitext(doc["file"])[0])
    return actor, mesh, doc


def verify(folder):
    """Place every `*.jd-region.json` in `folder` (the Landscape at the origin, as the check builds
    none: its actor is made by hand in Landscape mode) and measure it: each probe
    (u east, v north, z) must be a vertex at (u × 100, (extent_y − v) × 100, z × 100) cm."""
    rows = []
    for name in sorted(os.listdir(folder)):
        if not name.endswith(".glb.jd-region.json"):
            continue
        try:
            actor, mesh, doc = place(os.path.join(folder, name))
        except RuntimeError as e:  # a stale sidecar (its mesh gone): skipped, as the Unity import does
            rows.append({"file": name, "skipped": str(e)})
            continue
        xf = actor.get_actor_transform()
        desc = mesh.get_static_mesh_description(0)
        verts = [xf.transform_location(desc.get_vertex_position(unreal.VertexID(i))) for i in range(desc.get_vertex_count())]
        ey = doc["world_extent_m"][1]
        # The file holds float32 metres: a few ulps of the farthest coordinate, at least 0.01 cm.
        tolerance = max(0.01, 2.4e-5 * max(doc["world_extent_m"]))
        worst, checked = 0.0, 0
        for probe in (doc.get("probe_sw"), doc.get("probe_ne")):
            if not probe:  # on a hole, or decimated
                continue
            u, v, z = probe
            checked += 1
            want = unreal.Vector(u * 100.0, (ey - v) * 100.0, z * 100.0)
            worst = max(worst, min((p - want).length() for p in verts))
        origin, half = actor.get_actor_bounds(False)
        rows.append({"file": doc["file"], "region_m": doc["region_m"], "centred": doc["centred"], "vertices": len(verts),
                     "location_cm": [round(c, 2) for c in (xf.translation.x, xf.translation.y, xf.translation.z)],
                     "bounds_min_cm": [round(origin.x - half.x, 1), round(origin.y - half.y, 1)],
                     "bounds_max_cm": [round(origin.x + half.x, 1), round(origin.y + half.y, 1)],
                     "probes_checked": checked, "probe_max_dist_cm": round(worst, 3), "tolerance_cm": round(tolerance, 3)})
    return rows

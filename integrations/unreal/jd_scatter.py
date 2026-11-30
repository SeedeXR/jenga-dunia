# SPDX-License-Identifier: MIT
"""Place a Jenga Dunia scatter in the Unreal editor: the user's model with its levels of detail on a
hierarchical instanced static mesh (HISM), one instance per row of the scatter's CSV.

    Tools ▸ Execute Python Script… with JD_SCATTER set to trees_unreal.csv, or
    import jd_scatter; jd_scatter.build("/path/to/exports/unreal/trees_unreal.csv")

`terrain.scatter {engine: "unreal", model, cull_m}` writes the CSV (Name, X, Y, Z in cm with Y south,
Yaw, Scale), copies the model beside it and writes `<csv>.jd-scatter.json` (model, lods, cull_m).
The FBX's `*_LOD<n>` meshes are imported one by one and assembled as LOD n of the `_LOD0` mesh (an
FBX from Blender has no LOD-group node, so Unreal's own "import mesh LODs" would not see them);
Unreal picks each LOD by screen size. `cull_m` becomes the instances' cull distance.
"""

import csv
import json
import os
import re
import sys

import unreal


def _import_meshes(fbx, dest, combine):
    """The meshes of `fbx` as static meshes — one per mesh, or all as one when `combine` (a model
    without levels of detail, trunk and crown together); returns {name: StaticMesh}."""
    ui = unreal.FbxImportUI()
    ui.set_editor_property("import_mesh", True)
    ui.set_editor_property("import_as_skeletal", False)
    ui.set_editor_property("import_materials", False)
    ui.set_editor_property("import_textures", False)
    ui.set_editor_property("mesh_type_to_import", unreal.FBXImportType.FBXIT_STATIC_MESH)
    ui.static_mesh_import_data.set_editor_property("combine_meshes", combine)
    task = unreal.AssetImportTask()
    for k, v in (("filename", fbx), ("destination_path", dest), ("automated", True),
                 ("replace_existing", True), ("save", False), ("options", ui)):
        task.set_editor_property(k, v)
    unreal.AssetToolsHelpers.get_asset_tools().import_asset_tasks([task])
    meshes = {}
    for path in task.get_editor_property("imported_object_paths"):
        asset = unreal.EditorAssetLibrary.load_asset(path)
        if isinstance(asset, unreal.StaticMesh):
            meshes[asset.get_name()] = asset
    if not meshes:
        raise RuntimeError(f"no static mesh imported from {fbx}")
    return meshes


def _with_lods(meshes):
    """The finest `…_LOD<n>` mesh with each coarser one set as its next LOD. One mesh per level:
    join a tree's trunk and leaves per LOD before exporting."""
    lod = lambda name: int(m.group(1)) if (m := re.search(r"_lod(\d+)(?:_\d+)?$", name, re.I)) else None
    levels = {}
    for name, mesh in meshes.items():
        levels.setdefault(lod(name), []).append(name)
    if None in levels or any(len(v) > 1 for v in levels.values()):
        raise RuntimeError(f"one mesh per LOD, every mesh named *_LOD<n>: {sorted(meshes)} — join each level's parts before exporting")
    ranked = sorted(levels)
    base = meshes[levels[ranked[0]][0]]
    sm = unreal.get_editor_subsystem(unreal.StaticMeshEditorSubsystem)
    for i, n in enumerate(ranked[1:], start=1):
        sm.set_lod_from_static_mesh(base, i, meshes[levels[n][0]], 0, True)
    unreal.EditorAssetLibrary.save_loaded_asset(base, only_if_is_dirty=False)
    return base


def _tilted(row):
    """A row tilted off the vertical (its NZ below cos 0.1°, the exporter's threshold)."""
    return bool(row.get("NZ")) and float(row["NZ"]) < 0.9999985


def build(csv_path, dest="/Game/JengaDunia/Scatter"):
    """Import the model, spawn `JD_Scatter` with a HISM of the CSV's instances; returns a summary."""
    side_path = csv_path + ".jd-scatter.json"
    side = json.load(open(side_path)) if os.path.exists(side_path) else {}
    rows = list(csv.DictReader(open(csv_path)))
    if side.get("model"):
        fbx = os.path.join(os.path.dirname(csv_path), side["model"])
        if (side.get("lods") or 1) > 1:
            mesh = _with_lods(_import_meshes(fbx, dest, combine=False))
        else:
            mesh = next(iter(_import_meshes(fbx, dest, combine=True).values()))
    else:  # no model: Unreal's engine cone stands in, as the GLB's 1 m cone does
        mesh = unreal.EditorAssetLibrary.load_asset("/Engine/BasicShapes/Cone")
    actors = unreal.get_editor_subsystem(unreal.EditorActorSubsystem)
    for old in actors.get_all_level_actors():
        if old.get_actor_label() == "JD_Scatter":
            actors.destroy_actor(old)
    actor = actors.spawn_actor_from_class(unreal.Actor, unreal.Vector(0, 0, 0))
    actor.set_actor_label("JD_Scatter")
    subs = unreal.get_engine_subsystem(unreal.SubobjectDataSubsystem)
    root = subs.k2_gather_subobject_data_for_instance(actor)[0]
    handle, _ = subs.add_new_subobject(unreal.AddNewSubobjectParams(
        parent_handle=root, new_class=unreal.HierarchicalInstancedStaticMeshComponent))
    lib = unreal.SubobjectDataBlueprintFunctionLibrary
    hism = lib.get_object(lib.get_data(handle))
    hism.set_static_mesh(mesh)
    # The CSV is the Landscape's frame (Y south, as the heightmap's row 0 is north) from its
    # north-west corner: offset by the Landscape's location when the level has one.
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import jd_nav  # beside this file: the Landscape's origin
    ox, oy = jd_nav.landscape_origin()
    def rotation(r):
        """The yaw, tilted so the instance's up axis is the row's NX, NY, NZ when it has one."""
        if not r.get("NZ"):
            return unreal.Rotator(0.0, 0.0, float(r["Yaw"]))
        up = unreal.Vector(float(r["NX"]), float(r["NY"]), float(r["NZ"]))
        yaw = unreal.Rotator(0.0, 0.0, float(r["Yaw"]))
        return unreal.MathLibrary.make_rot_from_zx(up, unreal.MathLibrary.get_forward_vector(yaw))

    transforms = [unreal.Transform(
        location=[ox + float(r["X"]), oy + float(r["Y"]), float(r["Z"])],
        rotation=rotation(r),
        scale=[float(r["Scale"])] * 3) for r in rows]
    hism.add_instances(transforms, False, True)
    if side.get("cast_shadows") is False:
        hism.set_cast_shadow(False)
    if side.get("cull_m"):
        cm = int(float(side["cull_m"]) * 100)
        hism.set_cull_distances(int(cm * 0.8), cm)
    return {
        "mesh": mesh.get_path_name(), "lods": mesh.get_num_lods(), "instances": hism.get_instance_count(),
        "rows": len(rows), "cull_cm": hism.get_editor_property("instance_end_cull_distance"),
        "cast_shadow": hism.get_editor_property("cast_shadow"),
        # The first tilted row's up axis as placed (the instance transform's Z), to check against the CSV.
        "first_up": next(([round(z.x, 3), round(z.y, 3), round(z.z, 3)]
                          for z, r in ((t.rotation.get_axis_z(), r) for t, r in zip(transforms, rows)) if _tilted(r)), None),
        "first_up_csv": next(([float(r["NX"]), float(r["NY"]), float(r["NZ"])] for r in rows if _tilted(r)), None),
        "lods_exported": side.get("lods"),
    }


if __name__ == "__main__" and os.environ.get("JD_SCATTER"):
    print(json.dumps(build(os.environ["JD_SCATTER"])))

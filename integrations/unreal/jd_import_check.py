"""Jenga Dunia → Unreal Engine import check, run inside UnrealEditor-Cmd (`-run=pythonscript`).

Imports what the exporters wrote and reports what Unreal made of it, as JSON next to the input:
  JD_PROFILE=<dir>   a `terrain.export_profile {profile: "unreal"}` directory: the 16-bit heightmap
                     and the 8-bit weightmaps become Texture2D assets (format, size), the README's
                     Z scale is parsed back — the Landscape actor itself is created in the editor's
                     Landscape mode (no scripting entry point for that step; documented as manual).
  JD_MESH=<file>     a .glb / .fbx from `terrain.export_mesh`: Interchange import → StaticMesh
                     (triangles, vertices, bounds in cm, sections, UVs).
Everything is read back from the imported assets, never assumed.
"""
import json, os, re, sys, traceback
import unreal

OUT = os.environ.get("JD_OUT") or ""
report = {"ok": False, "unreal": unreal.SystemLibrary.get_engine_version(), "python": sys.version.split()[0], "notes": []}


def import_file(path, dest, name):
    task = unreal.AssetImportTask()
    task.set_editor_property("filename", path)
    task.set_editor_property("destination_path", dest)
    task.set_editor_property("destination_name", name)
    task.set_editor_property("automated", True)
    task.set_editor_property("replace_existing", True)
    task.set_editor_property("save", False)
    unreal.AssetToolsHelpers.get_asset_tools().import_asset_tasks([task])
    paths = list(task.get_editor_property("imported_object_paths") or [])
    return paths


def texture_info(asset):
    info = {"class": asset.get_class().get_name()}
    try:
        info["size"] = [asset.blueprint_get_size_x(), asset.blueprint_get_size_y()]
    except Exception:
        pass
    for prop in ("compression_settings", "srgb", "mip_gen_settings", "lod_group"):
        try:
            info[prop] = str(asset.get_editor_property(prop))
        except Exception:
            pass
    # The asset registry tags carry the platform format and dimensions; the source bit depth is
    # read through whichever accessor this engine exposes.
    try:
        reg = unreal.AssetRegistryHelpers.get_asset_registry()
        data = reg.get_asset_by_object_path(asset.get_path_name())
        tags = {}
        for tag in ("Format", "Dimensions", "SourceFormat", "SourceCompression", "ResourceSize"):
            try:
                v = data.get_tag_value(tag)
                if v:
                    tags[tag] = str(v)
            except Exception:
                pass
        info["registry"] = tags
    except Exception as e:
        info["registry"] = f"n/a ({e.__class__.__name__})"
    for prop in ("source_format", "SourceFormat", "source_size_x", "has_alpha_channel"):
        try:
            info[prop] = str(asset.get_editor_property(prop))
        except Exception:
            pass
    return info


def mesh_info(asset):
    info = {"class": asset.get_class().get_name()}
    try:
        info["lods"] = asset.get_num_lods()
        info["sections"] = asset.get_num_sections(0)
        # Interchange builds glTF/FBX meshes as Nanite by default (UE 5.8: InterchangeGenericMeshPipeline
        # bBuildNanite = true). LOD0 render data is then the Nanite *fallback* (FallbackRelativeError
        # 1.0 by default), not the mesh: the full mesh is what the asset registry's Nanite tags count.
        reg = unreal.AssetRegistryHelpers.get_asset_registry()
        data = reg.get_asset_by_object_path(asset.get_path_name())
        if not data.get_tag_value("NaniteTriangles"):
            # The registry's tags are written when the asset is saved: a mesh read before its
            # first save has none (the count came back None on fresh imports).
            unreal.EditorAssetLibrary.save_loaded_asset(asset, only_if_is_dirty=False)
            data = reg.get_asset_by_object_path(asset.get_path_name())
        tag = lambda t: (lambda v: int(v) if v and str(v).isdigit() else None)(data.get_tag_value(t))
        nanite = str(data.get_tag_value("NaniteEnabled") or "").lower() == "true"
        info["nanite"] = {"enabled": nanite, "triangles": tag("NaniteTriangles"), "vertices": tag("NaniteVertices"),
                          "fallback_triangles": asset.get_num_triangles(0), "fallback_vertices": asset.get_num_vertices(0)}
        try:
            ns = asset.get_editor_property("nanite_settings")
            info["nanite"]["fallback_relative_error"] = float(ns.get_editor_property("fallback_relative_error"))
        except Exception:
            pass
        # The mesh as imported: Nanite's counts when Nanite is on (None when the registry tag could
        # not be read — never the fallback, which would masquerade as the mesh), LOD0 otherwise.
        info["triangles"] = info["nanite"]["triangles"] if nanite else asset.get_num_triangles(0)
        info["vertices"] = info["nanite"]["vertices"] if nanite else asset.get_num_vertices(0)
    except Exception as e:
        info["error"] = repr(e)
    try:
        sub = unreal.get_editor_subsystem(unreal.StaticMeshEditorSubsystem)
        info["uv_channels"] = sub.get_num_uv_channels(asset, 0)
    except Exception as e:
        info["uv_channels"] = f"n/a ({e.__class__.__name__})"
    try:
        box = asset.get_bounding_box()
        info["bounds_cm"] = {"min": [box.min.x, box.min.y, box.min.z], "max": [box.max.x, box.max.y, box.max.z]}
    except Exception as e:
        info["bounds_error"] = repr(e)
    try:
        info["materials"] = [m.material_interface.get_name() if m.material_interface else None for m in asset.static_materials]
    except Exception:
        pass
    return info


try:
    profile = os.environ.get("JD_PROFILE")
    mesh = os.environ.get("JD_MESH")
    if profile:
        report["mode"] = "profile"
        readme = open(os.path.join(profile, "README.md"), encoding="utf-8").read() if os.path.exists(os.path.join(profile, "README.md")) else ""
        z = re.search(r"Z scale[^0-9\-]*([0-9.]+)", readme)
        report["readme_z_scale"] = float(z.group(1)) if z else None
        manifest = os.path.join(profile, "materials.json")
        report["manifest"] = json.load(open(manifest)) if os.path.exists(manifest) else None
        imported = {}
        for f in sorted(os.listdir(profile)):
            if f.lower().endswith(".png"):
                name = re.sub(r"[^A-Za-z0-9_]", "_", os.path.splitext(f)[0])
                paths = import_file(os.path.join(profile, f), "/Game/JengaDunia/Profile", "T_" + name)
                asset = unreal.EditorAssetLibrary.load_asset(paths[0]) if paths else None
                imported[f] = texture_info(asset) if asset else {"error": "no asset imported"}
        report["textures"] = imported
        hm = imported.get("heightmap.png", {})
        fmt = lambda v: (v.get("registry") or {}).get("SourceFormat") if isinstance(v.get("registry"), dict) else None
        weights = {k: v for k, v in imported.items() if k.startswith("weight_")}
        report["heightmap_source_format"] = fmt(hm)
        report["weightmap_source_formats"] = sorted({fmt(v) for v in weights.values()})
        details = {k: v for k, v in imported.items() if k.startswith("detail_")}
        report["detail_textures"] = {k: {"size": v.get("size"), "source_format": fmt(v)} for k, v in details.items()}
        # The water's flow map: imported as linear, uncompressed vector data (TC_VectorDisplacementmap
        # keeps 8 bits a channel), its size read back.
        flow = os.path.join(profile, "water_flow.png")
        if os.path.exists(flow):
            sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
            import jd_landscape_material
            tex = jd_landscape_material._import(flow, "/Game/JengaDunia/Water", "T_water_flow", "flow")
            report["water_flow"] = {"size": [tex.blueprint_get_size_x(), tex.blueprint_get_size_y()],
                                    "srgb": tex.get_editor_property("srgb"),
                                    "compression": str(tex.get_editor_property("compression_settings"))}
        # Caves and water: import each cave_<n>.glb / water.glb and work out how Interchange mapped
        # our glTF axes (from the bounds caves.json / water.json record in the export frame), so the
        # README's placement is measured.
        cave_ok = True
        for sidecar, key, dest in (("caves.json", "caves", "/Game/JengaDunia/Caves"), ("water.json", "meshes", "/Game/JengaDunia/Water"),
                                   ("roads.json", "meshes", "/Game/JengaDunia/Roads"), ("cliffs.json", "meshes", "/Game/JengaDunia/Cliffs")):
            path = os.path.join(profile, sidecar)
            if not os.path.exists(path):
                continue
            rows = report.setdefault(os.path.splitext(sidecar)[0], [])
            for c in json.load(open(path))[key]:
                name = "SM_" + re.sub(r"[^A-Za-z0-9_]", "_", os.path.splitext(c["file"])[0])
                paths = import_file(os.path.join(profile, c["file"]), dest, name)
                meshes = [unreal.EditorAssetLibrary.load_asset(p) for p in paths]
                meshes = [m for m in meshes if m and m.get_class().get_name() == "StaticMesh"]
                if not meshes:
                    cave_ok = False
                    rows.append({"file": c["file"], "error": "no StaticMesh imported"})
                    continue
                info = mesh_info(meshes[0])
                ue = info.get("bounds_cm") or {}
                ours_min, ours_max = c["bounds_min"], c["bounds_max"]
                mapping = {}
                for k, axis in enumerate("XYZ"):
                    lo, hi = ue["min"][k] / 100.0, ue["max"][k] / 100.0
                    best = None
                    for j, g in enumerate("xyz"):
                        for sign in (1, -1):
                            a, b = sorted((sign * ours_min[j], sign * ours_max[j]))
                            err = abs(a - lo) + abs(b - hi)
                            if best is None or err < best[0]:
                                best = (err, ("+" if sign > 0 else "-") + g)
                    mapping[axis] = {"from": best[1], "error_m": round(best[0], 3)}
                cave_ok = cave_ok and all(v["error_m"] < 0.5 for v in mapping.values())
                rows.append({"file": c["file"], "triangles": info.get("triangles"), "bounds_cm": ue, "axis_mapping": mapping})
        # The landscape material: built by jd_landscape_material (the module users run), then read back.
        mat_ok = True
        meta_path = os.path.join(profile, "materials.json")
        if os.path.exists(meta_path) and any(m.get("weightmap") for m in json.load(open(meta_path)).get("layers", [])):
            sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
            import jd_landscape_material
            built = jd_landscape_material.build(profile)
            mat = unreal.EditorAssetLibrary.load_asset(built["material"])
            mel = unreal.MaterialEditingLibrary
            base = mel.get_material_property_input_node(mat, unreal.MaterialProperty.MP_BASE_COLOR)
            # Multiply layers (tint, wetness) sit on top: follow each Multiply's A down to the blend.
            multiplies = 0
            while base and base.get_class().get_name() == "MaterialExpressionMultiply":
                multiplies += 1
                base = mel.get_inputs_for_material_expression(mat, base)[0]
            blend_types = sorted({str(l.get_editor_property("blend_type")) for l in base.get_editor_property("layers")}) if base else []
            stats = mel.get_statistics(mat) if hasattr(mel, "get_statistics") else None
            instr = stats.get_editor_property("num_pixel_shader_instructions") if stats else None
            built.update({
                "base_colour_from": base.get_class().get_name() if base else None,
                "layer_names": [str(l.get_editor_property("layer_name")) for l in base.get_editor_property("layers")] if base else [],
                "blend_types": blend_types,
                "pixel_shader_instructions": instr,
                "colour_multiplies": multiplies,
            })
            report["landscape_material"] = built
            # Structure only: under -NullRHI no shader is compiled, so the statistics read 0.
            mat_ok = bool(base) and base.get_class().get_name() == "MaterialExpressionLandscapeLayerBlend" \
                and bool(blend_types) and all("HEIGHT" in t.upper() for t in blend_types) \
                and built["textures"] == 3 * sum(l["textured"] for l in built["layers"]) \
                and multiplies == len(built["multiply_layers"])
        # A scatter beside the profile (terrain.scatter {engine: "unreal"} → trees_unreal.csv): the
        # model with its LODs on a HISM, one instance per row.
        scatter_ok = True
        trees = os.path.join(profile, "trees_unreal.csv")
        if os.path.exists(trees):
            sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
            import jd_scatter
            s = jd_scatter.build(trees)
            report["scatter"] = s
            scatter_ok = s["instances"] == s["rows"] and s["lods"] == (s["lods_exported"] or 1) \
                and (s["first_up"] is None or all(abs(a - b) < 0.01 for a, b in zip(s["first_up"], s["first_up_csv"])))
        # Navigation blocks (nav.json): one NavModifierVolume per box, read back.
        nav_ok = True
        if os.path.exists(os.path.join(profile, "nav.json")):
            sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
            import jd_nav
            n = jd_nav.verify(profile)
            report["nav"] = n
            nav_ok = n["placed"] == n["volumes"] and abs(n["agent_max_slope"] - n["max_slope_deg"]) < 0.01
        # Region meshes (terrain.export_mesh {region_m} → <file>.jd-region.json): placed by jd_region
        # (the module users run), every corner probe a vertex at its true place within the row's
        # tolerance (0.01 cm, more on big worlds: the file holds float32 metres).
        region_ok = True
        if any(f.endswith(".glb.jd-region.json") for f in os.listdir(profile)):
            sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
            import jd_region
            report["regions"] = jd_region.verify(profile)
            skipped = [r for r in report["regions"] if "skipped" in r]
            rows = [r for r in report["regions"] if "skipped" not in r]
            for r in skipped:
                report["notes"].append(f"region sidecar {r['file']} skipped: {r['skipped']}")
            # Exports of one rectangle, in the world's frame or centred, land on the same bounds —
            # compared where both are whole (a hole or decimation may trim an edge).
            whole = [r for r in rows if r["probes_checked"] == 2]
            same = all(abs(a - b) < 0.5 for r in whole for q in whole if r["region_m"] == q["region_m"]
                       for a, b in zip(r["bounds_min_cm"] + r["bounds_max_cm"], q["bounds_min_cm"] + q["bounds_max_cm"]))
            region_ok = same and all(r["probe_max_dist_cm"] <= r["tolerance_cm"] for r in rows)
            if any(r["probes_checked"] == 0 for r in rows):
                report["notes"].append("a region had no probe to check (decimated, or its corners on holes): placed, not measured")
        # The profile promises a 16-bit grayscale heightmap and 8-bit grayscale weightmaps.
        flow_ok = "water_flow" not in report or (report["water_flow"]["srgb"] is False and min(report["water_flow"]["size"]) > 0)
        report["ok"] = cave_ok and mat_ok and scatter_ok and nav_ok and flow_ok and region_ok and (
            bool(hm.get("size"))
            and fmt(hm) == "TSF G16"
            and all(fmt(v) == "TSF G8" for v in weights.values())
            and all("error" not in v for v in imported.values())
        )
        report["notes"].append("the Landscape actor is created in the editor (Landscape mode → Import from file) with the README's Z scale; no scripting entry point imports a heightmap into a new Landscape")
    elif mesh:
        report["mode"] = "mesh"
        name = re.sub(r"[^A-Za-z0-9_]", "_", os.path.splitext(os.path.basename(mesh))[0])
        paths = import_file(mesh, "/Game/JengaDunia/Mesh", "SM_" + name)
        report["imported_object_paths"] = paths
        meshes = [p for p in paths if unreal.EditorAssetLibrary.load_asset(p).get_class().get_name() == "StaticMesh"]
        report["static_meshes"] = {p: mesh_info(unreal.EditorAssetLibrary.load_asset(p)) for p in meshes}
        others = [unreal.EditorAssetLibrary.load_asset(p).get_class().get_name() for p in paths if p not in meshes]
        report["other_assets"] = others
        report["ok"] = len(meshes) > 0 and all("error" not in v for v in report["static_meshes"].values())
    else:
        report["notes"].append("set JD_PROFILE or JD_MESH")
except Exception:
    report["error"] = traceback.format_exc()
if OUT:
    with open(OUT, "w", encoding="utf-8") as f:
        json.dump(report, f, indent=2)
unreal.log("JD_REPORT " + json.dumps(report)[:4000])

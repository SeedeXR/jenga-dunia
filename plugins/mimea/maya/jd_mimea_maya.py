# SPDX-License-Identifier: MIT
# Part of the Mimea plugin (plugins/mimea): its Maya add-on. Plants a Jenga Dunia terrain imported by
# integrations/maya/jd_maya.py (a group tagged jdProject / jdLayer / jdStep) with Mimea vegetation:
# `jd op terrain.mimea` on that project at the mesh's grid step, then Mimea's own
# `mimea_maya.import_meadow` (its mimeaFlow wind and water deformer), nested in the terrain's group.
#
#   import jd_mimea_maya; jd_mimea_maya.plant("JD_World", "oak, grass", mask="forest")
#   jd_mimea_maya.install_menu()                 # Jenga Dunia ▸ Plant with Mimea… (select the group)
#   mayapy plugins/mimea/maya/jd_mimea_maya.py <jd> <project> "<species>" [spacing_m]   (headless check)
#
# Maya is Y-up in centimetres; the plants (Mimea frame × 100) need no transform. Mimea's maya folder
# comes from MIMEA_MAYA (or the Python path), its binary and presets from MIMEA_BIN / MIMEA_PRESETS;
# jd_maya.py from JD_MAYA (or beside the repository's integrations/maya).
import json
import os
import sys
import tempfile
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))


def _modules(mimea_folder=""):
    """jd_maya (Jenga Dunia's Maya side) and mimea_maya (Mimea's)."""
    for candidate in (os.environ.get("JD_MAYA", ""), os.path.join(HERE, "../../../integrations/maya"), mimea_folder, os.environ.get("MIMEA_MAYA", "")):
        if candidate and os.path.isdir(candidate) and candidate not in sys.path:
            sys.path.insert(0, os.path.abspath(candidate))
    import jd_maya  # noqa: E402
    import mimea_maya  # noqa: E402
    return jd_maya, mimea_maya


def planting_path(*key):
    """`plants.json` of one planting, relative to the project's `exports/`: a saved scene keeps its textures
    (a temporary folder is cleared), and planting the same terrain, species and mask again replaces the plants."""
    return f"mimea/{zlib.crc32(chr(10).join(key).encode()):08x}/plants.json"


def plant(group, species, mask="", spacing_m=40.0, seed=1, jd="", mimea_folder=""):
    """Plant the Jenga Dunia terrain `group` (from jd_maya.import_project) with `species`
    (comma-separated Mimea presets) from the 0..1 layer `mask` (empty = everywhere); sea plants
    where the project publishes `depth`. Returns (the meadow group, terrain.mimea's report)."""
    import maya.cmds as cmds

    jd_maya, mimea_maya = _modules(mimea_folder)
    if not cmds.attributeQuery("jdProject", node=group, exists=True):
        raise RuntimeError(f"{group} is not a Jenga Dunia terrain: import one with jd_maya.import_project")
    project, layer, step = (cmds.getAttr(f"{group}.{a}") for a in ("jdProject", "jdLayer", "jdStep"))
    binary = jd_maya.jd_binary(jd)
    graph = jd_maya.run_jd(binary, ["op", "graph.list", "--project", project])
    published = {(n.get("params") or {}).get("layer", "") for n in graph.get("nodes", []) if n.get("kind", "").startswith("jd.output.height@")}
    names = [s.strip() for s in species.split(",") if s.strip()]
    p = {"height": layer, "step": int(step), "spacing_m": spacing_m, "seed": seed, "path": planting_path(group.split("|")[-1], ",".join(names), mask),
         "species": [{"preset": s} for s in names]}
    if mask:
        p["mask"] = mask
    if "depth" in published:
        p["sea"] = {"depth": "depth", **{k: k for k in ("exposure", "current") if k in published}}
    planted = jd_maya.run_jd(binary, ["op", "terrain.mimea", "--project", project, "--params", json.dumps(p)])
    if not planted.get("assets_dir"):
        raise RuntimeError("terrain.mimea found no mimea binary: set MIMEA_BIN so the plants' assets are generated")
    meadow = mimea_maya.import_meadow(planted["path"])
    meadow = cmds.parent(meadow, group)[0]
    return meadow, planted


def install_menu():
    """Jenga Dunia ▸ Plant with Mimea… for the selected Jenga Dunia terrain group."""
    import maya.cmds as cmds
    import maya.mel as mel

    def run(*_):
        sel = cmds.ls(selection=True) or []
        group = next((g for g in sel if cmds.attributeQuery("jdProject", node=g, exists=True)), None)
        if not group:
            cmds.warning("Select a Jenga Dunia terrain group (Jenga Dunia ▸ Import project…)")
            return
        if cmds.promptDialog(title="Mimea", message="Species (comma-separated):", button=["Plant", "Cancel"]) != "Plant":
            return
        _, planted = plant(group, cmds.promptDialog(q=True, text=True))
        cmds.inViewMessage(amg=f"{planted['count']:,} Mimea plants", pos="topCenter", fade=True)

    main = mel.eval("$tmp = $gMainWindow")
    if not cmds.menu("jdMenu", exists=True):
        cmds.menu("jdMenu", label="Jenga Dunia", parent=main)
    cmds.menuItem(label="Plant with Mimea…", parent="jdMenu", command=run)


def _check(argv):
    """Headless: import a project with jd_maya, plant it, and measure every plant against the terrain
    under it (a ray straight down): none may float; report how deep the deepest sinks."""
    import resource
    import time

    import maya.standalone

    maya.standalone.initialize(name="python")
    import maya.api.OpenMaya as om2
    import maya.cmds as cmds
    import maya.OpenMaya as om1

    jd, project, species = argv[0], argv[1], argv[2]
    spacing = float(argv[3]) if len(argv) > 3 else 40.0
    rep = {"ok": False, "maya": cmds.about(version=True)}
    try:
        jd_maya, _ = _modules()
        cmds.workspace(tempfile.mkdtemp(prefix="jd-maya-check-"), openWorkspace=True)  # not the user's Maya project
        t0 = time.time()
        group, _ = jd_maya.import_project(project, jd=jd)
        meadow, planted = plant(group, species, mask=os.environ.get("JD_MIMEA_MASK", ""), spacing_m=spacing, jd=jd)
        rep["seconds"] = round(time.time() - t0, 2)
        terrain = next(m for m in cmds.listRelatives(group, allDescendents=True, type="mesh", fullPath=True) if "meadow" not in m)
        sel = om2.MSelectionList()
        sel.add(terrain)
        mesh = om2.MFnMesh(sel.getDagPath(0))
        n = planted["count"]
        inst = cmds.ls(type="instancer")
        if inst:  # instanced: the points the instancer is fed
            s1 = om1.MSelectionList()
            s1.add(inst[0])
            o = om1.MObject()
            s1.getDependNode(0, o)
            data = om1.MFnDependencyNode(o).findPlug("inputPoints", False).asMObject()  # held: a temporary dies before its array is read
            va = om1.MFnArrayAttrsData(data).vectorArray("position")
            feet = [(va[i].x, va[i].y, va[i].z) for i in range(va.length())]
            rep["path"] = "instancer"
        else:
            feet = [tuple(cmds.xform(c, q=True, worldSpace=True, translation=True)) for c in cmds.listRelatives(meadow, children=True, fullPath=True) or []
                    if cmds.getAttr(c + ".visibility")]
            rep["path"] = "copies"
        rep["plants"], rep["placed"] = n, len(feet)
        up = down = 0.0
        hits = 0
        for x, y, z in feet[:: max(1, len(feet) // 200)]:
            hit = mesh.closestIntersection(om2.MFloatPoint(x, 1e6, z), om2.MFloatVector(0, -1, 0), om2.MSpace.kWorld, 2e6, False)
            if hit and hit[2] >= 0:
                up, down, hits = max(up, y - hit[0].y), max(down, hit[0].y - y), hits + 1
        rep["sampled"], rep["max_float_cm"], rep["max_sink_cm"] = hits, round(up, 3), round(down, 1)
        plant(group, species.replace(",", " , "), mask=os.environ.get("JD_MIMEA_MASK", ""), spacing_m=spacing, jd=jd)  # spaces are not another species list
        rep["meadows_after_planting_again"] = len(cmds.ls("*.mimeaMeadow", recursive=True))
        rep["in_project"] = os.path.realpath(planted["path"]).startswith(os.path.realpath(project) + os.sep)
        rep["ok"] = rep["in_project"] and rep["meadows_after_planting_again"] == 1 and len(feet) == n and hits >= 20 and up < 0.3  # 3 mm: the file's mm rounding × slope
        rep["peak_rss_mb"] = round(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 2**20)
    except Exception:  # noqa: BLE001 — the report carries the error
        import traceback
        rep["error"] = traceback.format_exc()[-1500:]
    print("JD_MAYA_MIMEA " + json.dumps(rep))
    return rep["ok"]


if __name__ == "__main__":
    sys.exit(0 if _check(sys.argv[1:]) else 1)

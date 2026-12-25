# Jenga Dunia → Maya: import a project's terrain (`jd export mesh` FBX) into a group that remembers
# where it came from (attributes jdProject, jdLayer, jdStep), so plugins (plugins/<id>/maya/) can
# act on it — the Mimea plugin plants it. MIT, like the rest of the repository.
#
#   import jd_maya; group, report = jd_maya.import_project("/path/World.jdproj")
#   jd_maya.install_menu()                      # Jenga Dunia ▸ Import project… in Maya's menu bar
#
# The terrain FBX is in the export frame (+x east, +y up, +z south, metres) and Maya is Y-up in
# centimetres, so the FBX import scales it ×100. `jd` comes from JD_BIN or PATH.
import itertools
import json
import os
import shutil
import subprocess
import sys
import tempfile


def jd_binary(preferred=""):
    for candidate in (preferred, os.environ.get("JD_BIN", "")):
        if candidate and os.path.isfile(candidate):
            return candidate
    return shutil.which("jd")


def run_jd(binary, args):
    """`jd --json …`: the last envelope's result; raises on a non-ok envelope."""
    proc = subprocess.run([binary, "--json", *args], capture_output=True, text=True, check=False)
    envs = [json.loads(line) for line in proc.stdout.splitlines() if line.strip()]
    last = envs[-1] if envs else {}
    if last.get("status") != "ok":
        err = last.get("error", {})
        raise RuntimeError(f"jd {' '.join(args[:2])}: {err.get('code', 'E_PROCESS')} {err.get('message') or proc.stderr.strip()[-400:]}")
    return last["result"]


def _import_fbx(path, group):
    """Import `path` as new nodes under a new group; the FBX goes, the textures Maya unpacked beside it stay."""
    import maya.cmds as cmds
    import maya.mel as mel

    cmds.loadPlugin("fbxmaya", quiet=True)
    before = set(cmds.ls(assemblies=True))
    mode = mel.eval("FBXImportMode -q")
    mel.eval("FBXImportMode -v add")  # Maya's default, merge, writes over the scene's nodes of the same name
    try:
        cmds.file(path, i=True, type="FBX", ignoreVersion=True, options="fbx")
    finally:
        mel.eval(f"FBXImportMode -v {mode}")
    os.remove(path)
    return cmds.group([n for n in cmds.ls(assemblies=True) if n not in before], name=group)


def import_project(project, layer="height", step=0, jd="", water=True, effects=True):
    """Import the terrain into a group `JD_<project>` tagged with jdProject, jdLayer and jdStep (the
    mesh's grid step, for a plugin planting on it). With `water`, the project's rivers, lakes and falls
    come in as `JD_<project>_water`; with `effects`, the look's effects as the editable `JD_Effects`
    (jd_effects.py). The textures go into Maya's project, `sourceimages/JengaDunia/<project>`, a folder
    for each import. Returns (group, the terrain export's report)."""
    import maya.cmds as cmds

    binary = jd_binary(jd)
    if not binary:
        raise RuntimeError("jd CLI not found: set JD_BIN or put `jd` on PATH")
    project = os.path.abspath(project)
    name = os.path.splitext(os.path.basename(project))[0]
    # The scene reads its textures from disk for as long as it lives: into Maya's project, not a temp folder.
    images = os.path.join(cmds.workspace(query=True, rootDirectory=True), "sourceimages", "JengaDunia", name)
    out = next(d for d in (os.path.join(images, f"terrain_{i}") for i in itertools.count(1)) if not os.path.exists(d))
    os.makedirs(out)
    params = {"layer": layer, "path": os.path.join(out, f"{layer}.fbx")}
    if step > 0:
        params["step"] = step
    report = run_jd(binary, ["op", "terrain.export_mesh", "--project", project, "--params", json.dumps(params)])
    group = _import_fbx(params["path"], f"JD_{name}")
    for attr, value in (("jdProject", project), ("jdLayer", layer)):
        cmds.addAttr(group, longName=attr, dataType="string")
        cmds.setAttr(f"{group}.{attr}", value, type="string")
    cmds.addAttr(group, longName="jdStep", attributeType="long", defaultValue=int(report["step"]))
    wet = []
    graph = run_jd(binary, ["op", "graph.list", "--project", project]) if water else {}
    published = [(n.get("params") or {}).get("layer", "") for n in graph.get("nodes", []) if n.get("kind", "").startswith("jd.output.height@")]
    if any(l == "lakes" or l.endswith("_water") for l in published) or any(n.get("kind") == "jd.hydrology.waterfalls@1" for n in graph.get("nodes", [])):
        path = os.path.join(out, "water.fbx")
        try:
            run_jd(binary, ["op", "water.export", "--project", project, "--params", json.dumps({"path": path, "layer": layer})])
        except RuntimeError as e:  # water nodes, but no water in this world
            cmds.warning(str(e))
        else:
            wet = [_import_fbx(path, f"JD_{name}_water")]
    if effects and run_jd(binary, ["op", "project.info", "--project", project]).get("look", {}).get("effects"):
        import jd_effects

        made = run_jd(binary, ["op", "effects.export", "--project", project, "--params", json.dumps({"dir": images, "layer": layer})])
        jd_effects.import_effects(os.path.join(made["dir"], "effects.json"), [group], wet)
    return group, report


def install_menu():
    """Jenga Dunia ▸ Import project… in Maya's main window."""
    import maya.cmds as cmds
    import maya.mel as mel

    def run(*_):
        picked = cmds.fileDialog2(fileMode=3, caption="Jenga Dunia project (.jdproj folder)")
        if not picked:
            return
        group, report = import_project(picked[0])
        cmds.select(group)
        cmds.inViewMessage(amg=f"Imported {group}: {report['vertices']:,} vertices", pos="topCenter", fade=True)

    main = mel.eval("$tmp = $gMainWindow")
    if cmds.menu("jdMenu", exists=True):
        cmds.deleteUI("jdMenu")
    cmds.menu("jdMenu", label="Jenga Dunia", parent=main)
    cmds.menuItem(label="Import project…", command=run)


def _check(argv):
    """Headless: import a project twice, save, reopen: both grounds are there with their tags, and
    every texture is in Maya's project (here a scratch one), none of it in the system's temp folder."""
    import maya.standalone

    maya.standalone.initialize(name="python")
    import maya.cmds as cmds

    rep = {"ok": False}
    try:
        with tempfile.TemporaryDirectory(prefix="jd-maya-check-") as work:
            work = os.path.realpath(work)
            cmds.workspace(work, openWorkspace=True)
            group, report = import_project(argv[1], jd=argv[0])
            again, _ = import_project(argv[1], jd=argv[0])
            cmds.file(rename=os.path.join(work, "scene.ma"))
            cmds.file(save=True, type="mayaAscii")
            cmds.file(os.path.join(work, "scene.ma"), open=True, force=True)
            rep.update(group=group, again=again, vertices=report["vertices"], step=cmds.getAttr(group + ".jdStep"), layer=cmds.getAttr(group + ".jdLayer"))
            rep["grounds"] = [cmds.polyEvaluate(cmds.listRelatives(g, allDescendents=True, type="mesh", fullPath=True), vertex=True) for g in (group, again)]
            textures = [os.path.realpath(cmds.getAttr(t + ".fileTextureName")) for t in cmds.ls(type="file")]
            rep["textures"] = [os.path.relpath(t, work) for t in textures]
            kept = all(os.path.isfile(t) and t.startswith(os.path.join(work, "sourceimages", "JengaDunia") + os.sep) for t in textures)
            rep["ok"] = kept and len(set(textures)) >= 2 and rep["grounds"][0] == rep["grounds"][1] > 0 and rep["step"] == report["step"]
            cmds.file(new=True, force=True)
    except Exception as e:  # noqa: BLE001 — the report carries the error
        rep["error"] = str(e)
    print("JD_MAYA_IMPORT " + json.dumps(rep))
    return rep["ok"]


if __name__ == "__main__":
    sys.exit(0 if _check(sys.argv[1:]) else 1)

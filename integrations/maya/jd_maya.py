# Jenga Dunia → Maya: import a project's terrain (`jd export mesh` FBX) into a group that remembers
# where it came from (attributes jdProject, jdLayer, jdStep), so plugins (plugins/<id>/maya/) can
# act on it — the Mimea plugin plants it. MIT, like the rest of the repository.
#
#   import jd_maya; group, report = jd_maya.import_project("/path/World.jdproj")
#   jd_maya.install_menu()                      # Jenga Dunia ▸ Import project… in Maya's menu bar
#
# The terrain FBX is in the export frame (+x east, +y up, +z south, metres) and Maya is Y-up in
# centimetres, so the FBX import scales it ×100. `jd` comes from JD_BIN or PATH.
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


def import_project(project, layer="height", step=0, jd=""):
    """Import the terrain into a group `JD_<project>` tagged with jdProject, jdLayer and jdStep (the
    mesh's grid step, for a plugin planting on it). Returns (group, the export's report)."""
    import maya.cmds as cmds

    binary = jd_binary(jd)
    if not binary:
        raise RuntimeError("jd CLI not found: set JD_BIN or put `jd` on PATH")
    project = os.path.abspath(project)
    name = os.path.splitext(os.path.basename(project))[0]
    out = tempfile.mkdtemp(prefix="jd-maya-")
    params = {"layer": layer, "path": os.path.join(out, f"{layer}.fbx")}
    if step > 0:
        params["step"] = step
    report = run_jd(binary, ["op", "terrain.export_mesh", "--project", project, "--params", json.dumps(params)])
    cmds.loadPlugin("fbxmaya", quiet=True)
    before = set(cmds.ls(assemblies=True))
    cmds.file(params["path"], i=True, type="FBX", ignoreVersion=True, options="fbx")
    group = cmds.group([n for n in cmds.ls(assemblies=True) if n not in before], name=f"JD_{name}")
    for attr, value in (("jdProject", project), ("jdLayer", layer)):
        cmds.addAttr(group, longName=attr, dataType="string")
        cmds.setAttr(f"{group}.{attr}", value, type="string")
    cmds.addAttr(group, longName="jdStep", attributeType="long", defaultValue=int(report["step"]))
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
    """Headless: import a project and report the terrain group and its tags."""
    import maya.standalone

    maya.standalone.initialize(name="python")
    import maya.cmds as cmds

    rep = {"ok": False}
    try:
        group, report = import_project(argv[1], jd=argv[0])
        rep.update(group=group, vertices=report["vertices"], step=cmds.getAttr(group + ".jdStep"), layer=cmds.getAttr(group + ".jdLayer"))
        rep["ok"] = report["vertices"] > 0 and rep["step"] == report["step"]
    except Exception as e:  # noqa: BLE001 — the report carries the error
        rep["error"] = str(e)
    print("JD_MAYA_IMPORT " + json.dumps(rep))
    return rep["ok"]


if __name__ == "__main__":
    sys.exit(0 if _check(sys.argv[1:]) else 1)

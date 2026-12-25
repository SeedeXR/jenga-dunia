# SPDX-License-Identifier: GPL-3.0-or-later
# Part of the Mimea plugin (plugins/mimea): its Blender add-on (GPL, Blender's add-on licence
# requirement; it talks to the MIT core only through the `jd` CLI).
"""Plant a Jenga Dunia terrain with Mimea vegetation.

Select a terrain the Jenga Dunia Bridge imported (it carries `jd_project`, `jd_layer`, `jd_step`
and, for a region, `jd_region`), then **Object ▸ Jenga Dunia ▸ Plant with Mimea**: the add-on runs
`jd op terrain.mimea` on that project — species by habitat, each plant's local wind and water, on
the mesh's own grid step, inside the region when it is one — and places the plants with Mimea's own
importer (`mimea_blender.import_meadow`), so its wind and water motion runs. Sea plants grow where
the project publishes `depth` (and use `exposure` / `current`).

Needs the Jenga Dunia Bridge add-on (for `jd`), Mimea's integrations/blender folder (preferences or
MIMEA_BLENDER), and the `mimea` binary and its presets (preferences, or MIMEA_BIN / MIMEA_PRESETS).
"""

import importlib
import json
import os
import sys
import zlib

import bpy
from bpy.props import FloatProperty, IntProperty, StringProperty


def bridge():
    """The Jenga Dunia Bridge add-on's module (its `jd` helpers), however it was installed."""
    for name in ("jenga_dunia_bridge", "bl_ext.user_default.jenga_dunia_bridge"):
        if name in sys.modules:
            return sys.modules[name]
    try:
        return importlib.import_module("jenga_dunia_bridge")
    except ImportError:
        raise RuntimeError("the Jenga Dunia Bridge add-on is not enabled") from None


def mimea_module(folder=""):
    """Mimea's Blender importer: already importable, or from `folder` / $MIMEA_BLENDER."""
    for candidate in (folder, os.environ.get("MIMEA_BLENDER", "")):
        if candidate and os.path.isfile(os.path.join(candidate, "mimea_blender.py")) and candidate not in sys.path:
            sys.path.insert(0, candidate)
    try:
        return importlib.import_module("mimea_blender")
    except ImportError:
        raise RuntimeError("Mimea's Blender importer (mimea_blender.py) not found: set its folder in the add-on preferences or MIMEA_BLENDER") from None


def planting_path(*key):
    """`plants.json` of one planting, relative to the project's `exports/`: a saved scene keeps its textures
    (a temporary folder is cleared), and planting the same terrain, species and mask again replaces the plants."""
    return f"mimea/{zlib.crc32(chr(10).join(key).encode()):08x}/plants.json"


def plant(context, terrain, species, mask="", spacing_m=40.0, seed=1, binary="", mimea_bin="", presets_dir="", mimea_folder=""):
    """Plant the Jenga Dunia `terrain` object with `species` (comma-separated Mimea presets) from the
    0..1 layer `mask` (empty = everywhere) and import the plants into a collection nested in the
    terrain's. Returns (the meadow collection, terrain.mimea's report)."""
    if "jd_project" not in terrain:
        raise RuntimeError(f"{terrain.name} is not a Jenga Dunia terrain: import one with File ▸ Import ▸ Jenga Dunia project")
    br = bridge()
    jd = br.jd_binary(binary)
    if not jd:
        raise RuntimeError("jd CLI not found: set it in the Jenga Dunia Bridge preferences, JD_BIN or PATH")
    mimea = mimea_module(mimea_folder)
    project, layer = terrain["jd_project"], terrain["jd_layer"]
    graph = br.run_jd(jd, ["op", "graph.list", "--project", project])
    published = {(n.get("params") or {}).get("layer", "") for n in graph.get("nodes", []) if n.get("kind", "").startswith("jd.output.height@")}
    names = [s.strip() for s in species.split(",") if s.strip()]
    params = {"height": layer, "step": int(terrain.get("jd_step", 1)), "spacing_m": spacing_m, "seed": seed,
              "path": planting_path(terrain.name, ",".join(names), mask),
              "species": [{"preset": s} for s in names]}
    if mask:
        params["mask"] = mask
    if "jd_region" in terrain:
        params["region_m"] = [float(c) for c in terrain["jd_region"]]
    if mimea_bin:  # jd never takes the program to run from a request: it reads MIMEA_BIN
        os.environ["MIMEA_BIN"] = mimea_bin
    if presets_dir:
        params["presets_dir"] = presets_dir
    if "depth" in published:
        params["sea"] = {"depth": "depth", **{k: k for k in ("exposure", "current") if k in published}}
    report = br.run_jd(jd, ["op", "terrain.mimea", "--project", project, "--params", json.dumps(params)])
    if not report.get("assets_dir"):
        raise RuntimeError("terrain.mimea found no mimea binary: set MIMEA_BIN (or the preference) so the plants' assets are generated")
    meadow = mimea.import_meadow(report["path"])
    home = terrain.users_collection[0] if terrain.users_collection else context.scene.collection
    if meadow.name in context.scene.collection.children:
        context.scene.collection.children.unlink(meadow)
    home.children.link(meadow)
    return meadow, report


class JDMimeaPreferences(bpy.types.AddonPreferences):
    bl_idname = __package__

    mimea_bin: StringProperty(name="mimea executable", subtype="FILE_PATH", default="", description="Mimea's CLI (empty: $MIMEA_BIN or PATH)")
    mimea_presets: StringProperty(name="Mimea presets", subtype="DIR_PATH", default="", description="Mimea's presets/ folder for bare species names (empty: $MIMEA_PRESETS, or presets/ beside the binary's repository)")
    mimea_blender: StringProperty(name="Mimea Blender importer", subtype="DIR_PATH", default="", description="The folder holding mimea_blender.py (empty: $MIMEA_BLENDER or an installed Mimea add-on)")

    def draw(self, _context):
        for key in ("mimea_bin", "mimea_presets", "mimea_blender"):
            self.layout.prop(self, key)


class JD_OT_plant_mimea(bpy.types.Operator):
    """Plant the selected Jenga Dunia terrain with Mimea vegetation (species by habitat, local wind and water)"""

    bl_idname = "jd.plant_mimea"
    bl_label = "Plant with Mimea"
    bl_options = {"REGISTER", "UNDO"}

    species: StringProperty(name="Species", default="oak, grass", description="Mimea presets, comma-separated: names under the presets folder or .species paths")
    mask: StringProperty(name="Mask", default="", description="0..1 layer the plants grow from (empty = everywhere)")
    spacing_m: FloatProperty(name="Spacing (m)", default=20.0, min=0.1)
    seed: IntProperty(name="Seed", default=1, min=0)

    @classmethod
    def poll(cls, context):
        return context.active_object is not None and "jd_project" in context.active_object

    def invoke(self, context, _event):
        return context.window_manager.invoke_props_dialog(self)

    def execute(self, context):
        addon = context.preferences.addons.get(__package__)
        prefs = addon.preferences if addon else None
        try:
            _, report = plant(context, context.active_object, self.species, self.mask, self.spacing_m, self.seed,
                              mimea_bin=prefs.mimea_bin if prefs else "", presets_dir=prefs.mimea_presets if prefs else "",
                              mimea_folder=prefs.mimea_blender if prefs else "")
        except (RuntimeError, OSError) as exc:
            self.report({"ERROR"}, str(exc))
            return {"CANCELLED"}
        self.report({"INFO"}, f"{report['count']:,} Mimea plants ({len(report['variants'])} variants)")
        return {"FINISHED"}


class JD_MT_menu(bpy.types.Menu):
    bl_idname = "JD_MT_jenga_dunia"
    bl_label = "Jenga Dunia"

    def draw(self, _context):
        self.layout.operator(JD_OT_plant_mimea.bl_idname)


def menu_func(self, _context):
    self.layout.menu(JD_MT_menu.bl_idname)


classes = (JDMimeaPreferences, JD_OT_plant_mimea, JD_MT_menu)


def register():
    for cls in classes:
        bpy.utils.register_class(cls)
    bpy.types.VIEW3D_MT_object.append(menu_func)


def unregister():
    bpy.types.VIEW3D_MT_object.remove(menu_func)
    for cls in reversed(classes):
        bpy.utils.unregister_class(cls)

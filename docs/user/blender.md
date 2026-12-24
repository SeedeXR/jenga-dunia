# Blender bridge

Jenga Dunia ships a small Blender add-on, **Jenga Dunia Bridge** (`integrations/blender/jenga_dunia_bridge/`), that imports a project into Blender through the `jd` command-line tool: it runs `jd export mesh` (textured glTF, metres, +Y up, world-centred) and, optionally, `jd op terrain.scatter … .glb` (instances via `EXT_mesh_gpu_instancing`), then imports both with Blender's own glTF importer into a collection named after the project. Nothing is linked: the add-on is GPL-3.0-or-later (Blender's add-on licence requirement) and talks to the MIT core only through the CLI's JSON envelopes.

## Install

1. Build the package (Blender 4.2+ ships the packager): `blender --command extension build --source-dir integrations/blender/jenga_dunia_bridge --output-dir dist` → `dist/jenga_dunia_bridge-0.0.1.zip` (3.2 KB).
2. In Blender: **Edit ▸ Preferences ▸ Get Extensions ▸ ⌄ ▸ Install from Disk…**, pick the zip.
3. Tell the add-on where `jd` is: **Preferences ▸ Add-ons ▸ Jenga Dunia Bridge ▸ jd executable** (or put `jd` on PATH / set `JD_BIN`). The preferences panel shows which binary it detected.

## Use

**File ▸ Import ▸ Jenga Dunia project (.jdproj)** — select the `project.json` inside the `.jdproj` folder. Options in the file browser's side panel: **Layer** (default `height`), **Grid step** (0 = automatic, ≈ 1 M vertices), **Baked texture**, **Scatter mask** (a 0..1 layer; empty = no instances), **Spacing (m)**, **Seed**, **Region (m)** (u0, v0, u1, v1 from the world's south-west corner: only that rectangle of the terrain, at full resolution, placed where it sits in the world — beside the whole world's caves, water and instances; all 0 = the whole world), **Region pivot at centre** (the region's mesh centred on itself, the object moved to the region's centre: its own pivot, the ground in the same place). The import creates collection `JD <project>` with the terrain object `JD <project> terrain` and, when a mask is given, one proxy mesh instanced per point (`JD <project> <mask> …`). Replace the 1 m proxy with your asset: all instances share one mesh datablock, so swapping the mesh data swaps every tree. The project's caves come along under the terrain (`JD <project> cave <n>`), and its water — every published `lakes` / `*_water` layer and each waterfall's sheet, from `jd op water.export` — as `JD <project> water`, standing on the terrain in the same frame; give it a water material.

Every imported terrain object remembers where it came from, as custom properties: `jd_project`, `jd_layer`, `jd_step` (the mesh's grid step) and, for a region, `jd_region` and `jd_region_centred`. Plugin add-ons act on the selected terrain through them. For example, the Mimea plugin's **Object ▸ Jenga Dunia ▸ Plant with Mimea** plants it with Mimea's vegetation, wind and water motion included; see [Mimea vegetation](mimea.md) and [Plugins](../../plugins/README.md).

![Blender render of a bridged project: textured terrain with instanced proxies scattered over it](images/blender-bridge.png)

## Headless round-trip test

`integrations/blender/test_bridge.py` is the verification: it creates a fresh 2 048 m / 256² project with `jd`, evaluates it, imports it through the operator with instances scattered from the `height` layer, and checks the scene.

```
$ blender -b --python-exit-code 1 --python integrations/blender/test_bridge.py -- target/debug/jd render.png
BRIDGE OK {"region_vertices_on_terrain": 4225, "terrain": "JD Bridge terrain", "vertices": 65536, "dimensions_m": [2040.0, 2040.0, 400.6],
           "instances": 1024, "caves": ["JD Bridge cave 1 cave"],
           "water": {"object": "JD Bridge water water", "vertices": 483, "probe_dist_m": 0.0},
           "shared_mesh": "proxy", "surface_samples": 25, "max_height_error_m": 0.709}
```

Run on Blender 5.2.0 LTS (macOS). The mesh spans 2 040 m because vertices sit at cell centres ((256 − 1)/256 × 2 048); every one of the 1 024 candidates (64 m grid) was kept because the mask layer (`height`, clamped to 0..1) is ≥ 1 everywhere; a vertical ray from each of 25 sampled instances hits the terrain within 0.71 m of the instance base. A second import of the region 512..1 024 m brings in 65 × 65 vertices (its 64 cells and the neighbours' first row and column, so regions side by side meet), every one of them a vertex of the whole terrain (same world position to the centimetre); a third, with the pivot at its centre, has mesh data centred on its origin and lands on the same ground to a millimetre; the test removes both before the render. The test also adds a cave and `+ rivers`: the cave's mesh comes in under the terrain, which is open over its mouth, and the deepest river water's surface (`water.json`'s probe) is a vertex of the imported water mesh. The picture above is that test's render with the proxies scaled ×8 (1 m is sub-pixel on a 2 km world).

`blender --command extension validate integrations/blender/jenga_dunia_bridge` passes (`Success parsing TOML`). CI does not run Blender; run the test locally after changing the bridge or the exporters.

## Effects

Checked with Blender 5.3 and 4.2. With **Effects** on (the default), a project whose look has effects brings them in as native objects driven by the `JD Effects` empty; see [effects.md](effects.md). The check, on a world with every effect on:

```
$ scripts/effects-world.sh /tmp/fx
$ blender -b --python-exit-code 1 --python integrations/blender/test_effects.py -- target/debug/jd /tmp/fx/World.jdproj effects.png
```

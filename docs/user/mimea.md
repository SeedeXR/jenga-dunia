# Mimea vegetation

[Mimea](https://github.com/SeedeXR/mimea-3d) grows plants (trees, grasses, shrubs, seagrasses, kelp; 281 presets) with wind and water motion that runs in Blender, Unreal, Unity and Maya. The **Mimea plugin** ([`plugins/mimea`](../../plugins/mimea/); see [Plugins](../../plugins/README.md)) adds `terrain.mimea`, which plants a Jenga Dunia world with them:

- each point of a density mask grows a species whose habitat admits it: land plants on land, and a sea plant only inside the depth band Mimea measured for it;
- each plant carries the wind its spot on the terrain gets (faster on ridges and windward slopes, slower in hollows and lee slopes, turned along the slope) and the water flow at its spot on the seabed;
- Mimea's own importers then place the plants in Blender, Unreal, Unity and Maya with that motion running.

The two programs talk only through files and Mimea's command line. Nothing is linked. The shared format is specified in Mimea's [`integrations/JENGA_DUNIA.md`](https://github.com/SeedeXR/mimea-3d/blob/main/integrations/JENGA_DUNIA.md); the table below repeats the parts a Jenga Dunia user needs.

![A Jenga Dunia coast in Blender with Mimea plants: oaks on the slopes above a sand band, Zostera seagrass under the translucent sea](images/mimea-blender.png)

*A 512 m coast (256² cells) planted with oak, grass, Zostera seagrass and sugar kelp, imported through the Blender bridge and rendered with EEVEE. The kelp grows deeper, out of frame. The terrain and sea materials are render-only.*

## Plant a world

```
$ export MIMEA_BIN=~/mimea/build/mimea MIMEA_PRESETS=~/mimea/presets
$ jd --json op terrain.mimea --project Small.jdproj --params '{
    "mask": "mask", "path": "veg/coast.json", "spacing_m": 14, "engine": "unity", "cull_m": 300,
    "species": [{"preset": "oak", "weight": 2}, {"preset": "grass", "weight": 3},
                {"preset": "zostera_marina"}, {"preset": "sugar_kelp"}],
    "sea": {"depth": "depth", "exposure": "exposure", "current": "current", "fetch_km": 30}}'
{ "path": "Small.jdproj/exports/veg/coast.json", "weather": "Small.jdproj/exports/veg/coast_weather.json",
  "assets_dir": "Small.jdproj/exports/veg/coast_plants", "count": 1217, "dropped": 16,
  "variants": ["oak_v0", "oak_v1", "oak_v2", "grass_v0", …, "sugar_kelp_v2"], "bytes": 85442, "mimea_ms": 680,
  "sea": { "wave_height_m": 0.708, "period_s": 3.87, "depth_m": 16.2, "current_mps": 0.24, "current_toward_deg": 0.0 } }
```

*Real output on the world in the pictures: 512 m with the sea-level node's `depth`, `exposure` and `current` published, and a walkable mask as `mask`.*

What the op does:

1. **Habitat.** For each species it runs `mimea info <preset> --json` and reads its habitat.
   - Mimea records a depth band for 11 sea plants, from measurements; for example giant kelp grows at 7–40 m.
   - Land plants carry no elevation or slope band, because none was researched. Use the mask, or `slope_deg`, to keep trees off cliffs.
   - A species' `habitat` field overrides what `info` reports.
2. **Scatter.** It scatters the mask as `terrain.scatter` does: one jittered candidate per `spacing_m` cell, kept with the mask's probability. It takes `seed`, `jitter`, `time` and `slope_deg` too.
3. **Species.** Each point grows one species whose habitat admits it, chosen by `weight`, plus one of that species' seed variants.
   - Points no species can grow on are dropped and counted in `dropped`. Examples are water deeper than every sea plant's band, or land with only sea plants listed.
   - Points on the waterline are dropped too: where a cell has wet and dry corners, a plant would stand half in either medium.
4. **Files.** It writes three things beside `path`:
   - the instances file;
   - `<stem>_weather.json`;
   - `<stem>_plants/`, holding each variant from `mimea <preset> -s <seed> -n <name> -o … -f glb,fbx --portable --json`, run in parallel, one process per variant, as many at once as there are cores. Variant 0 keeps the preset's own seed. `--portable` copies the dataset textures in, so the folder works anywhere.
5. **No binary.** Without a `mimea` binary (`MIMEA_BIN`, then `PATH`; never named in the request, so no client can make `jd` run another program), the instances and weather are still written and the op warns `W_MIMEA_MISSING`. Species without a `habitat` are then planted as land plants, and the op names them in `W_MIMEA_HABITAT`: give a sea plant its `habitat`. Bare preset names are looked up under `presets_dir`, then `MIMEA_PRESETS`, then a `presets/` folder up to three levels above the binary.
6. **Where.** `mask` is optional; unset, every point has density 1. `region_m` (`[u0, v0, u1, v1]`, metres from the south-west corner) keeps only that rectangle, to match a region import.

Studio's scatter section has the same in two controls: **Mimea species** (comma-separated names or `.species` paths) and **Plant with Mimea**. It writes `exports/<mask>_mimea.json`, and uses the sea layers automatically when the project publishes `depth` (plus `exposure` and `current`).

### The terrain the plants stand on: `engine`

Each engine builds its terrain from a different grid:

- Jenga Dunia's mesh export (`terrain.export_mesh`, used by Blender) puts its vertices at cell centres.
- Unity's Terrain puts sample *i* at *i* × extent / (res − 1) on a 2ⁿ+1 square, with the extra samples repeating the edge.
- Unreal's Landscape puts sample *i* at *i* × extent / (n − 1).

On a steep world these are different surfaces. Plants read off the cell centres floated up to 1.4 m over Unity's terrain on 2 m cells. Set `engine` to `unity` or `unreal` for plants that go into that engine. For a tiled profile export, also give its `tiles` and `shared_edges`: each tile is its own terrain on its block of the world. Leave `engine` unset for Blender, Maya or glTF, and give the mesh export's `step` instead; the engine add-ons below pass it for you. On a mesh imported at step 2, plants read off the full grid floated up to 4.5 m.

Engines also each choose which diagonal splits a cell into two triangles. A plant stands on the lower of the two triangulations, so it never floats over any engine's terrain and sinks at most the difference. Measured worst cases on steep test worlds:

| Engine | Highest float | Deepest sink | Test world |
|---|---|---|---|
| Unity | 5.6 mm (the terrain's 16-bit heights) | 0.16 m | 2 m cells |
| Blender | 3 mm | 1.2 m | 8 m cells, 500 m relief |

## The files

| | |
|---|---|
| Frame | The terrain export's, which is also glTF's: +X east, +Y up, +Z south, metres, origin at the world centre. `y` is the absolute height, so a plant lines up with `terrain.export_mesh`'s GLB without a transform. |
| Instances | `{"format": "mimea-instances", "version": 1, "name", "assets_dir", "world_extent_m", "variants", "columns", "cull_m"?, "cast_shadows"?, "instances": [[…], …]}` |
| Columns | `variant` (index into `variants`), `x`, `y`, `z` (millimetres), `yaw` (radians, turning +x toward +z), `scale`, `wind`, `wind_dir`, `water`, `water_dir`. Readers look columns up by name; a missing one defaults to wind 1, wind_dir 0, water 1, water_dir 0. |
| `wind` | The plant's wind speed ÷ the world wind's. |
| `wind_dir` | The local wind direction − the world wind direction, radians. |
| `water` | The plant's near-bed water speed ÷ the reference's (the weather file's sea at `depth_m`). 0 on land. |
| `water_dir` | The local current direction − the world current direction, radians, in the same sense as yaw. |
| Weather | `{"format": "mimea-weather", "version": 1, "wind": {"speed_mps", "toward_deg"}, "sea"?: {"wave_height_m", "period_s", "depth_m", "current_mps", "current_toward_deg"}}`. Directions are degrees from +x toward +z, the way the flow goes. |
| From Jenga Dunia's settings | `toward_deg` = (world `azimuth_deg` + 90) mod 360, because the world wind is the compass direction it blows from. `current_toward_deg` = (current layer − 90) mod 360. |
| Assets | `<assets_dir>/<variant>.glb` / `.fbx`, plus `<variant>.mimea.json` (wind response, LOD sizes and the full materials: roughness, bark relief, glow, light through leaves) and the textures. Mimea's importers build each engine's materials from that file, so keep it beside the model. |

## The physics

![Every plant of the coast above, seen from above: land plants coloured by their wind factor from blue (0.7) through white (1) to red (1.3), sea plants by their water factor from pale (0.5) to deep teal (5)](images/mimea-wind-water.png)

*Every plant of the world above, seen from above, over the terrain's shading. North is up and the world wind is a westerly.*
- *Land plants are coloured by `wind`. The key on the left of the bottom strip runs 0.7 (blue) through 1 (white) to 1.3 (red).*
- *Sea plants are coloured by `water`. The key on the right runs 0.5 (pale) to 5 (deep teal), on a log scale.*
- *Ridges and the high ground run fast; hollows and low lee shores run slow.*
- *The seagrass in the shallow bays feels the most water. The deep south-east is bare, below every listed species' band.*

**Wind over the terrain [research-backed].** The wind model is MicroMet's (Liston & Elder 2006, *J. Hydrometeorology* 7:217), implemented as MeteoIO implements it (`Interpol2D::ListonWind`, `DEMObject::getCurvature`).

- Ωs, the slope along the wind = β · cos(θ − ξ), where β is the slope in radians, ξ the aspect and θ the direction the wind blows from.
- Ωc, the curvature = the mean over the W–E, S–N, SW–NE and NW–SE lines through the cell of (z − the mean of the two ends η away) / 2η.
  - `curvature_m` (η) defaults to 240 m. MicroMet sets it to about half the distance from a ridge to the next valley.
- Both are rescaled over the world to −0.5..+0.5.
- The speed factor is 1 + 0.58 Ωs + 0.42 Ωc.
- The direction turns by −0.5 Ωs sin 2(ξ − θ) (Ryan 1977): the wind bends along the slope.
- A flat world gives exactly 1 everywhere, with no turn.

**Water under the sea [research-backed].** Linear (Airy) waves move the bed at u_b = π H / (T sinh k d).

- The wave number k comes from the dispersion relation, using Fenton & McKee's explicit form (within 1.7 %).
- H and T are the wind sea Jenga Dunia already computes for the sea-level node: JONSWAP growth over `fetch_km`, capped at a fully developed Pierson–Moskowitz sea.
- H is scaled at each plant by the sea's `exposure` (low in the lee of islands and headlands).
- H is capped at 0.78 × the depth, because higher waves have broken. Without the cap, plants in 1 cm of water read 746 times the reference.
- The drift current is 3 % of the wind speed [E]: the wind-drift rule of thumb, with no field of its own. Its direction comes from the `current` layer: offshore with the wind, alongshore near land.
- The reference depth is the sea plants' median depth.

**Not modelled.** These are left out:
- shelter under a forest canopy;
- tilting plants to the ground: every plant stands upright (Mimea's instance format takes an optional ground normal, but the plugin does not write one);
- local vortices;
- spatially varying current speed (only its direction varies);
- river plants.

## In the engines

Planting again from the same `plants.json` replaces the earlier plants. A different file adds a second planting, even when both have the same name. The Blender and Maya add-ons keep each planting's files in the project, under `exports/mimea/`, one folder per terrain, species list and mask: planting those again (another spacing or seed) replaces the plants, other species or another mask adds to them. Do not delete that folder while a saved scene uses it: the plants' textures are in it.

The plugin's add-ons place the plants with Mimea's own importers, so they move. Each acts on a terrain Jenga Dunia's own bridge imported, which remembers its project, layer, grid step and region. Every check below runs headless on real Mimea assets and compares every placed plant with its row and with the terrain under it.

**Blender** (`plugins/mimea/blender/jenga_dunia_mimea`, a Blender extension beside the Jenga Dunia Bridge):
- Install both add-ons. Import a project with **File ▸ Import ▸ Jenga Dunia project**.
- Select the terrain and choose **Object ▸ Jenga Dunia ▸ Plant with Mimea**, giving species, mask, spacing and seed. The plants come in as a collection nested in the terrain's.
- The add-on's preferences take the **mimea executable**, the **Mimea presets** and the **Mimea Blender importer** (Mimea's `integrations/blender`), or the variables `MIMEA_BIN`, `MIMEA_PRESETS` and `MIMEA_BLENDER`.
- `plugins/mimea/blender/test_mimea.py` is the headless check:
  - 1 024 plants as exact copies: 1.6 s;
  - 2 704 plants as Geometry Nodes instances: 0.95 s;
  - in both, no plant more than 1.4 mm above the terrain (millimetre rounding × slope), the deepest 1.5 m into it on 8 m cells of 500 m relief;
  - on a mesh imported at step 2, none above it;
  - on a region import, every plant inside the region.

**Unreal** (`plugins/mimea/unreal/jd_mimea.py`):
- `jd_mimea.place(plants.json)` imports through `mimea_unreal.import_meadow`: one hierarchical instanced mesh per variant, with each plant's wind and water in custom data 0–3.
- It moves the actors to the Landscape's location + (extent_x × 50, extent_y × 50, 0) cm, as the caves and the water. Plant with `engine: "unreal"`.
- `MIMEA_UNREAL=…/integrations/unreal scripts/unreal-import-check.sh --mimea plants.json` runs `jd_mimea.verify` in UE 5.9. It uses `-RenderOffscreen`, because Mimea compiles its flow materials.
  - Positions match to 3·10⁻¹¹ cm, yaw to 1.5·10⁻⁵°, scale exactly, custom data to 2.4·10⁻⁷.

**Unity** (`plugins/mimea/unity/Editor/JengaDuniaMimea.cs`):
- Copy it, and Mimea's `integrations/unity` `Editor`, `Runtime` and `Shaders` folders, into `Assets/`.
- `JengaDunia.Mimea.Place("Assets/…/plants.json", terrainCorner)` imports through `MimeaMeadow.Import`. That gives per-plant GameObjects up to 500 plants, and Mimea's instanced renderer above.
- It puts the meadow at the terrain's corner + (extent_x / 2, 0, extent_z / 2), turned 180° about Y, as the caves and water: Unity's model import mirrors x, and Jenga Dunia's terrain is +X east, +Z north.
- It adds 180° to `MimeaWeather`'s directions so the wind turns with the plants. A westerly reads `directionDeg` 0 (+X, east).
- Plant with `engine: "unity"`.
- `MIMEA_UNITY=…/integrations/unity scripts/unity-import-check.sh --mimea plants.json <unity profile dir> [--gameobjects]` builds Jenga Dunia's Terrain from the profile, places the plants, and measures each against its row and against `Terrain.SampleHeight` under it.
  - Positions match to 0.2 mm, no plant is more than 5.6 mm over the terrain, and the deepest is 0.16 m into it.

**Maya** (`plugins/mimea/maya/jd_mimea_maya.py`):
- Import the terrain with Jenga Dunia's `integrations/maya/jd_maya.py`: `jd_maya.import_project(project)` or **Jenga Dunia ▸ Import project…**. That gives a group `JD_<project>` tagged with the project, layer and step. Its texture is kept in Maya's project, under `sourceimages/JengaDunia/<project>`.
- Then call `jd_mimea_maya.plant(group, "oak, grass", mask=…)`, or select the group and choose **Jenga Dunia ▸ Plant with Mimea…**.
- Mimea's `mimea_maya.import_meadow` places the plants under the group: one deformed copy per plant up to 200 plants, and above that a Maya instancer whose plants share wind-driven sources by place along the wind and by facing (each leans downwind, within 45°), all with Mimea's `mimeaFlow` deformer (compiled when Mimea built it for this Maya, else Python).
- Maya is Y-up in centimetres, and the FBX import scales the metre file ×100, so terrain and plants line up with no transform.
- Point `MIMEA_MAYA` at Mimea's `integrations/maya`.
- `mayapy plugins/mimea/maya/jd_mimea_maya.py <jd> <project> "<species>" <spacing>` checks it headless (Maya 2027, compiled deformer):
  - 64 plants as copies: 3.3 s, no plant more than 0.12 cm above the terrain, the deepest 8.0 cm into it;
  - 1 369 plants through the instancer: 3.5 s, 0.08 cm above, 15.5 cm into it.

## Cost

Measured on an M4 Mac with release builds and the real `mimea` 0.3.0.

| Plants | World | `terrain.mimea` (peak RSS) | of which `mimea` | Blender | Unreal 5.9 import (editor RSS) | Unity 6000.4 import (editor RSS) | Maya 2027 (mayapy RSS) |
|---:|---|---:|---:|---:|---:|---:|---:|
| 64 | 512 m, 256² | — | — | — | — | — | 3.3 s, copies (3.2 GB) |
| 1 199 | 512 m, 256² | 1.6 s (58 MB) | 0.75 s, 7 variants | 2.2 s* | 13.4 s (2.0 GB) | 0.23 s instanced / 6.9 s GameObjects | 3.5 s, instancer, 1 369 plants (4.4 GB) |
| 1 024 | 2 km, 256² | — | — | 1.6 s (copies) | — | — | — |
| 2 704 | 2 km, 256² | — | — | 0.95 s (instanced) | — | — | — |
| 35 832 | 2 km, 1024² | 1.2 s (88 MB) | 1.3 s CPU, 15 variants | 5.1 s* | 25.9 s (2.5 GB) | 0.65 s (0.77 GB) | — |
| 91 957 | 2 km, 1024² | 1.9 s (96 MB) | 1.6 s | — | 22.6 s (2.9 GB) | 0.96 s (0.90 GB) | — |
| 474 240 | 2 km, 1024² | 2.3 s (134 MB) | 1.5 s | — | — | — | — |
| 935 883 | 4 km, 2048² | 2.2 s (378 MB) | 0.9 s | — | — | — | — |

\* Measured by Mimea's own Blender test on these files.

- The `mimea` subprocesses dominate small plantings. Jenga Dunia's own part grows linearly: about 0.8 s for 474 k plants.
- The instances file is about 72 bytes a plant: 68 MB for 936 k.
- In Unreal the variants' FBX imports dominate, and filling the HISMs is cheap.

## Tests

| Where | What it checks |
|---|---|
| `plugins/mimea/src/model.rs` | Ridge speed-up and lee slow-down; a plain beside one hill keeps the world wind exactly; no turn square to the wind or on flat ground; Airy's shallow-water limit; habitat picking and the waterline drop; depth-limited breaking; plants on the lower triangulation of the mesh at step 1 and 2, of untiled Unity and Unreal terrains and of a tiled, shared-edge Unity export; the file formats. A changed sign or formula in the wind, its scaling, the habitat filter, the orbital speed, the breaking cap, the waterline test or the mesh step fails them. |
| `plugins/mimea/src/lib.rs` | `terrain.mimea` end to end with a stand-in `mimea`: `info`'s habitat decides land and sea; variant 0 keeps the preset's seed; `--portable` is passed; no mask plants everywhere; a region keeps its rectangle; tiles that do not cut the world, a bad region, bad presets, variant counts and formats are refused; unknown habitats are named in `W_MIMEA_HABITAT`. |
| `crates/jd-plugins` | Every plugin registers the operations its `plugin.json` promises, and its engine add-ons and guide exist. |
| `fixtures/smoke/wm-gaea.json` | The same op through the `jd` CLI and the MCP server, with any Mimea install on the machine hidden from them. |
| `apps/studio/tests/window.rs` | Studio's Plugins section lists the plugin; its Mimea row writes the instances and the weather. |
| `apps/desktop/e2e/mimea.spec.ts` (Playwright) | A coast built in the Editor's graph panel (sea level, its layers wired by hand), then planted: oaks on land, seagrass under the sea, the westerly toward +x. |
| Engine checks above | Blender, Unreal, Unity and Maya on real Mimea assets. |

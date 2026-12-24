# Unreal Engine import (headless verification)

`jd_import_check.py` runs inside `UnrealEditor-Cmd` (`-ExecutePythonScript`, unattended, no
renderer) and reports, as JSON next to the input, what Unreal made of a Jenga Dunia export:

- `JD_PROFILE=<dir>` — a `terrain.export_profile {profile: "unreal"}` directory: every PNG goes
  through Unreal's texture importer; the report carries each asset's size and asset-registry
  `SourceFormat` (`TSF G16` for the heightmap, `TSF G8` for the weightmaps is what the profile
  promises and what `ok` requires) and the README's Z scale parsed back.
- `JD_MESH=<file>` — a `.glb` or `.fbx` from `terrain.export_mesh`: the Interchange importer;
  the report carries the StaticMesh's triangles, vertices, sections, UV channels, bounds in
  centimetres and materials, plus whatever came alongside (textures, a material instance).
  Interchange builds imported meshes as **Nanite** by default (UE 5.8
  `InterchangeGenericMeshPipeline::bBuildNanite = true`), and a Nanite mesh's LOD0 render data
  is its *fallback* — reduced to `FallbackRelativeError` 1.0 (a 524 288-triangle terrain gets a
  1 026-triangle fallback). The report's `triangles` / `vertices` are therefore the asset
  registry's `NaniteTriangles` / `NaniteVertices` (the mesh Unreal keeps and renders), with the
  fallback under `nanite`; acceptance requires them to equal what the exporter wrote.

`scripts/unreal-import-check.sh` is the wrapper: it writes a Blueprint-only `.uproject` under
`target/scratch/UnrealJD` (`DisableEnginePluginsByDefault`: only Python, Interchange and
InterchangeEditor load), finds the newest engine under `/Users/Shared/Epic Games` (or `UNREAL` =
the `UnrealEditor-Cmd` binary) and exits 1 unless the report says `ok`. A run takes 9–12 s on an
M4 (profile or mesh; 17–19 s with the engine's default plugin set, reports identical). The very
first launch of a freshly installed engine on a machine takes minutes — it is not a shader
warm-up: that run compiled no shaders, it loaded 627 engine libraries at ~0.4 s each while macOS
validated and paged in the fresh install, and every later run, in any project, loads them in well
under a second. It is paid once per machine and engine version; a `-ddc=Cold` sandbox run (empty
derived-data cache) still finishes in 21 s. `-NoShaderCompile` aborts the editor (NotNull assert)
and the `pythonscript` commandlet is not used either: it asserts inside
`AssetTools.ImportAssetTasks` because the editor subsystems the importers need are not up
(evidence: `docs/research/research-log/2026-10-22-unreal-first-run.md`).

Not covered: the Landscape actor. Unreal has no scripting entry point that builds a Landscape from
a heightmap file; that step is the editor's Landscape mode → Import from file, with the Z scale
and location the profile's README states. Known loss, read from the engine source: UE 5.8's glTF
parser does not implement `EXT_mesh_gpu_instancing`, so the instanced scatter GLB imports as plain
geometry — use the CSV / DataTable route from `terrain.scatter {engine: "unreal"}`.

## Landscape material

`jd_landscape_material.py` builds the Landscape material from a profile: run it in the editor (Tools ▸ Execute Python Script, with `JD_PROFILE` set to the profile folder) or `import jd_landscape_material; jd_landscape_material.build(dir)`. It imports each layer's packed tiles — `detail_<name>_albedo_height.png` (A = height), `detail_<name>_normal.png` (OpenGL; the import flips green for Unreal's DirectX) and `detail_<name>_orm.png` (R AO, G roughness, B metallic; linear, TC_Masks) — and builds `M_JD_Landscape`: four `LandscapeLayerBlend` nodes (base colour, normal, roughness, ambient occlusion), every layer `LB_HeightBlend` on its tile's height, sampled through `LandscapeLayerCoords` at the layer's `tile_m` (mapping scale = tile_m ÷ cell size); flat-colour layers blend their colour and roughness. Assign it to the Landscape; the Paint panel lists the layers by name — create each layer's info there (+ ▸ Weight-Blended Layer: Unreal 5.8's Python cannot name a `LandscapeLayerInfoObject`, its LayerName is read-only) and import `weight_<name>.png` onto it. The headless check builds it and reads it back (base colour fed by the layer blend, every layer height-blended, three textures per textured layer); then a second pass with a real RHI (`-RenderOffscreen`) compiles it for this Mac's platform and requires a non-zero pixel-shader instruction count (Metal SM6 reports 334 whatever the material holds — with or without Custom nodes or multiply layers — so read it as compiled or not, not as a cost). That pass found that textures imported without saving vanish in the next session, leaving a material that does not compile — the module now saves each texture. A layer's `tiling` (anti-tiling: `detile`, `macro_variation`, `cliff`) is built as one Custom HLSL node per texture — two noise-offset samples blended (the viewport's noise), side projection on steep normals for colour and ORM (the normal tile stays top-down: a side-projected one would need its axes turned to the face), world-scale colour noise — verified the same way, and a deliberately broken snippet drops the count to 0, so the check does catch HLSL errors. Running it again rebuilds `M_JD_Landscape` in place, so a Landscape that uses it keeps it.

Scatter: `jd_scatter.py` places `trees_unreal.csv` (from `terrain.scatter {engine: "unreal"}`) as one actor, `JD_Scatter`, with a hierarchical instanced static mesh: the model named in `trees_unreal.csv.jd-scatter.json` is imported mesh by mesh, its `*_LOD1…` meshes set as LODs of the `*_LOD0` mesh (`StaticMeshEditorSubsystem.set_lod_from_static_mesh` — a Blender FBX has no LOD-group node for the importer's own LOD import), one instance per row, `cull_m` as the cull distance; rows with `NX,NY,NZ` tilted so their up axis is that vector (the yaw kept), `cast_shadows: false` turning the HISM's shadows off; one mesh per level (it refuses `Trunk_LOD0` + `Leaves_LOD0`: join each level first), and a model without LOD names is imported as one combined mesh; without a model the engine cone stands in. Save the level afterwards. The headless check runs it when the profile folder holds `trees_unreal.csv` and requires as many instances as rows and the exported LOD count: `fixtures/lod-tree.fbx` → 3 LODs, 56 of 56 instances, cull 40 000 cm.

Navigation: `jd_nav.py` places one `NavModifierVolume` (`NavArea_Null`) per box of `nav.json` (from `terrain.export_profile {nav}`) as `JD_Nav_<n>` — the editor's 200 cm cube brush scaled to the box, X east, Y south, Z up in centimetres from the Landscape's location (its north-west corner; the origin when the level has none yet; `jd_scatter.py` offsets its instances the same way) — and sets the file's slope on the level's RecastNavMesh (or the class default for the session when there is none yet — Project Settings ▸ Navigation Mesh ▸ Agent Max Slope keeps it); the check reads it back. Rebuild paths afterwards (Build ▸ Build Paths). The headless check reads every volume back (position and size to a centimetre, area Null); the navmesh builds over editor ticks a one-shot headless script does not get, so its blocking is proven by the Unity check.

Multiply layers (`"blend": "multiply"` in materials.json: a tint, or wet ground from `jd.hydrology.wet_ground@1`) are not paint layers in the blend: create a **Non Weight-Blended** layer of that name and import `multiply_<name>.png` onto it. The material samples it (`LandscapeLayerSample`) and multiplies the blended base colour by lerp(1, the layer's colour, the weight) and the roughness by lerp(1, its roughness, the weight) — wet ground goes darker and glossier without changing what it is painted with. The check follows the base colour's Multiply chain down to the layer blend and requires one Multiply per multiply layer (verified on a river project's `wet` layer).

## Caves

A profile exported with `caves: true` carries `cave_<n>.glb` and `caves.json`. The headless check imports each GLB through Interchange and measures how the axes mapped: +x → X (east), +z → Y (south), +y → Z (up), metres → cm, 0 m error on each axis (UE 5.8). Place the cave actor at the Landscape's location + (extent_x × 50, extent_y × 50, 0) cm, unrotated; the README in the profile gives the numbers. The mouths open through `holes.png` on the Landscape's Visibility layer (the landscape material needs a Landscape Visibility Mask node).

## Water

A profile exported with `water: true` carries `water.glb` and `water.json`: the water surfaces of every published `lakes` / `*_water` depth layer standing on the terrain, plus each waterfall's two-sided sheet, in the caves' frame. The headless check imports it through Interchange like the caves (0 m bound error on each axis on the terraced-rivers test scene). Place it as a cave — the Landscape's location + (extent_x × 50, extent_y × 50, 0) cm, unrotated — and give it a translucent water material (two-sided for the falls).


Roads: `roads.glb` (from `terrain.export_profile {roads: true}`: each placed spline's surface as a ribbon 5 cm above the terrain) imports and places as the water; the check reads its axis mapping from `roads.json`'s bounds (exact).

Regions: `jd_region.place("<file>.glb.jd-region.json", landscape_location_cm=…)` imports a `terrain.export_mesh {region_m}` GLB and spawns it where it sits in the world — the Landscape's location + (extent_x × 50, extent_y × 50, 0) cm in the world's frame, + ((extent_x / 2 + x) × 100, (extent_y / 2 + z) × 100, 0) cm when `region_centred`. The check runs `jd_region.verify` on every region sidecar in the profile folder: each corner sample is a vertex at its true place (measured 0.001 cm; the check allows 0.01 cm, more on big worlds for float32 metres), and the world-frame and centred exports of the same region land on the same bounds (within 0.5 cm). A sidecar whose centre was moved 1 m fails it.

Cliffs: `cliffs.glb` (from `terrain.export_profile {cliffs: {…}}`: the steep faces pushed out into overhangs) imports and places as the water, the heightmap being the base heightfield lowered under it; set its collision to complex-as-simple and give it a tri-planar rock material. The check maps its axes from `cliffs.json`'s bounds (exact).

The flow map `water_flow.png` (water direction and Manning speed in R, G around 0.5, depth in B, water in A; layout and scale in `water.json` → `flow_map`) is data, not colour: import it with sRGB off and `TC_VectorDisplacementmap` compression (the check does: 512², linear) and sample it in the water material with the water mesh's UVs.
## Effects

`jd_effects.py` builds the look's effects (`effects.json` of a profile exported with `"effects": true`) as native actors and materials, every property a scalar of `MPC_JD_Effects` ([docs/user/effects.md](../../docs/user/effects.md)). Check:

```
scripts/effects-world.sh /tmp/fx
scripts/unreal-import-check.sh --effects /tmp/fx/unreal /tmp/fx/terrain.glb
```

It reads back the properties, the instances and their data, and the sun's direction; edits a property and sees the actor follow; compiles every material and takes `jd-unreal-effects.png` (the terrain mesh stands in for the Landscape). Verified with Unreal 5.9. The first run in a new project compiles the engine's own shaders and takes some minutes; after that, about 20 s.

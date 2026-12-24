# Unity import (headless verification)

`Editor/JengaDuniaImport.cs` rebuilds a Unity Terrain from a `terrain.export_profile` directory —
`heightmap.r16` + its `.jd-height.json` sidecar, every `weight_<name>.png`, `materials.json`
(colours per layer) and `trees_unity.json` (from `terrain.scatter {engine: "unity"}`) — and
writes `jd-unity-import.json` next to it with what Unity actually got: TerrainData resolution,
terrain size, sampled height range, terrain layers, tree count, warnings.

Run it without opening Unity:

```
scripts/unity-import-check.sh <profile dir> [extent_x,extent_z]
```

The script creates a scratch project under `target/scratch/UnityJD` on first use, copies the
Editor script into it and runs `Unity -batchmode -nographics -executeMethod JengaDunia.Import.Run`.
It needs a Unity editor (`UNITY=/path/to/Unity` or the newest under
`/Applications/Unity/Hub/Editor`) with an activated licence; the acceptance scenario
(`scripts/acceptance.mjs`) runs it when one is found and marks item 13 from Unity's report.

Conventions it relies on (the same the profile README states): the r16 is little-endian with
row 0 = south, so `heights[y, x]` needs no flip; weightmaps have row 0 = north and are flipped;
weights are normalised per texel; `nx`/`nz` in `trees_unity.json` are the normalised
`TreeInstance.position`, the height is sampled from the terrain. A source that is not a 2ⁿ+1
square is placed on the next valid resolution with the edge value padding the last row/column —
the report says so.

`scripts/unity-import-check.sh --fbx <file.fbx>` runs the `Fbx` method instead: it copies the file into the scratch project, lets Unity's `ModelImporter` (the Autodesk FBX SDK behind it) import it and reports meshes, vertices, triangles and bounds — the cross-check for `jd export mesh terrain.fbx`.

Verified on Unity 6000.4.8f1 (macOS) with the acceptance world — see `docs/user/cli-quickstart.md`.
MIT, like the rest of the repository.

## Terrain material and height-based blending

Layers with a texture set or grain carry a mask map (`detail_<name>_mask.png`: R metallic, G ambient occlusion, B height, A smoothness), which `JengaDunia.Import.Run` assigns as the TerrainLayer's mask map. The terrain then gets a material for the active render pipeline: **URP** → `Universal Render Pipeline/Terrain/Lit`, **HDRP** → `HDRP/TerrainLit`, with **height-based blending** on (it reads each layer's mask-map B; Unity applies it to at most 4 layers, so more layers leave it off with a warning) and a 0.25 height transition. The **built-in** pipeline has no height-based blending and ignores mask maps: the importer keeps Unity's default terrain material and says so. Checked headlessly on Unity 6000.4.8f1: `scripts/unity-import-check.sh <dir>` (built-in: `pipeline: built-in`, mask map assigned) and `scripts/unity-import-check.sh --urp <dir>` (URP 17.4 installed offline from the editor's bundled packages: `terrain_shader: Universal Render Pipeline/Terrain/Lit`, `height_blend: true` read back from the material's `_TERRAIN_BLEND_HEIGHT` keyword). HDRP is wired the same way but not checked headlessly.

Trees: `trees_unity.json` (from `terrain.scatter {engine: "unity"}`) places the instances; with a `model`, its sidecar `trees_unity.json.jd-scatter.json` names the FBX copied beside it, which the importer imports as the tree prototype — Unity's model importer makes a LODGroup of its `*_LOD<n>` meshes (`tree_lods` in the report) — and `cull_m` becomes the Terrain's `treeDistance` (`tree_distance`). Without a model a capsule stands in. `cast_shadows: false` in the sidecar makes a prefab of the model whose renderers do not cast; tilted instances (`align`) are reported and stand upright, as Unity's terrain trees must. Checked headlessly: `fixtures/lod-tree.fbx` → 56 trees, `tree_lods: 3`, `tree_distance: 400`.

Navigation: with `nav.json` (from `terrain.export_profile {nav}`), the importer places one `NavMeshModifierVolume` (area 1, Not Walkable) per blocked box under `JD_Nav`, adds a `NavMeshSurface` to the terrain and builds the navmesh, saved as `Assets/JengaDunia/NavMesh.asset`. It probes each box's centre before and after the volumes: it fails the import if one that was walkable before is still on the navmesh, warns about centres that were off it already (too steep — they test nothing), and builds it for an agent type named **Jenga Dunia** whose slope is the file's (created once in ProjectSettings/NavMeshAreas.asset, reused after; the default agent is left alone; `nav_agent_slope` reads it back). Both components come from the AI Navigation package (`com.unity.ai.navigation`); the importer finds them by name, so it compiles without the package and says so. `scripts/unity-import-check.sh` installs the package offline from the editor's own tarball when the profile has `nav.json`. Checked: a flat world with 8 painted no-go squares — 8 of 8 probe points on the navmesh before the volumes, 0 after.

Multiply layers (`"blend": "multiply"`: a tint, or wet ground) have no Unity equivalent — terrain layers are normalised paint layers, and Terrain Lit has no multiply pass — so the importer leaves them out and warns (`multiply layer wet … not applied`); `multiply_<name>.png` and the layer's colour and roughness factors are in the export for a custom terrain shader. Checked headlessly on a river project with a `wet` multiply row: one terrain layer, the warning, `ok: true`.

## Caves

A profile exported with `caves: true` carries `cave_<n>.fbx` and `caves.json`. `JengaDunia.Import.Run` imports each cave with mesh colliders and places it at rotation Y = 180° and the terrain's centre (the FBX is in the terrain export's frame: x east, y up, z south, centred), then checks every entrance in `caves.json` lies within a few metres of the placed mesh (`cave_entrance_max_dist_m` in the report; 2.25 m on the test mine). The mouths open through `holes.png` (`SetHoles`); in URP, enable Terrain Holes in the URP asset or they vanish in builds.

## Water

A profile exported with `water: true` carries `water.fbx` and `water.json`: the water surfaces of every published `lakes` / `*_water` depth layer (rivers, wetlands, plunge pools) standing on the terrain, plus each waterfall's two-sided sheet, as one mesh in the same frame as the caves. `JengaDunia.Import.Run` places it the same way (rotation Y = 180°, the terrain's centre), without a collider, and checks that the probe point in `water.json` (the deepest water's surface) lies on the placed mesh (`water_probe_dist_m`; 0.0 m on the terraced-rivers test scene, 29 578 triangles with 15 falls). Give it a transparent water material, two-sided for the falls; `weight_rivers.png`, `weight_falls.png`, `weight_marsh.png` and `weight_swamp.png` paint the banks when those masks are exported.


Roads: `roads.fbx` (from `terrain.export_profile {roads: true}`: each placed spline's surface as a ribbon 5 cm above the terrain) is placed as the water is, and `roads.json`'s probe — the first road's first point — must lie on it (checked headless: 0.1 mm) and stand `lift_m` above the Terrain built beneath it (`road_ground_gap_m`: −6 mm, the 16-bit heights).

Regions: a `terrain.export_mesh {region_m}` FBX saved into the profile folder comes with `<file>.jd-region.json`; the script places each one where it sits in the world — as the caves when it keeps the world's frame, at (extent_x / 2 + x, 0, extent_y / 2 − z) turned 180° about Y when it is `region_centred` ((x, z) its `region_centre_m`) — and checks the region's corner samples are vertices at their true place (`region_probe_max_dist_m`: 0.14 mm over 4 probes, a world-frame and a centred 500 m region on a 513² world; a sidecar whose centre was moved 1 m fails the import). A sidecar whose mesh is missing, or from a world of another extent, is skipped with a warning.

Cliffs: `cliffs.fbx` (from `terrain.export_profile {cliffs: {…}}`: the steep faces pushed out into overhangs) is placed the same way with mesh colliders; the heightmap is already the base heightfield, lowered under them. The script checks the probe lies on it and that no cliff vertex is under the Terrain (`cliff_vertices_under_terrain`: 0 for 1.97 M triangles on a 513² world). Give it a tri-planar rock material.

The flow map `water_flow.png` (water direction and Manning speed in R, G around 0.5, depth in B, water in A; layout and scale in `water.json` → `flow_map`) is imported to `Assets/JengaDunia/water_flow.png` as linear, uncompressed, clamped data for a water shader to read with the water mesh's UVs (its rows are written north first for Unity's FBX); checked headlessly: 512², and the texel under the water vertex nearest the deepest point reads wet and at full depth.
## Effects

A profile exported with `"effects": true` gets a **JD Effects** object: `Runtime/JengaDuniaEffects.cs` holds every property (with its range and a tooltip) and drives the sun, the fog, one Particle System per emitter, an overlay on the terrain and the water; `Runtime/JengaDuniaMirror.cs` is the sea's planar reflection. See [docs/user/effects.md](../../docs/user/effects.md). Copy `Editor`, `Runtime` and `Shaders` together. `scripts/unity-import-check.sh` (and `--urp`) checks them on such a profile and takes `jd-unity-effects.png`. Verified with Unity 6000.4, built-in pipeline and URP.

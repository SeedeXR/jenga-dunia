# CLI quickstart — `jd`

Status: Phase 1 (project management and diagnostics). Terrain generation, export and the desktop app arrive in Phase 2. Every output below was produced by the real binary on 2026-10-19 (macOS, Apple Silicon); ids and paths will differ on your machine.

## Build

```sh
cargo build --release -p jd-cli -p jd-mcp
./target/release/jd --help
```

## 1. Create a project

A project is a **directory** (`project.json`, `graph.json`, `scene.json`, `assets/`, `cache/`, `journal/`, …) — see `docs/spec/project-format.md`.

```
$ jd new ~/Worlds/Hills.jdproj --extent 2048 --resolution 1024 --seed 7
ok  project.create
{
  "project_id": "01M5A8NQE0HZV13SJFG7GV1B2P",
  "name": "Hills",
  "path": "~/Worlds/Hills.jdproj",
  "world": {
    "extent_m": [2048.0, 2048.0],
    "resolution_px": [1024, 1024],
    "tile_size": 512,
    "halo": 4,
    "origin": [0.0, 0.0],
    "seed": 7
  },
  "schema_version": 1,
  "dirty": false,
  "pending_journal": 0
}
```

## 2. Open it

```
$ jd open ~/Worlds/Hills.jdproj
ok  project.open
{ ... same summary ... }
```

If the app or a script crashed with unsaved changes, `open` warns `W_RECOVERY_AVAILABLE`; replay them with:

```
$ jd open ~/Worlds/Hills.jdproj --recover
```

## 3. Run any operation (scripting / agents)

Everything the GUI and the MCP server can do is an *operation*. `jd op` invokes one by id with JSON parameters; `--json` prints one envelope per line (NDJSON) so scripts can parse it.

```
$ jd op project.set_name --project ~/Worlds/Hills.jdproj --params '{"name":"Green Hills"}' --save --json
{"op":"project.open","schema_version":1,"request_id":"01M5A8NQF7RDN5JKK9ZBG8NGFG","status":"ok","result":{...}}
{"op":"project.set_name","schema_version":1,"request_id":"01M5A8NQFCYE81XEP1EM8SW2GR","status":"ok","result":{"name":"Green Hills",...}}
{"op":"project.save","schema_version":1,"request_id":"01M5A8NQFGZKV78R22PJ39KT62","status":"ok","result":{...,"dirty":false}}
```

List operations and print a schema:

```
$ jd schema --list
[
  { "id": "diag.env",       "description": "Report host environment and detected tools", "scope": "none" },
  { "id": "project.close",  "description": "Close the open project (unsaved changes stay in the journal)", "scope": "project-read" },
  { "id": "project.create", ... }, { "id": "project.info", ... }, { "id": "project.open", ... },
  { "id": "project.recover", ... }, { "id": "project.save", ... }, { "id": "project.set_name", ... }
]
$ jd schema project.create      # full request/result JSON Schema
```

Long operations register a job: `jd op jobs.list` shows running jobs with progress (`done/total`, current node) and `jd op jobs.cancel --params '{"id":1}'` stops one with `E_CANCELLED` (exit code 5). In one CLI process this is mostly useful to agents driving the MCP server, where `jobs.list` / `jobs.cancel` are tools like any other.

**Detached evaluation for agents.** In a long-lived process (the MCP server, the desktop app) `graph.evaluate_async` returns immediately with `status: accepted` and a `job_id`; `jobs.list` shows its progress, `jobs.cancel {id}` stops it, and `jobs.result {id}` hands over the finished op's envelope exactly once (`state: running | done | unknown`). Driven through the real MCP server on a 1024² world:

```
graph.evaluate_async → status accepted, job_id 1, returned after 3 ms
jobs.result 1        → running 0/2 jd.noise.fbm@1 … running 1/2 jd.output.height@1
jobs.result 1        → done after 444 ms: envelope status ok, layers ["height"]
jobs.result 1        → unknown (collected once)
graph.evaluate_async (hydraulic × 2000) → job_id 2; jobs.list: 2:graph.evaluate 1/3 jd.erosion.hydraulic@1
jobs.cancel 2        → true; jobs.result 2 → done: status error, E_CANCELLED, details.job_id 2
```

Detached jobs run on a bounded pool (half the cores) in submission order; extra ones wait with `state: queued` in `jobs.list`, and cancelling a queued job ends it without running. Pass `timeout_s` to `graph.evaluate_async` to have the job cancelled at a deadline — `jobs.result` then reports `E_TIMEOUT` with the job id. `priority: "high"` (or `"low"`; default `normal`) moves a job ahead of (or behind) the other queued jobs — it never interrupts one that is already running; `jobs.list` shows each job's `priority`. Driven through the real MCP server on a 10-core Mac (5 slots), 512² hydraulic × 4000 per job:

```text
submitted 7 jobs in 59 ms: running 1,2,3,4,5, queued normal 6, queued high 7
jobs.list: 1:rn 2:rn 3:rn 4:rn 5:rn 6:qn 7:qh        (id:state priority)
after cancelling 1 → 2:rn 3:rn 4:rn 5:rn 6:qn 7:rh   (high took the freed slot; normal still queued)
priority=urgent → E_INPUT_INVALID must be one of low, normal, high
```

(One CLI invocation is one process, so `jd op graph.evaluate_async` alone is not useful — the job dies with the process; use `jd op graph.evaluate`.)

**Overlapping evaluations.** Every journaled edit bumps the open project's revision, and an evaluation remembers the revision it started on. If the graph was edited while it ran — an agent editing behind a long job, the desktop's live preview racing a Generate — the finished evaluation publishes **no** layers and returns `W_STALE_GRAPH` ("evaluate again"), so a slow run can never overwrite a newer graph's result. Verified by a core test that edits a seed while a 2 000-step hydraulic job runs.

## 4. Generate terrain and export a heightmap

`jd terrain generate` opens the project, generates a noise heightfield for the project's world (extent, resolution, tiles from `project.json`) and optionally exports it in one go. The format follows the extension: `.exr` (32-bit float, exact), `.tif` (32-bit float TIFF, exact — GIS/DCC tools), `.png` (16-bit, quantised), `.r16` (Unity/Unreal raw), `.r32` (raw float).

```
$ jd terrain generate --project ~/Worlds/Hills.jdproj --seed 1 --fractal ridged --out ridges.exr
ok  project.open
{ ... }
ok  terrain.generate
{
  "layer": "height",
  "size_px": [4096, 4096],
  "tile_size": 512,
  "halo": 4,
  "stats": { "min": 42.47209, "max": 500.00003, "mean": 221.9, "non_finite": 0 },
  "content_hash": "…blake3…",
  "duration_ms": 157
}
ok  terrain.export_heightmap
{
  "path": "~/Worlds/Hills.jdproj/exports/ridges.exr",
  "sidecar": "~/Worlds/Hills.jdproj/exports/ridges.exr.jd-height.json",
  "format": "exr", "size_px": [4096, 4096], "range_m": [42.47209, 500.00003],
  "quantisation_step_m": 0.0, "flip_y": true, "bytes": 62666077
}
```

Options: `--kind open_simplex2|open_simplex2s|perlin|value|value_cubic|cellular`, `--fractal none|fbm|ridged|ping_pong`, `--feature-size <m>`, `--octaves 1..16`, `--min/--max <m>`, `--layer <name>`.

Quantised formats warn so nothing is lost silently, and the sidecar records the range needed to reconstruct heights:

```
$ jd terrain generate --project ~/Worlds/Hills.jdproj --out h.png
warning  W_EXPORT_LOSS: Png16 quantises heights to 0.0064 m steps; range recorded in the sidecar
```

Same seed → same `content_hash`, on any thread count and tile size (tested). Measured on an Apple Silicon laptop (10 cores): 4096² generation 157 ms, whole command 0.42 s, peak RSS 235 MB; the EXR is read by macOS ImageIO as 4096×4096, 32 bits/sample, and the PNG as 16-bit grayscale.

### Export the terrain as a mesh (glTF binary)

```
$ jd --json export mesh --project M.jdproj terrain.glb
{"op":"terrain.export_mesh","status":"ok","result":{"path":"M.jdproj/exports/terrain.glb","format":"glb",
  "vertices":262144,"triangles":522242,"step":1,"bytes":14656644,"extent_m":[2048.0,2048.0]}}
```

(512² world.) `.glb` is the default; `.obj`, `.stl` and `.ply` work the same way (below). The `.glb` is a single grid mesh in metres, +Y up, centred on the world like the viewport, with normals, UVs and a PBR material whose base colour is a baked texture — the viewport's hypsometric ramp (lowland green → ochre → rock → snow) blended towards rock on steep slopes, one texel per vertex — so it opens looking like the app in Blender, three.js or any glTF 2.0 importer. `--no-texture` (op param `texture: false`) writes the flat material instead. The Khronos glTF Validator reports 0 errors and 0 warnings for both (CI runs it on every push); on a 512² world the texture adds 0.42 MB to a 14.7 MB mesh.

**Decimation (LOD meshes).** `--target-triangles N` (op param `target_triangles`) collapses the sampled grid with quadric edge collapse (Garland–Heckbert) before writing: flat ground ends up as a few large triangles, ridges and gullies keep theirs, the footprint is pinned, and every face stays up-facing so the result is still a heightfield. Works for `.glb`, `.obj`, `.stl`, `.ply`, `.usda` and `.usdz`; `.fbx` keeps its quad grid (use `--step`). The GLB gets planar UVs, tangents and the full-field material maps, so a 60 k-triangle LOD still shades like the full mesh.

```
$ jd --json export mesh --project Bio.jdproj --layer land land-full.glb                           # 262 144 vertices, 522 242 triangles, 20.1 MB, 0.7 s
$ jd --json export mesh --project Bio.jdproj --layer land --target-triangles 60000 land-qem.glb  #  31 023 vertices,  60 000 triangles,  3.4 MB, 12.7 s (debug build)
```

![Optima comparison sheet, top and oblique views: the full grid, the 60 000-triangle decimation, and the difference heat map](images/cli-decimate.png)

Judged by an independent tool (Optima's `compare` of the two files, 40 000 surface samples, LOD preset): mean surface distance 0.00025 of the bounding diagonal (1.8 m on a 7.3 km diagonal), 99th percentile 0.0013 (9.4 m), Hausdorff 0.0031 (22.7 m, one point on a ridge), area ratio 1.016, silhouette IoU 1.00 (top) / 0.9996 (oblique), SSIM 0.96 / 0.99 — verdict pass. The Khronos validator reports 0 errors, 0 warnings. Decimation is O(n log n) on a global heap; thin the grid with `--step` first for worlds above ~1 M triangles.

**LOD chains.** `--lods N` (op param `lods`, 1..=8) writes the full mesh and `N` coarser levels beside it — `<stem>_lod1.<ext>`, `_lod2`, … — each decimated to a quarter of the previous level's triangles on the same grid, sharing one bake; the report lists them under `lods`. On the 128² default world:

```
$ jd --json export mesh --project World.jdproj --lods 3 --step 1 lod/terrain.glb
lod0 terrain.glb        32 258 triangles  1.27 MB   (128×128 albedo/normal/roughness)
lod1 terrain_lod1.glb    8 063 triangles  0.40 MB
lod2 terrain_lod2.glb    2 015 triangles  0.18 MB
lod3 terrain_lod3.glb      849 triangles  0.14 MB   (the decimator keeps the border vertices, so the last level stops above its ¼ target)
```

**Collision that never floats.** `collision: N` writes `<stem>_collision.<ext>` beside the mesh: a grid every N samples whose heights are the lowest within N samples, so every coarse triangle — a blend of its corners — lies at or below the visible surface (Terrain3D's conservative occluder): a character on it may sink a little, never hover, and as an occluder it never hides what is in front of the terrain. It is never finer than the main mesh (the vertex budget holds), and with `holes` a coarse quad is left out only where everything around it is a hole, so visible ground keeps its floor; the minimum takes three passes per line whatever N (van Herk / Gil-Werman). The report lists it under `collision`. Unit tests: on rough ground every coarse vertex is at or below every fine sample of the cells it touches, a 33² field at N = 4 gives 8 × 8 × 2 triangles against 32 × 32 × 2, and the linear-time window matches the plain one for every radius, edges included.

All four pass the Khronos glTF validator with 0 errors / 0 warnings. Not for `.fbx` (the FBX writer keeps the full quad grid); engines switch between the files by distance — a single file with `MSFT_lod` is not written.

**Normal and roughness maps.** The textured `.glb` also carries a tangent-space normal map and a roughness map baked from the *full-resolution* field (one texel per sample, capped at 2048 per side), plus a `TANGENT` attribute — the surface's ∂P/∂u, which is what MikkTSpace computes for a grid whose U runs east. The normal map is written **against the exported mesh**: at each texel the full-resolution normal (detail grain included) is expressed in the frame of the mesh's own interpolated normal, so on a full-resolution grid it is nearly neutral and on a coarse or decimated mesh it carries exactly the relief the triangles drop. Its bitangent points south, towards v = 0 — glTF's "up" in the image — so `TANGENT.w` is −1. Measured in Blender 5.2 by baking the shading normal (Cycles, object space) of north–south sine bumps exported at step 8 with the map and comparing it with the same field's step-1 mesh: median 6.8°, 95th percentile 34° (decimated to 4 000 triangles: 5.3° / 29°); a 26.6° ramp shades at (0.004, −0.451, 0.893) against its mesh normal (0, −0.447, 0.894). Before 2026-11-08 the map was written against flat ground with the bitangent pointing north, and Blender shaded that ramp flat — median error 99° on the bumps — so textured exports from earlier builds shade wrongly in Blender and other glTF viewers; re-export them. `scripts/blender/tangent_check.py` compares our tangents with Blender's `calc_tangents` on the 1025² default world: mean 0.34°, 99th percentile 1.6°, max 5.9°, bitangent sign in agreement on all 1 050 625 vertices (the script's earlier sign rule was inverted and had passed the flat-shading map). Decimated meshes get the MikkTSpace rule itself — per-triangle ∂P/∂u accumulated with corner-angle weights, then orthogonalised to the vertex normal (an 8 000-triangle decimation of that world: mean 2.2°, 99th percentile 53°, 432 of 18 782 vertices above 30° — extreme decimation leaves long thin triangles) — so the normal map needs no runtime tangent generation. That is what makes `--step` useful: a decimated mesh keeps the fine relief in shading. The viewport reads the same bake written against flat ground instead (slope included), decoded in that frame. Roughness is a stated rule, not a measurement — 0.92 on flat ground falling to 0.62 on steep rock, 0.6 above the snow line (metallic 0).

```
$ jd --json export mesh --project Bio.jdproj --layer land --step 8 land-step8.glb
{"...","vertices":4225,"triangles":8192,"step":8,"bytes":1200852,"texture_px":[65,65],"normal_px":[512,512]}
```

![Step-8 terrain (4 225 vertices) rendered in Blender: left the flat export, right the same mesh with the baked normal and roughness maps](images/cli-glb-normal-map.png)

Same 512² world at step 8: the flat file is 0.23 MB, the textured one 1.20 MB (normal 0.60 MB, roughness 0.29 MB, albedo 8 KB). Validator: 0 errors, 0 warnings (one `IMAGE_NPOT_DIMENSIONS` info for the 65² albedo). Blender 5.2 wires Base Color, Roughness, Metallic and Normal (through a Normal Map node) on import; Optima reads `hasTangents: true` and the three textures. Written for GLB only; the FBX export keeps the albedo alone.

Every mesh export reports its **topology** — the checks an importer trips over — so a chain of decimated LODs can be trusted without opening each file:

```
topo_grid.glb   522 242 tris   {"degenerate":0,"boundary_edges":2044,"non_manifold_edges":0,"unreferenced_vertices":0,"out_of_range":0}   (2 044 = the 512² grid's perimeter)
topo_dec.glb     59 999 tris   {"degenerate":0,"boundary_edges":2041,"non_manifold_edges":0,"unreferenced_vertices":0,"out_of_range":0}   (quadric collapse keeps it manifold)
topo.obj        522 242 tris   same as the grid; FBX reports no topology (it writes quads)
```


![The textured GLB rendered in an independent glTF viewer: iso and top views with green valleys, ochre mid-slopes, grey rock on steep faces and snow on the peaks](images/cli-glb-textured.png)

*The exported `terrain.glb` opened in a third-party viewer (Optima), not in Jenga Dunia — the colours come from the embedded texture alone.*

The same command writes **OBJ**, binary **STL** and binary **PLY** by extension — `jd export mesh --project X.jdproj terrain.obj` (positions, UVs, normals, `v/vt/vn` faces, no MTL), `terrain.stl` (face normals, the usual unwelded STL vertices) and `terrain.ply` (normals plus the hypsometric colours as per-vertex RGB, for MeshLab/CloudCompare/Blender). All three share the GLB's grid, frame (metres, +Y up, south at +Z) and `--step` decimation. On the 512² world at step 2 (66 049 vertices, 131 072 triangles): OBJ 11.9 MB in 0.11 s, STL 6.25 MB in 0.12 s, PLY 3.33 MB in 0.08 s (debug build); an external importer reports 0 flipped, degenerate or non-manifold faces for each.

![The PLY export rendered in an external viewer with its vertex colours](images/cli-mesh-ply.png)

**OpenUSD.** `terrain.usda` writes an ASCII USD stage (`metersPerUnit = 1`, `upAxis = "Y"`, `defaultPrim = "Terrain"`, a `Mesh` with points, triangles, vertex normals, `primvars:st` and hypsometric `primvars:displayColor`); `terrain.usdz` packages it with the system `usdzip` (Apple USD Tools on macOS 27, OpenUSD elsewhere — `E_DEPENDENCY_MISSING` names the install when it is absent). Both pass `usdchecker` ("Success!") on the 512² world at step 4 (16 641 vertices: 2.45 MB, 0.07 s for `.usda`, 0.14 s for `.usdz`). USDA is text — `terrain.usdc` writes the same layer in the binary crate format through the system `usdcat` (the 512² world at step 4: 734 KB against 2.56 MB of USDA, `usdchecker` "Success!", the file starts with `PXR-USDC`); for very large worlds export `.glb` or `.ply`, or let `usdcrush` compress the package.

**FBX — our own writer, no SDK.** `terrain.fbx` writes Kaydara FBX Binary 7.4 from scratch (`crates/jd-terrain/src/fbx.rs`, ~500 lines, no dependency): the grid as *quads* (`PolygonVertexIndex` with the negated last corner), per-vertex normals (`ByVertice`), UVs as `ByPolygonVertex`/`IndexToDirect` (the layout the FBX SDK and Blender write, and the only one some readers accept), one Phong material, and — unless `--no-texture` — the baked albedo embedded as a `Video`/`Texture` pair on `DiffuseColor`. `UnitScaleFactor = 100` declares the unit as 100 cm, so the mesh stays in metres; axes are +Y up like the other exporters. FBX has no public specification, so the file is verified by two independent clean-room readers rather than a validator:

```
$ jd --json export mesh --project Bio.jdproj --layer land land.fbx
{"op":"terrain.export_mesh","status":"ok","result":{"path":".../exports/land.fbx","format":"fbx","vertices":262144,"triangles":522242,"step":1,"bytes":25484444,...}}
```

| Reader | What it saw (512² world, step 1) |
|---|---|
| Blender 5.2 `import_scene.fbx` | 1 object `terrain`, 262 144 vertices, 261 121 polygons all quads, 5 110 × 5 110 m footprint, 1 033 m height range, UV layer `map1` in 0..1, material `terrain` with one image-texture node, embedded `terrain-albedo.png` 512² unpacked |
| Unity 6000.4.8f1 `ModelImporter` (Autodesk FBX SDK) — `scripts/unity-import-check.sh --fbx terrain.fbx` | 1 mesh `terrain`, 262 144 vertices, 522 242 triangles (the 261 121 quads triangulated), bounds 5 110 × 1 232.5 × 5 110 m with the minimum at y = 32.54 m (absolute heights kept), scale 1 in file units; report `terrain.fbx.jd-unity-import.json` |
| Unreal Engine 5.8.4 Interchange (FBX) — `scripts/unreal-import-check.sh --mesh terrain.fbx` | 1 StaticMesh `SM_terrain`, 16 116 vertices, 31 805 triangles, 1 section, 1 UV channel, bounds ±255 500 cm, albedo texture + material instance (headless, 33 s) |
| Maya 2027, FBX plugin 2020.3.9 (the Autodesk FBX SDK itself) — `scripts/maya-fbx-check.sh terrain.fbx` (headless `mayapy`) | 1 mesh `terrain`, 262 144 vertices, 261 121 faces (quads), 522 242 triangles, UV set `map1`, world bounds 5 110 × 1 232.5 × 5 110 m (Maya converts the metre file to its centimetres: 511 000 × 123 253 × 511 000), minimum at y = 32.54 m, up axis Y; 2.1 s; report `terrain.fbx.jd-maya-import.json` |
| Optima (independent Rust parser) | 262 144 vertices, 261 121 authored quads, 0 degenerate / flipped / non-manifold, bounding box ±2 555 m × 52..1 085 m, `hasUvs: true`, `textured: true`, PNG 512² |

![Textured FBX terrain rendered by Optima after reading our file](images/cli-fbx.png)

The unit test (`fbx::tests`) walks the written record tree with a tiny independent reader: every record's end offset lands exactly on the next record, the footer sits at a 16-byte boundary, and the first quad is `0, 1, 10, -(9+1)`. 0.33 s for the 25 MB file in a debug build. Not written: animation, skinning, cameras, multiple materials — this is the FBX surface a terrain tool needs.

**FBX in: the reader.** The same module reads binary FBX back (7.4 and 7.5 layouts, raw or zlib arrays, every `Geometry`/`Mesh` with its `Model` translation/rotation/scaling, `UnitScaleFactor` and up axis) and rasterises the mesh onto a height grid over its footprint, so a terrain sculpted in Blender or Maya comes home through `jd.input.heightmap@1`: copy the file into the project with `project.import_asset`, reference it by name, optionally pass `size_px` (default ≈ one cell per vertex), and the node resamples it onto the world like any other heightmap. Verified as a full round trip — Jenga Dunia → `land.fbx` → Blender 5.2 import → Blender's own FBX exporter (zlib arrays, `Lcl Scaling` 100, cm units) → our reader — diffed against the original layer in a graph (`land − fbx_in`):

```
$ jd op project.import_asset --project Bio.jdproj --params '{"path":"/abs/blender-out.fbx","name":"blender-out.fbx"}'
$ jd op graph.add_node --project Bio.jdproj --save --params '{"kind":"jd.input.heightmap@1","params":{"path":"blender-out.fbx","size_px":[512,512]}}'
# fbx_in = input.heightmap.out; fbx_diff = add(land, scale(fbx_in, -1))
land      min 51.978  max 1085.047  mean 567.398
fbx_in    min 51.978  max 1085.047  mean 567.398
fbx_diff  min -0.0    max 0.0       mean -0.0
```

Blender stores positions as 32-bit floats in centimetres, so boundary vertices jitter by ~0.2 mm; the rasteriser's coverage test has ~1 cm of slack for exactly that (a strict test left the north and south edge rows uncovered on the first run). A third-party FBX 7500 file written by another tool (a 23 MB zlib-compressed character from Optima's samples) parses in 0.37 s — nonsense as terrain, but it proves the 64-bit record layout and compressed arrays. ASCII FBX is refused with `E_FORMAT_UNSUPPORTED`. The reader is hardened for untrusted files: record nesting is capped at 64 levels, an array may declare at most 1 GiB and its zlib stream is read only up to the declared size, and a 256-case property test corrupts a valid file at random (flipped bytes, truncation, a spliced 2³¹-element array header) and requires a clean `Ok` or `Err` every time — never a panic or a runaway allocation.
 Worlds above ~1 M vertices are sampled every `step` pixels (`W_MESH_DECIMATED`); pass `--step 1` for the full grid.

### The look: materials, scatter and sun saved with the project

```
$ jd op project.set_look --project Hills.jdproj --save --params '{"materials":[{"mask":"snow","albedo":[0.93,0.95,0.98],"roughness":0.6}],"sun":{"azimuth_deg":200,"elevation_deg":30}}'
$ jd op project.info --project Hills.jdproj | jq .result.look
{ "materials": [ { "mask": "snow", "albedo": [0.93, 0.95, 0.98], "roughness": 0.6 } ], "scatter": null, "sun": { "azimuth_deg": 200, "elevation_deg": 30, "turbidity": 3, "clouds": 0, "fog": 0 } }
```

`project.set_look` keeps what the desktop shows on top of the layers — the material stack, the scatter settings and the viewport sun — in `scene.json` under `look`, journaled like every mutation; fields left out keep their value, and `project.open` / `project.info` return it. The desktop writes it on every change and reads it back on open; an agent can set the materials and sun the same way before `terrain.export_mesh`, `terrain.export_profile` or `sky.bake`.

### Placed shapes: primitives and stamps

```
$ jd op graph.add_node --project Hills.jdproj --save --params '{"kind":"jd.shape.primitive@1","params":{"shape":"crater","center_m":[1200,900],"size_m":[600,600],"height_range_m":[300,380],"op":"lerp","ratio":0.6,"floor":-0.5,"falloff_m":40}}'
$ jd op graph.add_node --project Hills.jdproj --save --params '{"kind":"jd.shape.stamp@1","params":{"path":"peak.png","center_m":[600,1500],"size_m":[800,800],"rotation_deg":35,"height_range_m":[0,250],"op":"max"}}'
# noise.out → primitive.in → stamp.in → height
```

World Creator's landscape, stamp and primitive layers as nodes you place by hand. `jd.shape.primitive@1` sets down a **cone**, **dome**, **plateau** (`ratio` = the flat share of the radius), **ramp** (rotate it for the direction) or **crater** (`ratio` = the rim's radius, `floor` = the floor as a share of the rim height, negative to dig below the base) at `center_m`, `size_m` and `rotation_deg`; its 0..1 shape is scaled to `height_range_m`, faded over `falloff_m` inside the edge, and combined with the terrain by `op`: **add**, **max** (rise out of the terrain), **min** (carve into it) or **lerp** (overwrite), at `opacity`. `jd.shape.stamp@1` does the same with a heightmap from the project's `assets/` (PNG 16-bit, EXR, TIFF, RAW — a photo's relief from `vision.depth`, a real summit from `geo.fetch_dem`, a sculpted FBX rasterised by `project.import_asset`): the file's own range is normalised to 0..1, so `height_range_m` says how tall it stands. Unit tests: a cone's centre rises by its full height and its half-radius by half, a crater's floor digs below the base and its rim stands above both, a ramp rotated 90° climbs east, a plateau's falloff softens its edge, a stamp's single peak is sampled bilinearly. Not modelled: 3-D model stamps (the FBX route rasterises to a heightmap first) and feathering across a stamp's own border values. **Scale from the camera height.** Metric heads are trained on rooms and streets and read open country ~10× too close; a photograph carries one number that fixes it — how high the camera was. `vision.depth {camera_height_m: 1.6}` (a standing photographer; a drone's altitude from `media.metadata`) fits the ground plane in the lower image (RANSAC over three-point planes, the plane must face up and hold a third of the candidates) and rescales the depth so the camera sits that high; the result's `ground` reports `[fitted_height_m, scale, inliers]`, and nothing changes when no floor is found (a cliff face, a lake). Unit test: a level camera 1.6 m over a plane read 10× too close fits 0.16 m and a factor of 10 within 3 %. On a real photograph it is no cure-all: on the vicuña photograph the near-field ground the fit uses sits at a different scale (~25 %) from the animals 15–25 m away, so a 1.76 m prior turns each model's error into one of the other sign (shoulders 0.61–0.69 m with MoGe-2, 1.01–1.09 m with DA3, against 0.75–0.96 m); it earns its keep when a model is far off, as in the synthetic test.

**Many copies of one shape.** `jd.shape.bomber@1` scatters `count` copies (up to 5 000; 12 by default, 80–240 m across and 10–40 m tall, so it evaluates as added from a menu) of a primitive `shape` — or of any field wired to its `stamp` input, its own range normalised — at seeded random spots, or on a jittered `grid` for even coverage (columns × as many rows as the count needs, over the whole world), each with its own diameter from `size_m`, height above the ground under it from `height_m` and a random rotation (`rotate`), faded over `falloff` of its radius and combined by `op` (`max` for dunes and hummocks that merge instead of piling up; `add` stacks them); the optional `mask` thins them where it is low — Gaea's Bomber, World Machine's scatter. Dune fields, boulder and crater fields, drumlins. Each copy changes only the cells under its own footprint, so thousands cost little more than their area. Unit test: 400 copies stay inside their size and height ranges and the world, the same seed gives the same placements, a west-half mask keeps them west (about half), and a 100-copy grid puts a quarter in each quarter of the world.

### Hydrology recipe: rivers, lakes and wetness

```
$ jd --json new Rivers.jdproj --extent 4096 --resolution 512
$ jd op graph.add_node --project Rivers.jdproj --save --params '{"kind":"jd.hydrology.rivers@1","params":{"threshold":0.6,"depth_m":25}}'
$ jd op graph.add_node --project Rivers.jdproj --save --params '{"kind":"jd.output.height@1","params":{"layer":"rivers"}}'
$ jd op graph.add_node --project Rivers.jdproj --save --params '{"kind":"jd.hydrology.wetness@1"}'
$ jd op graph.add_node --project Rivers.jdproj --save --params '{"kind":"jd.output.height@1","params":{"layer":"wetness"}}'
# connect noise.out → rivers.in, rivers.out → height.in, rivers.rivers → rivers-output.in,
# rivers.out → wetness.in, wetness.out → wetness-output.in (graph.connect with from_port / to_port)
$ jd --json op graph.evaluate --project Rivers.jdproj
{"op":"graph.evaluate","status":"ok","result":{"lod":0,"duration_ms":663,
  "nodes":[{"kind":"jd.noise.fbm@1","duration_ms":197,...},{"kind":"jd.hydrology.rivers@1","duration_ms":321,...},
           {"kind":"jd.hydrology.wetness@1","duration_ms":143,...}, ...],
  "layers":{"height":"…","rivers":"…","wetness":"…"}}}
$ jd op terrain.stats --project Rivers.jdproj --params '{"layer":"rivers"}'    # min 0, max 0.844, mean 0.002
# wetness `method` (d8 default / dinf / mfd) on the 128² default world: mean 0.224 / 0.226 / 0.249, 78–82 ms — mfd spreads the drainage area so the index reads as moisture, not channels
```

![Wetness index with D8 routing: thin bright channel streaks](images/cli-wetness-d8.png) ![Wetness index with MFD routing: a diffuse moisture field](images/cli-wetness-mfd.png)

**Spot checks.** `terrain.sample` says what lies under points on the ground — the height, the slope and every in-memory layer's value (or the `layers` you name), sampled bilinearly on the full-resolution fields with the viewport's mapping (the first and last samples on the world's edges); points are metres east and north, up to 4096 per call; a point within a metre of the world is clamped onto its edge, one further off is refused:

```
$ jd op terrain.sample --project Rivers.jdproj --params '{"points":[[640,1280]],"layers":["rivers","wetness"]}'
# {"samples":[{"at":[640,1280],"height_m":…,"slope_deg":…,"layers":{"rivers":…,"wetness":…}}]}
```

Studio's viewport readout is this op under the pointer. Unit test: a sample on a grid point returns that cell's height and the central-difference slope, half a cell east returns the mean of the two cells, the slope on the world's edge is one-sided over the cell it spans, a point a hair past the rim is clamped onto it, and points off the world or over the limit are refused.

```
$ jd op terrain.export_heightmap --project Rivers.jdproj --params '{"layer":"rivers","path":"rivers.png","format":"png16","range_m":[0,1]}'
```

![River masks from the same ridged-noise terrain: D8 (left) and D∞ (right); the circle marks a junction where D∞ splits flow between two downslope cells](images/cli-rivers-d8-vs-dinf.png)

Measured on this 512² world (debug build): the rivers node takes 329 ms with `d8`, 333 ms with `dinf` and 372 ms with `mfd`; the share of channel cells sitting on a perfectly straight two-neighbour run is 77 % (d8), 68 % (dinf) and 20 % (mfd), and the river mask covers 3 167 / 3 288 / 4 614 cells respectively. `d8` and `dinf` stay close — the fill step and the threshold dominate the drainage pattern — so switch to `dinf` when you see parallel 45° streaks on planar slopes; `mfd` gives the widest, most natural-looking valleys at the cost of sharper channel edges.

**Springs.** `jd.hydrology.rivers@1` takes `springs: [[u, v], …]` (layer metres: east from the west edge, north from the south edge) and `spring_area_m2` (default 1 km²): each point pours that much upstream area into the flow at its cell, so a river starts there whether or not the local catchment would make one — a karst resurgence, a river entering from beyond the world's edge, a culvert. The log-scaled accumulation is normalised by the total mass, so `threshold` keeps its meaning. Unit test: on a plane tilted east no row reaches the threshold; a 4 096-cell spring at one cell makes a river downstream of it and nothing upstream or on other rows; negative source areas are refused.

### Water: rivers, waterfalls, wetlands — and to engines

Grounding and defaults: `docs/research/research-log/2026-11-08-water-features.md`. `graph.add_simulation` wires each in one call (the desktop's buttons do the same):

```console
$ jd new Water.jdproj --extent 1024 --resolution 512
$ jd op graph.splice --project Water.jdproj --save --params '{"layer":"height","kind":"jd.filter.terrace@1","params":{"step_m":25,"softness":0.1}}'
$ jd op graph.add_simulation --project Water.jdproj --save --params '{"which":"rivers"}'    # publishes rivers, river_water
$ jd op graph.add_simulation --project Water.jdproj --save --params '{"which":"falls"}'     # falls, falls_water (fed the rivers mask)
$ jd op graph.add_simulation --project Water.jdproj --save --params '{"which":"wetland"}'   # wetland, marsh, swamp, wetland_water
$ jd op graph.evaluate --project Water.jdproj
$ jd op hydrology.waterfalls --project Water.jdproj --params '{}'
{"falls":[{"lip":[689.0,17.0,87.4],"base":[691.0,15.0,62.7],"drop_m":24.7,"run_m":2.8,"width_m":2.0,"area_km2":0.1,"pool_depth_m":8.1,"pool_radius_m":14.1,...}, ...]}
$ jd op water.export --project Water.jdproj --params '{"path":"water.glb"}'
{"path":"Water.jdproj/exports/water.glb","triangles":29578,"bytes":951788,"layers":["falls_water","river_water","wetland_water"],"falls":15}
$ jd op terrain.export_profile --project Water.jdproj --params '{"profile":"unity","dir":"unity","water":true,"masks":["rivers","falls","marsh","swamp"]}'
```

On this world the 25 m terraces give 15 falls with drops of 15–25 m (median 24.6 m), 2–20 m wide (most sit on one-cell streams; a fall is as wide as its river's water at the lip), each with its plunge pool (8.1 m deep, 14.1 m wide for a 24.7 m drop); `river_water` peaks at 3.0 m (the default `water_depth_m`), `wetland_water` at 2.0 m, and `falls_water` at 33 m — 39 cells where a pool lies in a closed hollow of the terraced ground, which holds water to its own rim (1 130 wet cells in all). What each node does:

- **`jd.hydrology.rivers@1` → `water`**: the water in the channels, depth ∝ Q^0.4 and width ∝ Q^0.5 downstream (Leopold & Maddock 1953) with discharge Q the upstream area, scaled so the largest river is `water_depth_m` (3) deep and `water_width_m` (40) wide; each cell takes its nearest cross-section's level and stays dry below that section's bed. `water_depth_m: 0` turns it off.
- **`jd.hydrology.waterfalls@1`** (`in`, optional `rivers` mask and river `water` → `out`, `falls`, `water`): a fall is a run of river steps at least `min_gradient` (1 = 45°) steep dropping at least `min_drop_m` (6.1 m); it is as wide as the river's water across the flow at its lip and its sheet is centred on that water (wire the rivers node's `water`, as + falls does — a lake layer would stretch it across the lake); its plunge pool is `pool_depth` (0.33) × drop deep and `pool_radius` (0.57) × drop wide (Scheingross & Lamb 2016 medians), dug only into the floor, holding water to its own rim. `hydrology.waterfalls` lists them in world metres.
- **`jd.hydrology.wetland@1`** (`in`, optional `wetness` → `wetland`, `marsh`, `swamp`, `water`): probability from HAND (height above the nearest drainage, waterlogged within `waterlogged_m` 5.3 m, Nobre et al. 2011) times flatness (`max_slope_deg` 5); marsh where it is at least `marsh_at` (0.75) with a `water_depth_m` (0.3 m) sheet, swamp around it, hollows up to 2 m.
- **Springs**: `springs` on the rivers node (above), placed by clicking in Studio's Rivers section.
- **`water.export`** (`path` .glb / .fbx / .json, `layer` the ground): every published `lakes` / `*_water` layer merged by the deeper water as a surface on the terrain (dry corners on the banks), plus each fall's two-sided sheet along its jet's arc, as one mesh in the terrain export frame; `.json` lists the layers, the falls and a probe point (the deepest water's surface). `terrain.export_profile { water: true }` adds `water.fbx` (Unity) / `water.glb` (Unreal) and `water.json`. Checked headlessly on this world: Unity 6000.4 places `water.fbx` (29 578 triangles) with the probe 0.0 m from the mesh, Unreal 5.8 imports `water.glb` (29 578 triangles, 0 m bound error), and the Blender bridge imports it with the probe on a vertex.
- **Flow maps**: `terrain.export_profile {water: true}` also writes `water_flow.png` beside the water mesh — the water's flow as a texture for a shader that scrolls a river's normals and foam along it (World Machine and Gaea export the same). Direction is downhill along the water surface; speed is Manning's, v = d^(2/3) · √S / n, with n = 0.040 (the normal value for a clean, winding natural stream in Chow 1959, *Open-Channel Hydraulics*; 0.033–0.045) and the surface slope S capped at 0.1 (cascades and the lip of a fall are not Manning's regime, and the falls have their own sheets), so a river runs fast where deep and steep and a lake lies still. Encoding (in `water.json` → `flow_map`): RGBA sampled with the water mesh's own UVs, its rows laid out for the mesh's format — south first beside the glTF (Unreal, Blender), north first beside Unity's FBX, whose image's first row is V = 1 (measured: south-first, the deepest water read dry); R, G = east, north velocity as 0.5 + 0.5 · v / `max_speed_mps`; B = depth / `max_depth_m`; A = 255 on water. It is data, not colour: the Unity importer brings it in linear and uncompressed, clamped; the Unreal check imports it linear as `TC_VectorDisplacementmap` (8 bits a channel) — both checked headless on a river project (512², `max_speed_mps` 12.3 where 2 m-deep water meets the 10 % cap); the Unity check reads the texel under the water vertex nearest the deepest point through the mesh's UVs and requires it wet and at full depth (it reads A 1, B 1). Unit test: a 1 m-deep channel falling 1 in 100 flows east at 2.5 m/s (R 255, G 128), a 2 m lake beside it lies still at full depth (128, 128, 255), dry ground is transparent.
- **Road meshes**: `terrain.export_profile {roads: true}` writes every placed `flatten` spline (`jd.terrain.spline@1`; a `cut` canal or `raise` dyke is not a road) as a road surface — a ribbon `width_m` wide draped 5 cm above the final terrain (five vertices across so it follows a crowned or banked corridor, a station every sample along the line, heights read as the engine landscape draws its cells — the higher of the two triangle splits, so the ribbon is never under the ground whichever diagonal the engine picks; bypassed splines are left out, a spline that cannot be meshed is skipped with a note, and a turn tighter than half the width is reported as folded triangles) — as `roads.fbx` (Unity) / `roads.glb` (Unreal) in the terrain frame, with `roads.json` (the lines, their widths and modes, the mesh's bounds and a probe point on the first road), World Machine's path mesh. UVs run across the road (0..1) and along it in road widths, so a road texture tiles square. Checked headless: Unity places it as the water, finds the probe on the ribbon (within 0.1 mm) and 6 mm from the terrain it built beneath (its 16-bit heights; bilinear heights sank 0.10 m there); Unreal's import maps its axes as the water's (error 0).
- **Cliff meshes with overhangs**: `terrain.export_profile {cliffs: {min_slope_deg: 60, overhang_m: 4}}` meshes every face at least that steep apart from the landscape (World Machine's cliff meshes; a Landscape or Terrain cannot lean past vertical). The faces are subdivided 4× per cell (2× or 1× past 2 M vertices) and pushed out downhill in a caprock bulge — nothing at the foot and the lip, full at 0.8 of the face's local height (its range within 8 cells), receding below it into an undercut — by at most `overhang_m` and half the face's height, growing over one cell from its ends. The heightmap written — and the one roads and navigation are laid on — becomes the base heightfield: under the pushed samples it drops to the face's foot, so the landscape stays inside the rock, and every cliff vertex sits at or above it. `cliffs.fbx` / `cliffs.glb` in the terrain frame and `cliffs.json` (bounds, samples lowered, subdivision, a probe). Unity gives it mesh colliders; in Unreal use complex collision as simple. Checked headless on a 513² world at 55°: Unity places 1.97 M triangles with the probe on the mesh and 0 of its vertices under the terrain (bilinear heights left 813 under before the triangle-split reading); Unreal maps its axes exactly. Unit test: a 40 m escarpment becomes a mesh pushed up to 4 m south with down-facing (undercut) faces, rows 31–33 lowered to the foot, no vertex under the base.
- **Stale files**: a profile export removes the optional files an earlier export into the same folder wrote and this one does not (`roads.*`, `cliffs.*`, `water.*`, `water_flow.png`, `caves.json`, `cave_<n>.*`, `nav.json`), since the importers place whatever they find. Unit test: on a slope rising 0.1 m per metre, every vertex of an 80 m road lies 5 cm above the ground, its edges 8 m apart, its normals up and leaning downhill, its UV ten widths long.

### Sea level and coastlines

```
$ jd op graph.add_node --project Coast.jdproj --save --params '{"kind":"jd.hydrology.sea_level@1","params":{"level_m":0,"shore_m":5}}'
$ jd op graph.add_node --project Coast.jdproj --save --params '{"kind":"jd.output.height@1","params":{"layer":"ocean"}}'
$ jd op graph.add_node --project Coast.jdproj --save --params '{"kind":"jd.output.height@1","params":{"layer":"depth"}}'
# noise.out → sea_level.in, sea_level.ocean → ocean-output.in, sea_level.depth → depth-output.in
$ jd --json op graph.evaluate --project Coast.jdproj
$ jd export heightmap --project Coast.jdproj --layer ocean ocean.png
```

![Noise terrain with the ocean mask in blue; a landlocked basin below sea level is marked in red and is not ocean](images/cli-sea-level.png)

`ocean` is 1 only where the terrain is below `level_m` **and** connected to the field border through such cells, so inland basins below sea level stay dry (fill them with `jd.hydrology.fill@1` or raise them instead); `shore_m` fades the mask to 0 over that many metres above the level for soft beaches, and `depth` is the water column in metres. On the 512² world above (noise −150..350 m, level 0 m): 24 836 cells lie below 0 m, 13 691 of them are ocean and 11 176 are landlocked; the node took 73 ms (debug build).


(512² world, debug build.) `jd.hydrology.rivers` fills depressions, routes flow (`method` `d8` by default; `dinf` — Tarboton's D∞, which splits flow between two downslope neighbours and removes D8's parallel-line streaks; `mfd` — Freeman's multiple flow direction, sharing flow among all lower neighbours by slope^1.1 for the most diffuse, hillslope-like pattern) and incises channels where accumulation is high; `wetness` is the topographic wetness index. Every output node publishes its own layer, so the desktop's layer picker shows **height**, **rivers** and **wetness** side by side, and each can be exported as a mask.

### Droplet (particle) erosion

```
$ jd op graph.add_node --project Drop.jdproj --save --params '{"kind":"jd.erosion.droplet@1","params":{"droplets":400000,"seed":1}}'
$ jd op graph.add_node --project Drop.jdproj --save --params '{"kind":"jd.output.height@1","params":{"layer":"delta"}}'
# noise.out → droplet.in, droplet.out → height output, droplet.delta → delta output
```

![Hillshade of a 512² fBm terrain before and after 400 000 droplets: gullied ridges and flat deposition plains](images/cli-droplet.png)

`jd.erosion.droplet@1` is the Lagrangian model from Beyer's 2015 thesis that most terrain tools ship: each seeded droplet starts with water and speed, follows the slope with `inertia`, carries sediment up to `capacity × slope × speed × water`, erodes the deficit through a `radius` brush, deposits the surplus (and fills pits it runs into), evaporates and dies — dropping what it carries where it stops, so the mass balance holds exactly (what left the surface is deposited elsewhere or reported as lost off the map). Heights are normalised to the field's range internally, so Beyer's default `capacity`/`erode`/`deposit` behave the same on any terrain. Aim for **1–2 droplets per cell** (default 200 000): fewer only lowers slopes diffusely. Results are deterministic per `seed`. On the 512² world above 400 000 droplets took 1.13 s (release); 1024² with 1.5 M droplets 4.6 s and 48 MB. Pair with `jd.erosion.thermal@1` to soften the gully walls.

### Terraces and curvature

```
$ jd op graph.add_node --project Tc.jdproj --save --params '{"kind":"jd.filter.terrace@1","params":{"step_m":40,"softness":0.25}}'
$ jd op graph.add_node --project Tc.jdproj --save --params '{"kind":"jd.analysis.curvature@1","params":{"radius_px":6,"scale":0.0015}}'
```

![Left: terraced hillshade with 40 m treads; right: curvature map, orange convex and blue concave](images/cli-terrace-curvature.png)

`jd.filter.terrace@1` keeps each tread flat and spends the last `softness` fraction of every step on a smoothstep riser (softness 0 = hard cliffs, 1 = untouched). `jd.analysis.curvature@1` is the Laplacian of height in 1/m over a `radius_px` stencil, mapped to −1..1 by `scale` — ridges and convex breaks positive, valleys and hollows negative; on raw fBm it reacts to every bump (as above), so for rock-exposure or sediment masks blur first or use a larger radius. Both run in tens of milliseconds at 512² (39 ms and 65 ms, debug).

### Fluvial erosion (stream power)

```
$ jd op graph.add_node --project Sp.jdproj --save --params '{"kind":"jd.erosion.stream_power@1","params":{"k":0.002,"m":0.5,"iterations":20,"method":"mfd"}}'
$ jd op graph.add_node --project Sp.jdproj --save --params '{"kind":"jd.output.height@1","params":{"layer":"incision"}}'
# noise.out → stream_power.in, stream_power.out → height output, stream_power.incision → incision output
```

![Incision map (orange) over the input terrain, and the eroded output, from a 512² fBm world](images/cli-stream-power.png)

`jd.erosion.stream_power@1` is the river-carving law from geomorphology: each step lowers a cell by `K · A^m · S` where `A` is its drainage area (from `method`: d8, dinf or mfd) and `S` the slope to its steepest neighbour, solved implicitly from the outlets upstream so it is unconditionally stable — a cell never drops below its receiver, however large `K` or the step count. `uplift_m` raises the whole field per step (outlets included) for steady-state landscapes. On this 512² world (10 m cells, `k` 0.002, 20 steps, MFD) the incision map peaks at 10.4 m (mean 0.5 m) along the drainage network; 2048² × 20 steps takes 4.0 s and 321 MB in a release build (each step re-sorts the field for the drainage area). Pair it with `jd.erosion.thermal@1` for hillslope diffusion.

### Biomes from rules

```
$ jd op graph.add_node --project Bio.jdproj --save --params '{"kind":"jd.analysis.slope@1"}'
$ jd op graph.add_node --project Bio.jdproj --save --params '{"kind":"jd.biome.classify@1","params":{"rules":[
    {"name":"rock","slope":[0.6,2.0]},
    {"name":"snow","height_m":[900,1e9]},
    {"name":"beach","height_m":[-1e9,5]},
    {"name":"grassland","height_m":[5,300]},
    {"name":"forest","height_m":[300,900]}]}}'
$ jd op graph.add_node --project Bio.jdproj --save --params '{"kind":"jd.mask.class@1","params":{"id":1}}'   # rock mask
# noise.out → slope.in; noise.out → classify.height; slope.out → classify.slope; classify.biome → mask.classes
```

![Biome map of a 512² world: grey rock on steep slopes, white snow above 900 m, light and dark green for grassland and forest](images/cli-biomes.png)

`jd.biome.classify@1` tries its rules in order on every cell — each rule is a set of half-open ranges on `height_m`, `slope` (the 0..1 steepness from `jd.analysis.slope@1`) and `wetness` (`jd.hydrology.wetness@1`); the first match gives the cell that rule's 1-based id, 0 means no rule matched, and a rule that mentions an input you have not connected never matches. With no rules the temperate default above is used. `jd.mask.class@1 {id}` turns one class into a 0/1 mask for materials, scatter or export.

**Scatter instances from a mask.** `terrain.scatter` places points over the world from any 0..1 layer used as a density: one jittered candidate per `spacing_m` cell, kept with probability equal to the mask value, heights sampled from `height` (default the `height` layer), written as `.csv` (`u,v,z,r` — easting, northing from the south edge, height, a per-point 0..1 random for scale/rotation) or `.json`. Deterministic by `seed`.

```
$ jd op graph.add_node --project Bio.jdproj --save --params '{"kind":"jd.output.height@1","params":{"layer":"forest"}}'   # mask.class(5).out → it
$ jd --json op terrain.scatter --project Bio.jdproj --params '{"mask":"forest","height":"land","spacing_m":40,"seed":1,"path":"trees.csv"}'
{"op":"terrain.scatter","status":"ok","result":{"path":".../exports/trees.csv","count":10966,"bytes":431943,"spacing_m":40.0}}
```

![Biome map with yellow tree points covering exactly the forest class](images/cli-scatter.png)

**Growth over the timeline.** Give `terrain.scatter` a `time` (0..1) — or `follow_time: true` to use the project's own timeline position — and the population grows: every candidate has a birth time spread across the timeline and matures over the following half, so nothing stands at t = 0, saplings appear as the time advances (`age` < 1 in every output, and the GLB / engine scales shrink with it), and the full-grown population is in place by t = 1 — VUE's dynamic EcoSystems as a scatter parameter. Positions never move: growth only filters and scales the same deterministic set (unit test: 256 candidates → 0–3 at t = 0, all 256 at t = 1 with young and mature mixed). In the desktop, tick **Grow with timeline** in the Scatter panel and the preview follows the slider — scrubbing regrows the forest in the viewport (`apps/desktop/e2e/timeline.spec.ts`); untick it and the population is always full-grown.

**Engine instance formats.** `engine` writes `path` in the engine's own conventions — the same axes and row order as `terrain.export_profile`, so instances land on the imported terrain:

```
$ jd --json op terrain.scatter --project Acceptance.jdproj --params '{"mask":"mask_forest","height":"height","spacing_m":40,"seed":1,"path":"trees_unreal.csv","engine":"unreal"}'
Name,X,Y,Z,Yaw,Scale                      # DataTable CSV in centimetres: X east, Y south (Landscape row 0 is north), Z up (absolute, like the heightmap)
inst_0,230301.0,510289.7,73335.4,153.76,0.971
$ jd --json op terrain.scatter --project Acceptance.jdproj --params '{"mask":"mask_forest","height":"height","spacing_m":40,"seed":1,"path":"trees_unity.json","engine":"unity"}'
{"engine":"unity","units":"m","frame":"Terrain local: x east, y up, z north; nx/nz = position / extent for TreeInstance","count":1207,
 "instances":[{"x":2303.01,"y":733.35,"z":17.10,"nx":0.4498,"nz":0.0033,"yaw_deg":153.76,"scale":0.971}, …]}
```

`yaw_deg` = r × 360 and `scale` = 0.8 + 0.4 r turn each point's deterministic `r` into rotation and size variation; the importer side (a DataTable + Blueprint spawn loop in Unreal, `TerrainData.treeInstances` from `nx`/`nz` in Unity) is documented, not automated — no engine runner exists here.

**Layers that exclude each other.** A second scatter can keep clear of an earlier one — VUE's EcoSystem layers, where trees never grow through the rocks placed before them. `avoid` names the earlier layer's `.csv` and a radius; every candidate within it is dropped (hash-grid test, so thousands of rocks cost nothing):

```
$ jd --json op terrain.scatter --project Acceptance.jdproj --params '{"mask":"mask_rock","height":"height","spacing_m":60,"seed":3,"path":"rocks.csv"}'
{"status":"ok","result":{"count":5907,…}}
$ jd --json op terrain.scatter --project Acceptance.jdproj --params '{"mask":"mask_forest","height":"height","spacing_m":30,"seed":1,"path":"trees.csv","avoid":{"csv":"rocks.csv","radius_m":25}}'
{"status":"ok","result":{"count":1523,"excluded":624,…}}
trees without avoid: 2147, nearest rock 1.4 m   ·   with avoid: 1523 (624 dropped), nearest rock 25.0 m
```

**Instances as a GLB.** Give `terrain.scatter` a `.glb` path and it writes one 1 m proxy pyramid instanced with `EXT_mesh_gpu_instancing`: per instance a translation in the terrain-mesh frame (metres, +Y up, world-centred — drop it next to `jd export mesh` output and the points sit on the surface), a yaw from `r` and a 0.75..1.25 uniform scale. Engines and DCCs that read the extension (Blender, three.js, glTFast) swap the proxy for the real asset and keep the transforms.

```
$ jd --json op terrain.scatter --project Bio.jdproj --params '{"mask":"forest","height":"land","spacing_m":40,"seed":1,"path":"trees.glb"}'
{"op":"terrain.scatter","status":"ok","result":{"path":".../exports/trees.glb","count":10966,"bytes":440156,"spacing_m":40.0}}
```

![Blender render: green proxy pyramids over the forest band of the textured terrain mesh, scaled up twelve times for visibility](images/cli-scatter-glb.png)

Verified by importing `trees.glb` and `land.glb` into Blender 5.2 headless: 10 966 instance objects sharing one mesh datablock, 393 distinct yaws, scales 0.75–1.25, heights 293–907 m (the forest rule is 300–900 m sampled at jittered points), and a vertical ray from above 20 of 21 sampled instances hits the terrain within 0.55 m of the instance base (the picture scales the proxies ×12 in Blender; 1 m pyramids are sub-pixel on a 5 km world). The Khronos validator reports 0 errors / 0 warnings on the container and accessors but cannot validate the extension itself (`UNSUPPORTED_EXTENSION` info).

On the 5 120 m world above the 40 m grid has 128² = 16 384 candidates and the forest mask covers 66.8 % of the area — 10 966 points, i.e. the expected share, in 30 ms including the file write. A spacing finer than the layer's sample spacing is refused (`spacing_m … must be ≥ the sample spacing (10 m)`). On the 512² world shown (heights −50..1200 m): rock 21.6 %, snow 4.4 %, grassland 7.2 %, forest 66.8 %; classify took 61 ms (debug). In the desktop the rules are a table in the inspector (add a row, type `min,max` ranges; see the desktop guide).

### Wind: dunes from a sand sheet

```
$ jd new Dunes.jdproj --extent 2560 --resolution 256
$ jd op graph.set_param --project Dunes.jdproj --save --params '{"id":"<noise>","key":"height_range_m","value":[100,106]}'
$ jd op graph.add_node --project Dunes.jdproj --save --params '{"kind":"jd.erosion.aeolian@1","params":{"iterations":200,"wind_azimuth_deg":270,"seed":3}}'
# noise.out → aeolian.in; aeolian.out → height output (and noise.out → a second output `sheet` to compare)
sheet   min 100.587  max 105.473  mean 102.9949
height  min  74.124  max 119.114  mean 102.9949      ← same mean to four decimals: every slab is moved, none made or lost
aeolian node 14.5 s for 256² × 200 steps (debug build; 10 m cells, default 2.5 m slabs and 40 m hops)
```

![Blender render: left the gently rolling sand sheet, right the same field after 200 wind steps with transverse dune ridges and slip faces](images/cli-dunes.png)

`jd.erosion.aeolian@1` is Werner's slab model (1995), the cellular automaton behind dune simulation: every step visits each cell in a seeded shuffle; a cell that holds sand and is not in a *wind shadow* (a lee slope steeper than `shadow_deg` seen along the wind) loses a slab of `slab_m`, which hops `hop_m` downwind and sticks with probability `deposit_on_sand` on sand, `deposit_on_bare` on bare ground, always in a shadow; after every move the angle of repose (`repose_deg`, 34° for dry sand) is enforced around the changed cell — down from it and down onto it from an uphill neighbour — which is where the slip faces come from. It is a *lattice* model: a slab has to be comparable to `cell × tan(shadow_deg)` for shadows to form at all (0.3 m slabs on 10 m cells only roughened the sheet into hummocks in the first run), so the defaults follow the sample spacing — slab = cell / 4, hop = 4 cells — and the unit test checks that the along-wind roughness ends up more than twice the across-wind roughness, i.e. ridges transverse to the wind. The optional `sand` input (0..1) scales erodibility and marks what counts as sand, so a mask from `jd.biome.classify@1` keeps rock in place. The field wraps around at its edges so the mass balance is exact (above: identical means). The result depends only on `seed`. One wind direction and one grain size for now; bimodal winds (seif dunes) and vegetation anchoring belong to the weather timeline.

**Two winds, and vegetation.** A second wind (`wind2_azimuth_deg`, blowing `wind2_share` of the steps in a seeded sequence) turns the transverse ridges into the dune forms of a bimodal regime; a `vegetation` mask (0..1) on the node's third input holds the sand — a covered cell gives up slabs only in proportion to its bare fraction and catches every slab that lands on it:

```
$ jd op graph.set_param --project Dunes.jdproj --save --params '{"id":"<aeolian>","key":"wind2_azimuth_deg","value":0}'      # + wind2_share 0.5 (default)
# a 0..1 fBm field (seed 9, 600 m features) → aeolian.vegetation for the third run
westerly only          hash 12911047…  min −75.2  max  92.3  mean 19.96 m    transverse ridges across the wind
westerly + northerly   hash c76db614…  min −91.3  max 100.4  mean 19.96 m    a reticulate network of ridges in both orientations
westerly + vegetation  hash 69f62284…  min −80.7  max 151.8  mean 19.96 m    sand piles against the cover: anchored mounds, nothing lost
256² × 300 steps: 24–25 s each (debug build); every run keeps the mean to the centimetre
```

![Westerly only: north–south transverse ridges](images/cli-wind-270.png) ![Westerly and northerly, half the steps each: a reticulate network of ridges in two orientations](images/cli-dunes-bimodal.png) ![Westerly with a vegetation field: bright anchored mounds where cover holds the sand](images/cli-dunes-vegetated.png)

### Coastal erosion

```
$ jd new Coast.jdproj --extent 2560 --resolution 256        # noise −60..240 m, sea at 60 m → 28 % ocean
$ jd op graph.add_node --project Coast.jdproj --save --params '{"kind":"jd.erosion.coastal@1","params":{"level_m":60,"band_m":8,"iterations":120,"rate_m":0.4}}'
# noise.out → coastal.in; coastal.out → height; coastal.shore → a `shore` output
before  min -30.3  max 213.64  mean 90.4077
height  min -30.3  max 213.64  mean 90.4077          ← identical mean: eroded 8 457.4 m·cells, deposited 8 457.3
2 534 cells cut (deepest 8.2 m) · 3 799 cells filled (highest 9.9 m) · 1 742 land cells became sea, 243 sea cells became land
coastal node 3.6 s for 256² × 120 steps (debug build)
```

![Blender render with a translucent sea at 60 m: left the raw coast with ragged headlands and islets, right the same after 120 wave steps with headlands cut back and bays filled](images/cli-coast.png)

`jd.erosion.coastal@1` re-floods the ocean from the field border every step (the same rule as `jd.hydrology.sea_level@1`, so inland basins are not coasts), then every land cell within `band_m` above `level_m` that touches the sea loses `rate_m × exposure` (exposure = share of its eight neighbours that are ocean) down to one step below the level, and that material is shared among those ocean neighbours. A cut cell floods on the next step and exposes the one behind it — cliff retreat with a wave-cut platform just under the surface — while the deposits build beaches that can rise above the level and become land again. The `shore` output is the wave work per cell normalised to the busiest one, a ready mask for beach and cliff materials. Fetch and longshore drift came later (`drift`, below), as did the sea-level node's `exposure` and the coast-wide budget.

```
$ jd op graph.set_param --project Coast.jdproj --save --params '{"id":"<coastal>","key":"budget_m3","value":20000000}'
jd.erosion.coastal@1  771 ms (256², 50 m cells; 1 360 ms for the full 40 steps)
net cut after re-deposition   no budget: 17.9 million m³ over 40 steps     budget 20 million m³ gross: 12.7 million m³, the run ends early
```

![Four panels: the height change over 40 coastal steps without and with a budget, and the shore work mask for both — the same coasts, less of each](images/cli-budget.png)

`budget_m3` is the coast-wide budget: the gross volume the waves may cut from the shore over the whole run (cell area × metres cut, summed step by step, before any of it is laid back down). The step that would exceed it is scaled to the remainder — its share of the `shore` work too — and the run ends there, so a short, violent storm season and a long gentle one can be told apart by their budgets rather than by juggling `iterations` and `rate_m`. Unit test: a budget of half the free run's volume moves exactly half, keeps the mass, and a budget of 0 moves nothing. The net change after re-deposition is smaller than the budget (the figure's 12.7 million against 20), because material cut from one step's cliff is laid down and may be cut again.

**Fetch and longshore drift.** `drift` (0..1, default 0 = the isotropic model above) brings the wind in: shores facing it erode up to (1 + drift)× harder than sheltered ones, and the material a wave takes off a cell is laid on the sea floor downwind first, so spits and bars grow along the coast. The direction is the node's `wind_azimuth_deg` or, unset, the world's shared wind:

```
$ jd op graph.set_param --project Coast.jdproj --save --params '{"id":"<coastal>","key":"drift","value":0.8}'
isotropic (drift 0)       height hash 449ff892…  mean 90.4077 m   shore-work mask mean 0.0263
westerly, drift 0.8       height hash a7704f48…  mean 90.4077 m   shore-work mask mean 0.0199    (work concentrates on the west-facing shores)
northerly (world wind)    height hash fa35294d…  mean 90.4077 m   shore-work mask mean 0.0207
256² × 120 steps: 3.7 s each (debug build); the mean never moves — drift only redistributes
```

Unit test: on a straight north–south coast under a northerly the deposits' centroid moves south of the isotropic mid-row, and on an island under a westerly the west shore is cut more than the east. Not modelled: refraction around headlands and a sediment budget along the whole coast (the drift is local to each cell's eight neighbours — ponytail).

### Weather: one wind for the world

```
$ jd --json op project.set_settings --project Dunes.jdproj --save --params '{"wind":{"azimuth_deg":90,"speed_mps":8}}'
{"status":"ok","result":{"world":{"…","wind":{"azimuth_deg":90.0,"speed_mps":8.0}},…}}
$ jd --json op graph.evaluate --project Dunes.jdproj          # every wind-driven node without its own wind re-evaluates
westerly (270°)  height hash 12911047…  min −75.2  max 92.3  mean 19.96 m
easterly (90°)   height hash 59af5df8…  min −71.6  max 91.8  mean 19.96 m    (25 s each: 300 aeolian steps at 256²)
```

![Dune field after 300 aeolian steps under the default westerly: north–south ridges across the wind](images/cli-wind-270.png) ![The same plain with the world wind turned to an easterly: ridges still across the wind, but a different field — the slabs hopped the other way](images/cli-wind-90.png)

The world carries one **wind** (`project.json` → `world.wind`, default a westerly at 8 m/s): dunes (`jd.erosion.aeolian@1`), yardangs (`jd.erosion.yardang@1`), snow scour (`jd.climate.snow@1`) and the wind sea (`jd.hydrology.sea_level@1`, azimuth and speed) read it whenever they leave their own `wind_*` parameters unset, so one journaled `project.set_settings` turns the whole weather of a world. A node that sets its own wind keeps it — a local sea breeze under a continental westerly. The node hash covers the world settings, so a wind change re-evaluates exactly the nodes that depend on it; in the desktop the Settings panel's **Wind from (°)** / **Wind (m/s)** fields edit the same value, and the viewport's waves follow it.

### Waves: wind speed and fetch

```
$ jd op ocean.waves --params '{"wind_speed_mps":20}'                  # a gale with unlimited fetch
significant_height_m 9.84   peak_period_s 15.6   wavelength_m 380.0   breaking_depth_m 12.6   fully_developed true
$ jd op ocean.waves --params '{"wind_speed_mps":20,"fetch_km":100}'   # the same wind 100 km from the weather shore
significant_height_m 3.23   peak_period_s 7.85   wavelength_m 96.3    breaking_depth_m 4.1    fully_developed false
$ jd op ocean.waves --params '{"wind_speed_mps":3}'                   # a breeze
significant_height_m 0.22   peak_period_s 2.34   wavelength_m 8.6     breaking_depth_m 0.3    fully_developed true
```

`ocean.waves` is the wind sea of the forecasting curves: JONSWAP fetch-limited growth (Hasselmann et al. 1973, in its U10 form — Hs = 1.6·10⁻³ √χ U²/g, Tp = 0.2857 χ^⅓ U/g with χ = gF/U²) capped at the fully developed Pierson–Moskowitz sea (Hs ≈ 0.0246 U², Tp ≈ 0.78 U), the wavelength from deep-water dispersion L = g Tp²/2π, and the depth at which such waves break (H/d = 0.78). The result also lists three Gerstner components — 0.4, 0.2 and 0.1 Hs at L, L/2.2 and L/5, spread 0°, +25° and −35° about the downwind direction, each with its phase speed — which is exactly what the desktop viewport animates. The sea-level node carries the same `wind_speed_mps`, `fetch_km` (omit for a fully developed sea) and `wind_azimuth_deg` parameters, validated at evaluation like any other; a negative wind or a zero fetch is `E_INPUT_INVALID`. Not modelled: swell from elsewhere, refraction and shadowing by the coast, wave-height bakes.

### Seabed: what lies under the water

```
$ jd op graph.add_node --project Coast.jdproj --save --params '{"kind":"jd.biome.seabed@1","params":{"level_m":60,"sand_max_depth_m":25,"mud_min_depth_m":50,"rock_slope_deg":30}}'
# coastal.out → seabed.in; coastal.shore → seabed.shore; seabed.seabed → an output, then jd.mask.class@1 {id: 1..4} for sand / rock / mud / reef masks
seabed node 262 ms (256²)
share of the classified floor (60 m sea, 28 % of the world):  sand 50.6 %  rock 38.7 %  mud 10.8 %  reef 0 %
at rock_slope_deg 20 the same floor reads                    sand 27.6 %  rock 66.9 %  mud 5.6 %
```

`jd.biome.seabed@1` classifies every ocean cell (below `level_m` and connected to the border, like the sea-level node) by depth and slope with the rules coastal geomorphology gives: submarine slopes steeper than `rock_slope_deg` hold no sediment and read **rock** (2); the floor deeper than `mud_min_depth_m` is still enough for fines to settle, **mud** (3); the shelf above the wave base `sand_max_depth_m` is wave-sorted **sand** (1); and a gentle shelf inside `reef_depth_m` that is more than `river_reach_m` from any cell of the optional `rivers` or `shore` masks becomes **reef** (4) — reefs need clear, sediment-free water, so on the steep coastal world above, whose shallow shelves are all within reach of wave-worked cliffs, no reef forms. Land is 0. The class map works with `jd.mask.class@1` exactly like the land biomes, so each bed gets its own material, scatter (kelp, boulders) and colour overlay. No sediment transport or currents yet.

### Materials: layers blended by masks

```
$ jd --json op terrain.textures --project Acceptance.jdproj --params '{"max_px":512,"materials":[
    {"mask":"mask_forest",    "albedo":[0.13,0.30,0.12], "roughness":0.95},
    {"mask":"mask_grassland", "albedo":[0.42,0.52,0.20], "roughness":0.9},
    {"mask":"mask_rock",      "albedo":[0.45,0.43,0.40], "roughness":0.7},
    {"mask":"snow",           "albedo":[0.95,0.96,0.98], "roughness":0.45}]}'
{"status":"ok","result":{"width":512,"height":512,"albedo_png_base64":"…","normal_png_base64":"…","roughness_png_base64":"…"}}
$ jd --json op terrain.export_mesh --project Acceptance.jdproj --params '{"path":"terrain_materials.glb","texture":true,"materials":[…same stack…]}'
{"status":"ok","result":{"triangles":522242,"bytes":20034364,…}}     # Khronos validator: 0 errors, 0 warnings
```

![Blender render of the acceptance world with the four-layer material stack: grey rock over most of this steep world, dark forest and lighter grassland in the hollows and on the gentler ground, white snow along the summits](images/cli-materials.png)

`materials` is the material graph's layer stack as data: each layer is a colour and a roughness weighted by a 0..1 mask layer — a biome class mask from `jd.mask.class@1`, the snow cover, a wetness index, a painted mask, or no mask for "everywhere" — and the layers apply in order over the hypsometric base, lerping albedo and roughness by the mask at every texel. The same stack goes into `terrain.export_mesh`, so the GLB's albedo and roughness textures carry it (every LOD of a chain too; FBX keeps the base ramp). The desktop's Materials panel edits the same stack and re-bakes the viewport as you type.

**Masks from nodes.** Any 0..1 layer works, so the graph's analysis and math nodes are the mask builders — no classify node needed:

```
$ jd op graph.add_node --project Acceptance.jdproj --save --params '{"kind":"jd.analysis.slope@1","params":{"max_deg":45}}'           # terrain → slope.in; slope.out → `steep`
$ jd op graph.add_node --project Acceptance.jdproj --save --params '{"kind":"jd.math.remap@1","params":{"from":[700,1000],"to":[0,1],"clamp":true}}'   # terrain → remap.in; remap.out → `high`
steep  min 0.00 max 1.00 mean 0.958      (slope / 45°, clamped — this world is steep nearly everywhere)
high   min 0.00 max 1.00 mean 0.239      (an altitude band: 0 below 700 m, 1 above 1 000 m)
$ jd --json op terrain.textures --project Acceptance.jdproj --params '{"materials":[{"mask":"steep","albedo":[0.45,0.43,0.40],"roughness":0.7},{"mask":"high","albedo":[0.95,0.96,0.98],"roughness":0.45}]}'
```

Curvature (`jd.analysis.curvature@1`), wetness, a painted mask or a product of several (`jd.math.multiply@1`) slot in the same way; the stack is the blend, the graph is where the masks come from.

**Ambient occlusion.** The roughness map follows glTF's ORM packing: **R** is ambient occlusion (1 − sky occlusion within 16 cells of the source field, so gorge floors and crater bowls darken), **G** roughness, **B** metallic (0). The GLB points both `occlusionTexture` and `metallicRoughnessTexture` at it, and every engine profile writes the same map as `ao.png` (8-bit). Unit test: a 60 m bowl's floor is darker than its rim, an open plain is ≥ 250, metallic stays 0.

**Emission.** A layer may carry `emissive` (linear RGB 0..1): `terrain.textures` then returns `emissive_png_base64`, an emissive map blended by the same masks and order as the albedo, `terrain.export_mesh` writes it into the GLB as `emissiveTexture` with `emissiveFactor` 1, and the engine profiles list it per layer in `materials.json` (the Landscape material or terrain shader has to take it; the manifest says so). The desktop's lava simulation layer uses it on the `heat` mask so the molten part glows in the viewport and in the export. Unit test: a layer emitting on the west half bakes a map that is its colour there and black in the east, and the GLB carries a fourth image named `terrain-emissive`.

### Water textures for engines

```
$ jd op ocean.bake --project World.jdproj --params '{"level_m":250,"visibility_m":4,"wind_speed_mps":20,"wave_px":256}'
dir exports/water   files water_depth.png water_colour.png water_foam.png wave_normal.png wave_displacement.png
px 128×128 (the world's resolution, capped by max_px)   max_depth_m 195.39   wave_tile_m 320 (a quarter of the world)   wave_px 256
waves: Hs 9.84 m  Tp 15.6 s  L 380 m  breaking 12.6 m
tile components (snapped to the 320 m tile): 320.0 m @ 90°, 143.1 m @ 116.6°, 88.8 m @ 56.3°   (spectrum: 380 / 172.7 / 76 m @ 90 / 115 / 55°)
displacement_scale_m 4.96 for a 12 m/s sea (Hs 3.54 m): the largest offset any pixel of wave_displacement.png reaches
```

![Wave displacement tile: the three snapped Gerstner components summed at t = 0, east / up / north offsets around mid-grey, periodic on the tile](images/cli-wave-displacement.png)

![Water colour map: the murky 4 m water is all tint, land is the sand colour at zero depth](images/cli-water-colour.png) ![Foam map: a thin white band along every shore and the surf zone](images/cli-water-foam.png) ![Tileable wave normal map: smooth diagonal bands from the three Gerstner components](images/cli-wave-normal.png)

`ocean.bake` writes what the desktop viewport draws as five PNGs an engine's water material can use, row 0 = south like every other bake: **depth** (16-bit grey, `depth / max_depth_m`; 0 on land and at the waterline), **colour** (sRGB, the bottom seen through the water by the same Beer–Lambert rule as the viewport — the tint takes over as the water gets deep or murky), **foam** (8-bit grey: the shoreline band, widened to the surf zone where the wind sea breaks, depth < Hs / 0.78) and a **wave normal** tile (tangent space +X east / +Y north / +Z up) that repeats seamlessly: each Gerstner component is snapped to the nearest wave vector that fits a whole number of times into `wave_tile_m`, and the result lists the snapped wavelengths and directions beside the spectrum's. The parameters mirror the sea-level node (`level_m`, `visibility_m`, `tint`, `wind_speed_mps`, `fetch_km`, `wind_azimuth_deg`); the desktop's **Export water maps** button passes the node's values. Not baked: displacement (use the components to drive your own vertex animation), refraction, caustics. **Displacement** (`wave_displacement.png`, 16-bit RGB, tileable) is the Gerstner sea at t = 0 — R east, G up, B north, each `v / displacement_scale_m · 0.5 + 0.5` with the viewport's steepness Qᵢ = 0.5 / (kᵢ Aᵢ N) — for engines that vertex-displace a still frame; animate instead from `tile_components` (phase advances by k · speed_mps · t). **Shore wash:** pass `"shore": "<layer>"` — the coastal node's `shore` output published as a layer — and its 0..1 value is added to the foam on water cells and along the wave-cut band, so exposed, eroding shores wash white while sheltered ones keep only the thin depth band (acceptance world, 512²: foam pixels 218 → 516 with the shore layer).

### Bathymetry: sediment fills the floor

```
$ jd op graph.add_node --project Coast.jdproj --save --params '{"kind":"jd.ocean.bathymetry@1","params":{"level_m":250,"smooth_m":200,"max_fill_m":20}}'
# rivers.out → bathymetry.in; seabed.seabed → bathymetry.seabed; bathymetry.out → an output
bathymetry node 56 ms (128², default world, 250 m sea)
before  min 42.548  max 412.711  mean 229.370
after   min 42.548  max 412.711  mean 230.109      (+0.74 m averaged over the world: ~10 m of sediment on the 7 % of cells that are sand or mud)
```

`jd.ocean.bathymetry@1` takes the terrain and a `seabed` class map and raises every **sand** (1) or **mud** (3) cell towards the local mean height over `smooth_m` (a summed-area box filter, O(N)), never lowering a cell, never by more than `max_fill_m`, and never above `level_m` — sediment settles into hollows and levels the shelf, it does not build above the water. Rock (2), reef (4) and land keep the shape erosion gave them, so the chain coastal → seabed → bathymetry turns a noisy flooded landscape into a floor with smooth sediment plains between rock outcrops. `strength` (0..1) scales the fill.

```
$ jd op graph.connect --project Coast.jdproj --save --params '{"from":"<coastal>","from_port":"shore","to":"<bathymetry>","to_port":"supply"}'
bathymetry node 47 ms (256², 50 m cells, reach_m 1500)
fill (out − in)   no supply: max 20  mean 3.156 m        with supply: max 18.7  mean 2.148 m
```

![Four panels: the flooded height field, the coastal shore mask, the sediment laid down without a supply (blobs of full fill wherever the floor is sand or mud) and with the shore as supply (full beside the shores, fading a reach or more away)](images/cli-bathymetry-supply.png)

Wire a `supply` mask — the coastal node's `shore` (every cell the waves worked), a river mask, or their sum through `jd.math.add@1` — and the sediment has to come from somewhere: the fill at a cell is scaled by e^(−distance / `reach_m`), the distance measured through water (8-neighbour Dijkstra over the non-land cells) from the nearest supply cell, so hollows beside a worked shore still fill completely and a basin a few reaches out stays bare (unit test: one reach out the fill is e⁻¹ of the free fill, five reaches out nothing arrives; a wired mask with no source is an error, not a silent no-op, and a river channel on land carries the distance to its mouth). `budget_m3` caps the volume laid down over the whole world — when the infill would exceed it, every cell's fill is scaled back by the same factor (unit test: half the free volume gives half the lift everywhere). Not modelled: sorting by grain size (the seabed classifier already separates sand from mud by depth) and down-slope creep.

### Roads, paths and canals: the spline node

```
$ jd op graph.add_node --project Road.jdproj --save --params '{"kind":"jd.terrain.spline@1","params":{"points":[[150,200],[800,600],[1300,700],[1900,1800]],"width_m":14,"falloff_m":12,"smooth_m":200}}'
# noise.out → spline.in; spline.out → height output; spline.mask → a `road` output
spline node 462 ms (256², a 2.3 km polyline)      corridor mask 1.57 % of the world (width 14 m + 12 m shoulders)
mean slope inside the corridor (slope node × mask): 26.3° → 22.1° — what remains is the road's own grade along a 300 m-relief hillside, smoothed over 200 m; the crosswise bumps are gone
```

![Blender render of the hilly world with a road wound across it: a flat, smooth band following the terrain's grade with soft shoulders](images/cli-road.png)

`jd.terrain.spline@1` reshapes the corridor around a polyline (`points` in layer metres, east and north from the south-west corner): the line is sampled every half cell, its grade is the terrain height at those samples box-smoothed over `smooth_m`, and every cell within `width_m / 2` takes that grade — `flatten` for a road bed or path, `cut` sinks it `profile_m` for a canal or river bed, `raise` lifts it for an embankment or dyke — with a smoothstep shoulder of `falloff_m` outside. The `mask` output (1 in the corridor, fading across the shoulder) drives materials and scatter, so a road gets its surface and the verges their grass from the same node. One node is one spline; several roads are several nodes. Not modelled: curves between points (the polyline is straight between them — add points), banking, bridges where the grade would float.

### Rocks: a seeded boulder generator

```
$ jd op terrain.rocks --project Road.jdproj --params '{"count":4,"detail":3,"seed":3}'
exports/rocks/rock_0.glb … rock_3.glb   1 280 triangles each (icosphere, 3 subdivisions)   sizes 2.7 × 1.2 × 2.6 m, 2.5 × 1.6 × 1.8 m, 2.6 × 1.2 × 2.0 m, 1.8 × 1.4 × 2.3 m
glTF validator: 0 errors, 0 warnings
$ jd op terrain.scatter --project Road.jdproj --params '{"mask":"road","height":"height","path":"rocks_on_road.glb","rock":{"radius_m":0.8,"detail":2,"seed":3},"spacing_m":16,"jitter":1,"seed":2}'
267 instances of one 320-triangle rock (EXT_mesh_gpu_instancing, 39 KB)   Blender imports 267 objects sharing 1 mesh
```

![Blender render of one generated rock: a faceted, flat-shaded boulder with a flat base](images/cli-rock.png)

`terrain.rocks` writes seeded boulders as meshes: an icosphere (`detail` subdivisions → 20 · 4ⁿ facets) squashed by a seeded anisotropic factor, every vertex pushed along its normal by three octaves of seeded value noise scaled by `roughness`, the bottom `flatten` share cut flat so the rock rests on y = 0, and three vertices per facet so it shades flat. Seeds `seed`, `seed + 1`, … give `count` different rocks; the same seed is always the same rock. The scatter op takes the same settings under `rock`: with it, the instanced `.glb` carries a rock (normals included, a stone-grey material) instead of the 1 m cone proxy, so a mask of stony ground scatters real boulders. VUE's random rock generator (`docs/research/vue-features.md`). Not modelled: strata lines, smooth river cobbles, several rock variants in one instanced file.

### Scatter your own model

```
$ jd op project.import_asset --project Hills.jdproj --save --params '{"path":"/models/pine.fbx"}'
$ jd op terrain.scatter --project Hills.jdproj --params '{"mask":"mask_forest","spacing_m":12,"path":"pines.glb","model":"pine.fbx"}'
count 3 412   (pines.glb: your mesh once, instanced with EXT_mesh_gpu_instancing)
```

`terrain.scatter {model}` instances a binary FBX mesh from the project's `assets/` (metres, +Y up — a tree, a boulder, a hut) instead of the cone proxy or the generated rock: the GLB carries your mesh once and every instance as a translation, rotation and scale, which Unity, Blender and glTF viewers read directly (Unreal's importer expands them to geometry; use the CSV / DataTable route there). The engine CSV / JSON routes are unchanged — they carry points, and the engine picks the asset. Unit test: a terrain exported as FBX reads back as an instanceable mesh with one unit normal per vertex. Not modelled: materials and textures of the model (geometry only), glTF or OBJ models (convert to FBX, or import through Blender).

**Levels of detail, in the engines.** Name the model's meshes `…_LOD0`, `…_LOD1`, … (the convention Unity, Unreal and most DCCs share) (Blender's `.001` duplicate suffix is ignored; a pack that numbers from `_LOD1` works too: the finest level found is the base) and the GLB instances that level alone, while an `engine` scatter copies the whole FBX beside its file and writes `<file>.jd-scatter.json` (`model`, `lods`, `cull_m`); `cull_m` is the distance the instances are still drawn. A `slope_deg` band keeps the points to the slopes it names (`[0, 30]`: trees off cliffs; it needs `height`).

```
$ jd op terrain.scatter --project Rivers.jdproj --params '{"mask":"wet","height":"height","spacing_m":12,"slope_deg":[0,30],"model":"pine.fbx","engine":"unity","cull_m":400,"path":"unity/trees_unity.json"}'
count 56 · model_lods 3   (pine.fbx copied beside trees_unity.json, trees_unity.json.jd-scatter.json)
```

Unity: the headless importer copies the FBX into the project, whose model importer turns `*_LOD<n>` meshes into a LODGroup, and uses it as the Terrain's tree prototype; `cull_m` becomes the Terrain's tree distance — verified on Unity 6000.4 with `fixtures/lod-tree.fbx` (three LODs from Blender): 56 trees, a 3-LOD LODGroup, tree distance 400 m. Unreal: `integrations/unreal/jd_scatter.py` imports the meshes, sets the `_LOD1`/`_LOD2` meshes as LODs of the `_LOD0` mesh (a Blender FBX has no LOD-group node, so the FBX importer's own LOD import would not see them), and places one instance per CSV row on a hierarchical instanced static mesh with `cull_m` as its cull distance — verified headlessly on Unreal 5.8 through `scripts/unreal-import-check.sh` (it runs the script when the profile folder holds `trees_unreal.csv`): 3 LODs, 56 instances for 56 rows, cull 40 000 cm. Unit tests: the fixture reads as LOD 0's 73 vertices with 3 LODs counted; a 30–60° band keeps points on a 45° ramp and a 0–10° band on the flat beside it. For Unreal, give each level one mesh (join a tree's trunk and leaves per LOD); a model without LOD names is imported as one combined mesh (checked with `fixtures/tiny-grid.fbx`: 275 of 275 instances). `cull_m` without `engine` warns that the file carries no draw distance. **Lying on the ground, and shadows.** `align` 0..1 tilts each instance from upright towards the ground's normal (rocks on a slope; it needs `height`): the GLB's instance rotations carry the tilt, Unreal's CSV gains `NX,NY,NZ` (the up axis in its frame) and `jd_scatter.py` builds each rotation from it and the yaw (checked headless: the placed instance's up axis matches the CSV's to 0.001), and Unity's terrain trees stand upright, so its importer says the tilt is not applied. `cast_shadows: false` turns the instances' shadows off (grass, pebbles): Unreal's HISM stops casting, Unity's importer uses a prefab of the model whose renderers do not cast (both checked headless). Neither engine has a per-instance shadow distance — Unity's is Quality ▸ Shadow Distance, Unreal's the light's (or Virtual Shadow Maps) — so there is none here. Unit test: on a 45° ramp `align: 1` gives the ground's normal (−0.707, 0, 0.707), 0.5 half the tilt, and the GLB rotation takes the proxy's +Y onto it.

### Walkable ground and navigation

`jd.mask.walkable@1` says where a character can walk: `out` is 1 on ground no steeper than `max_slope_deg`, not under more than `max_wade_m` of the optional `water` depth, not in the optional `holes` and not painted off-limits in the optional `block` mask; `blocked` is 1 only where water, holes or paint block the way. The defaults are measured, not guessed: Unreal 5.8.4's navmesh agent climbs **44°** (`RecastNavMesh.AgentMaxSlope`; radius 34 cm, height 144 cm) and Unity 6000.4.8f1's default agent **45°** (step 0.75 m, radius 0.5 m, height 2 m), so `max_slope_deg` is 44; `max_wade_m` 0.5 (about knee to thigh) is our pick. The engines judge slope themselves, so only `blocked` travels: `terrain.export_profile {nav: {blocked: "<layer>"}}` merges its cells into as few boxes as a greedy pass finds (east, then north) — each sample's box reaching half a sample spacing either side, as the engines lay the heightmap out with its first and last samples on the edges — and writes them, from `pad_m` (2 m) under the lowest ground to `pad_m` over the highest inside each, to `nav.json` with the slope limit.

```
$ jd op terrain.export_profile --project Flat.jdproj --params '{"profile":"unity","dir":"unity","range_m":[0,50],"nav":{"blocked":"nav_blocked"}}'
navigation: 8 blocked box(es) in nav.json (water, holes, painted); the engine's own navmesh judges slope — 44° here
```

Unity: the importer places a `NavMeshModifierVolume` (area Not Walkable) per box — the AI Navigation package, `com.unity.ai.navigation`, which ships with the editor and which the check script installs offline — adds a `NavMeshSurface` to the terrain builds and saves the navmesh, and warns when its default agent's slope differs from `nav.json`'s. Verified headlessly on a flat 512 m world with a checker of painted no-go squares: the 8 box centres sit on the navmesh before the volumes and all 8 are off it after; the importer counts only centres that were walkable before (on a river project 504 of 505 were already off the navmesh — the carved channels are too steep — and it says they test nothing). Unreal: `integrations/unreal/jd_nav.py` spawns a `NavModifierVolume` (`NavArea_Null`) per box — the editor's 200 cm cube brush scaled to the box — offset by the Landscape's location, and the headless check reads every volume back (8 of 8 and 505 of 505 at their boxes, to the centimetre, area Null, against a Landscape at −1 008 m, −1 008 m); the navmesh itself builds over editor ticks, which a one-shot headless script does not get, so rebuild paths in the editor. Unit tests: a 2 m-deep pond blocks as one box, a painted cell as another, 0.3 m of water is waded, a 60° bank is left to the engine; through the registry a field blocked everywhere is one box over the world, and invalid nav settings (`max_slope_deg: 0`) are refused before anything is written. A tiled export writes one `nav.json` per tile, in that tile's own frame. The importers apply the file's slope: Unity adds one agent type, **Jenga Dunia**, with that slope (the default agent's other sizes; reused by later imports, the default agent left alone) and builds the NavMeshSurface for it; Unreal sets it on the level's RecastNavMesh, or on the class default for the session when the level has none (Project Settings ▸ Navigation Mesh ▸ Agent Max Slope keeps it). Both read it back in the headless checks (30° asked, 30° set).

### Horizon: the noise beyond the border

```
$ jd op terrain.horizon --project Road.jdproj --params '{"scale":3,"px":256}'
256 × 256 u16 preview of the noise node evaluated over 3 × the world's extent, centred on it (same seed and origin, so it continues the world at the edge)
range 12.7 … 284.4 m over the 6 km skirt vs 31.9 … 278.5 m inside the 2 km world
```

`terrain.horizon` reads the graph's noise node (keyframes resolved at the graph's time), builds a world `scale` × larger with the same seed and an origin shifted so the real world sits in its centre, and returns the noise at `px` per side in the `terrain.preview` wire format. The desktop draws it as a skirt under the terrain with a hole for the world (desktop guide, "Horizon"). Only the noise continues — nothing downstream of it does — which is the honest limit of a heightfield world; true streaming beyond the border is Phase 5. `graph.node_preview {id, port, lod}` does the same for any node's output port (the graph evaluated at a coarse lod through the cache) — what the desktop's hover thumbnails use.

### Physical sky as an HDRI

```
$ jd op sky.bake --project Mesa.jdproj --params '{"sun_elevation_deg":25,"sun_azimuth_deg":140,"turbidity":2,"width":1024,"path":"sky_t2.exr"}'
exports/sky_t2.exr (OpenEXR RGB f32, 1024×512, 6.3 MB) + exports/sky_t2.png (tonemapped preview)
zenith_rgb [0.030, 0.063, 0.146]   horizon_rgb [0.297, 0.288, 0.379]        (turbidity 2, after the default exposure 0.05)
turbidity 6:  zenith [0.180, 0.396, 0.759]   horizon [0.271, 0.255, 0.307]  (haze whitens and brightens the zenith)
```

![Tonemapped preview of the baked sky: deep blue zenith, a bright aureole around the low sun at 140°, a warm horizon and a flat dark ground below it](images/cli-sky-hdri-preview.png)
![The mesa world rendered in Blender under the EXR alone — crisp shadows from the 25° sun, blue sky fill in the shade](images/cli-mesa-under-hdri.png)

`sky.bake` writes the Preetham–Shirley–Smits (1999) analytic daylight model as an equirectangular HDRI: the sky's luminance and chromaticity are Perez distributions whose coefficients are linear in `turbidity` (2 clear mountain air … 10 thick haze), scaled by a zenith fitted to the sun's zenith angle, converted xyY → linear sRGB and multiplied by `exposure`. The sun is a 0.27° disc at `sun_radiance` (default the real sun, ≈ 1.6·10⁹ cd/m² after exposure); because the disc is smaller than any map pixel, the pixel that holds it receives the disc's energy (radiance × Ω_disc / Ω_pixel), which is what makes the render above cast sharp shadows from the HDRI alone. Row 0 is the zenith, column 0 looks north, longitude runs clockwise. Rendered in Blender 5.2 with `scripts/blender/render_glb.py … sky_t2.exr` (world environment, sun lamp off). Hošek–Wilkie 2012 is the better model but ships as coefficient tables under their own licence; the viewport still draws its gradient dome — texturing it with this bake is the next step. `sky.load_hdri {path, width, exposure}` goes the other way: an equirectangular EXR (an HDRI, or a baked sky) becomes a tonemapped dome PNG plus the brightest texel's azimuth / elevation and the mean luminance — what the desktop's HDRI field and *Use sun* use (unit test: a sky baked at 140° / 35° reads back within 8° of its own sun). `project.write_export {path, bytes_base64}` writes a small file under `exports/` (a relative path, never outside) — the desktop's stills and flythrough frames go through it. `project.write_export {path, bytes_base64}` writes a small file under `exports/` (a relative path, never outside) — the desktop's stills and flythrough frames go through it, and an agent can drop a note or a thumbnail beside its exports.

**Clouds.** `cloud_cover` (0..1), `cloud_scale_deg` and `cloud_seed` add a cloud layer to the same bake and preview — and to the desktop's dome through the Sun panel's **Clouds** slider:

```
$ jd --json op sky.preview --project World.jdproj --params '{"sun_elevation_deg":30,"sun_azimuth_deg":140,"turbidity":3,"exposure":0.15,"cloud_cover":0.55,"cloud_seed":7,"width":1024}'
```

![Equirectangular sky preview with 55 % cloud cover: bright cumulus-like patches across the upper half, thinning and flattening towards the horizon, the sun's side of each patch brighter](images/cli-sky-clouds.png)

The clouds are a shaded noise field, not a scattering model: three octaves of seeded value noise on the direction projected onto a plane above the viewer (so cells flatten towards the horizon), thresholded by the cover with a soft edge, coloured a neutral grey-white around the zenith luminance and brighter towards the sun; thick cover dims the sun pixel. Cover 0 reproduces the clear sky bit for bit. Fog and rain are not modelled.

### Georeference by hand: origin and CRS

```
$ jd op project.set_settings --project World.jdproj --save --params '{"origin":[500000,4000000],"crs":"EPSG:32637"}'
$ jd --json op terrain.export_heightmap --project World.jdproj --params '{"layer":"height","path":"world.tif","format":"tiff32","georeference":true}'
```

Layers are stored in local metres and the origin says where pixel (0, 0) sits in the CRS: the georeferenced TIFF carries it as its tie point and the CRS as its GeoKeys, a GeoTIFF import sets both automatically, and the desktop's Settings panel has the same three fields (an empty `crs` clears it). Generators sample world space, so moving the origin moves the window over the infinite noise field — two worlds whose origins differ by one extent are seamlessly adjacent (unit test: the layer hash changes with the origin); imported and sculpted layers do not move.

### Export a region

```
$ jd --json op terrain.export_heightmap --project World.jdproj --params '{"layer":"height","path":"pass.tif","format":"tiff32","georeference":true,"region_m":[1200,3400,2200,4400]}'
$ jd --json op terrain.export_mesh --project World.jdproj --params '{"path":"pass.glb","step":1,"texture":true,"region_m":[1200,3400,2200,4400]}'
```

`region_m` is `[u0, v0, u1, v1]` in metres from the world's south-west corner: the export holds just that rectangle at the world's full resolution (Gaea's region builds), rounded out to whole samples. The heightmap's tie point (GeoTIFF, ASC, XYZ) moves to the region's corner, so it lands where it was cut from; the mesh spans the region's metres plus one sample east and north (the neighbours' first row and column, so regions exported side by side share their border vertices and meet, as tiles do) with its holes and material masks cut alike, and every vertex where the whole-world mesh has it (the frame stays the world's, centred on the world): a region imports into Blender, Unity or Unreal exactly as the whole-world mesh, the caves and the water do, and regions exported one by one fit side by side with no offsets to apply. Decimated meshes, LOD chains and the collision mesh move with it; UVs and baked textures span the region. **`region_centred: true`** writes the region centred on itself instead (its pivot mid-region, as a streamed tile wants), and the report's `region_centre_m` (export frame: x east, z south, metres from the world's centre) says where that centre goes — the Blender bridge places it there itself. With the **world's** extent (not the region's `extent_m` in the report): in Unreal, the Landscape's location + ((extent_x / 2 + x) × 100, (extent_y / 2 + z) × 100, 0) cm, unrotated; in Unity, placed like the caves: rotation Y = 180°, position (extent_x / 2 + x, 0, extent_y / 2 − z). The LOD and collision reports carry the same centre. Every region export also writes `<file>.jd-region.json` (world extent, `centred`, `region_centre_m`, and the region's south-west and north-east samples as probes at their true place), which the engines place it by: the Unity import script places every `*.fbx.jd-region.json` region in the profile folder, and `jd_region.place(sidecar)` does it in Unreal. Checked headless on a 513² world with a 500 m region exported both ways: Unity places both with every probe within 0.14 mm of a placed vertex; in Unreal both land on the same bounds (600.8 … 1 103.8 m east) with every probe within 0.001 cm. Both checks have teeth: a sidecar whose centre is moved 1 m east fails them (Unity: "a corner sample is 1.000 m from the placed mesh"; Unreal: 100 cm and bounds that no longer match the world-frame export). Tolerances: Unity 1 cm; Unreal 0.01 cm or a few float32 steps of the farthest coordinate on big worlds (0.049 cm at 2 km, 0.24 cm at 10 km — the file holds float32 metres). A probe whose one quad is a hole, or of a decimated (`target_triangles`) export, is left out (the reports count the probes checked and warn when a region had none); both engines skip, with a warning, a sidecar whose mesh is missing (checked headless with an orphan sidecar: skipped, the import passes), and Unity one whose world extent differs from the Terrain it built; a whole-world export over a region's file removes the stale sidecar. Unit test: a 200 m region of a 640 m world exports 20 × 20 samples whose ASC corner is the world origin + (100, 200) m and whose first row is the region's north row; its GLB spans x −215 … −15 m, a centred one reports `region_centre_m` (−115, 15) and is the same vertices less it, its OBJ's first and last vertices are the whole-world OBJ's vertices (10, 20) and (30, 40), and the eastern neighbour region's first vertex is this region's last column; inverted, out-of-world and one-sample regions are refused. The Blender bridge takes the same rectangle (**Region (m)**; see [Blender bridge](blender.md)).

### Import a GeoTIFF from another CRS

A GeoTIFF that says where it is goes where it says. The source here is a WGS 84 world (0.02° × 0.02° around 39° E / 0° N, so its "metres" are degrees) exported with its georeference; the target is a 1 km UTM 37N window across the central meridian and the equator:

```
$ jd --json op project.create --save --params '{"path":"Src.jdproj","name":"Src","world":{"extent_m":[0.02,0.02],"resolution_px":[41,41],"tile_size":64,"halo":4,"origin":[38.99,-0.01],"seed":7,"crs":"EPSG:4326"}}'
$ jd --json op terrain.export_heightmap --project Src.jdproj --params '{"layer":"height","path":"src.tif","format":"tiff32","georeference":true}'
source    min 54.4  max 432.2  mean 248.0
$ jd --json op project.create --save --params '{"path":"Utm.jdproj","name":"Utm","world":{"extent_m":[1000,1000],"resolution_px":[32,32],"tile_size":64,"halo":4,"origin":[499500,-500],"seed":1,"crs":"EPSG:32637"}}'
$ jd op project.import_asset --project Utm.jdproj --save --params '{"path":"…/Src.jdproj/exports/src.tif"}'
$ jd op graph.add_node --project Utm.jdproj --save --params '{"kind":"jd.input.heightmap@1","params":{"path":"src.tif"}}'      # → jd.output.height `dem`
imported  min 63.3  max 382.0  mean 188.2      (the 1 km window inside the 2.2 km source; 1 ms)
```

`jd.input.heightmap@1` reads the file's tie point, pixel scale and EPSG code; when the world has a CRS of its own and it differs, every world pixel centre is projected into the file's CRS (`jd-geo`, pure-Rust proj4rs: WGS 84, Web Mercator, UTM zones, or any `+proj=` string) on a control grid every 16 pixels and interpolated between, then sampled bilinearly — outside the file the edge repeats. Unit test: a lon/lat ramp placed on a UTM world matches an independent transform at every probed pixel to 0.05 units. `georeference: false` keeps the old behaviour (stretch over the world); files without georeferencing are always stretched.

### Hydrology first: grow the rivers, then the land

```
$ jd new Net.jdproj --extent 25600 --resolution 512 --seed 3
$ jd op graph.add_node --project Net.jdproj --save --params '{"kind":"jd.hydrology.network@1","params":{"seed":3,"river_order":5}}'
# network.out → `net`, network.rivers → `rivers`; network.out → fill.in, fill.lakes → `lakes`
jd.hydrology.network@1  632 ms (512²)        jd.hydrology.fill@1  182 ms
net     min 0.0  max 125.7  mean 22.5 m          (valley floors on; 226 / 73 m with valley_width_m 0)
rivers  0..1 (order / max order), 0 below order 5
lakes   min 0  max 0  mean 0                 ← the fill finds nothing: every cell already drains
```

![Two panels: a dendritic height field draining to the bottom edge, and the river mask of its order-5 and higher trunks](images/cli-network.png)

`jd.hydrology.network@1` builds the terrain the way Génevaux et al. (2013) argue it should be built — network first. The river mouths are the cells of one edge (`mouths`: south / north / west / east, or the whole border for an island); a spanning tree grown from them over a smooth seeded cost field (two octaves of lattice noise, so cheap corridors — the valleys — hold their course for a dozen cells; `roughness` 0 = straight parallel drainage, 1 = the noise alone) is the drainage network; Strahler orders come from a post-order pass; then each cell sits above its downstream parent by the slope of its order times the step (`slope_m_per_km` for headwaters, × `order_falloff` per higher order, so big rivers run flat). Every cell drains to a mouth by construction — the unit test and the CLI run above both confirm that priority-flood filling changes nothing. Within `valley_width_m` (600 m along the stream) of a river cell the slope eases to a floodplain — 15 % of the law — so valleys get a floor instead of a V, and because that distance only grows upstream every cell still sits above its parent (unit test: the mean height drops by more than a fifth, the fill still finds nothing). `rivers` marks channels of `river_order` and up; `order` is the raw Strahler number.

```
$ jd op graph.set_param --project Net.jdproj --save --params '{"id":"<network>","key":"valley_relief_m","value":150}'   # + valley_width_m 1200, valley_shape 2 / 1 / 0.5
jd.hydrology.network@1  620 ms (512²; 628 ms without the primitives — one extra pass)
net    tree alone: max 123 mean 19.5 m     U: max 273 mean 86.7     V: mean 104.1     canyon: mean 123.3
lakes (jd.hydrology.fill@1 after it)   0 in every world
```

![Four panels: the tree heights of a quarter of the world, the same with U-shaped river primitives, and the slope masks of the U and canyon worlds showing flat floors with walls a few hundred metres out versus walls hugging the rivers](images/cli-primitives.png)

`valley_relief_m` switches on Génevaux's other half, the primitives: every river (order ≥ `river_order`) carries a valley cross-section, and the ground climbs `valley_relief_m × (d / valley_width_m)^valley_shape` above the tree height with d the distance along the drainage to the river the cell feeds, reaching the full relief at the width and staying there beyond it — the tree becomes the plateau the valleys are incised into. `valley_shape` 2 gives a U — a wide flat floor along the river and walls a few hundred metres out — 1 a V, 0.5 a canyon notch, steep at the river and flattening towards the rim (unit test on a 128² world: river cells keep their height, cells beside a river gain under 2 m, the side reaches the full 80 m, the plateau beyond 1.5 widths sits exactly 80 m above the tree, and priority-flood filling still finds nothing). The distance is measured along the drainage to the river the cell feeds — the same `to_river` the floodplain uses — and only grows upstream, so the field drains by construction with the primitives on as it does without them (the `lakes` row above: zero in every world). Not modelled: a sum over overlapping primitives, a profile per stream order, terraces (run the erosion nodes on the result).

### Wave shadow: where the sea is sheltered

```
$ jd op graph.add_node --project Coast.jdproj --save --params '{"kind":"jd.hydrology.sea_level@1","params":{"level_m":0,"fetch_km":10}}'
# sea.ocean → `ocean`, sea.exposure → `exposure`            (noise −300..300 m, 25.6 km, westerly from the world)
jd.hydrology.sea_level@1  102 ms (512²)
ocean     mean 0.507                 exposure  min 0  max 1  mean 0.270
$ jd op terrain.export_heightmap --project Coast.jdproj --params '{"layer":"exposure","path":"exposure.png","format":"png16","range_m":[0,1]}'
```

![Two panels: the height field with the sea below 0 m, and the wave exposure — bright open water on the windward side of every landmass, dark strips in the lee](images/cli-exposure.png)

`exposure` is the sea-level node's third output: for every water cell, the open water upwind of it (the wind is the node's or the world's; land resets the count, the field border counts as open sea) as a share of `fetch_km` (50 km when no fetch limit is set), square-rooted because wave height grows with the square root of the fetch. Lee shores behind islands and headlands read near 0 — the wave shadow — and open coasts 1, so it scales foam, wash and wave amplitude per shore: wire it into `jd.erosion.coastal@1`'s `exposure` input and the cliffs retreat where the waves actually arrive, or into `jd.biome.seabed@1`'s and the sheltered bays silt up with mud at depths where the open shelf stays sand (sheltered water counts as that much deeper for the mud rule; unit test) (unit test: a straight coast with full energy on one half and a sheltered bay on the other receives over three times the wave work on the open half), or export it as a mask for the engine's water material. One upwind sweep with the wind rounded to a compass neighbour (hence the row-wise streaks).

### Refraction: waves bend over the shelf

```
$ jd op project.import_asset --project Head.jdproj --save --params '{"path":"/abs/head.r32"}'            # a designed coast: shelf −80 → 0 m, a headland, two points
$ jd op graph.add_node --project Head.jdproj --save --params '{"kind":"jd.input.heightmap@1","params":{"path":"head.r32","size_px":[512,512]}}'
$ jd op graph.add_node --project Head.jdproj --save --params '{"kind":"jd.hydrology.sea_level@1","params":{"level_m":0,"fetch_km":100,"wind_speed_mps":20,"refraction":true}}'
jd.hydrology.sea_level@1  308 ms (512², debug; 113 ms without refraction)
exposure  min 0  max 1.4385  mean 0.7425      (refraction off: max 1  mean 0.7471)
$ jd op terrain.export_heightmap --project Head.jdproj --params '{"layer":"exposure","path":"exposure.png","format":"png16","range_m":[0.5,1.5]}'
```

![Two panels: the height field of a shelf shoaling to a coast with a headland, and the refracted exposure — a bright focal line converging on the headland tip, darker bays beside it, uniform open shelf](images/cli-refraction.png)

`refraction: true` on the sea-level node bends the waves the way a real shelf does. A wave front slows once the bottom is felt (water shallower than half its length — the wind sea's, from `wind_speed_mps` and `fetch_km`: a 20 m/s wind over 100 km raises 97 m waves that bend from 48 m down, a fully developed gale 380 m swell from 190 m), so the front turns towards the shore: the node solves the front's arrival time from the upwind field edge on the grid (the eikonal equation by fast marching, phase speed from the Fenton & McKee depth formula), follows the rays along its gradient, and integrates how far apart neighbouring rays drift — energy is conserved between rays, so the height scales by √(spacing before / spacing after). Rays converge on headlands (1.44 at the tip above, held within 0.5..2 — ray theory diverges where rays cross) and spread into bays (0.8 at the bay heads); straight contours leave straight rays, so the open shelf stays at what the fetch alone gives, and an oblique front spreads by the textbook √(cos θ₀ / cos θ) as it turns (unit test). `exposure` is that focus times the fetch share (so 0..2 now, not 0..1), and both consumers take the whole range: `jd.erosion.coastal@1` cuts headlands harder than bays (unit test: energy 2 does over 1.2× the work of energy 1) and `jd.biome.seabed@1` keeps the bay heads muddy and the headland floor sandy. Water that no upwind edge reaches — a bay opening downwind only — gets no swell and stays at the fetch value. Off by default — projects keep their numbers. Not modelled: shoaling (the coastal node works where every wave has broken), diffraction (a shoal's lens trail fades over five wavelengths in deep water instead), and the swell enters through the upwind edges as if the deep ocean started there, so an oblique wind's two edge fronts cross along a line from the upwind corner.

### Currents: where the shore's sediment goes

```
$ jd op graph.add_node --project Cur.jdproj --save --params '{"kind":"jd.hydrology.sea_level@1","params":{"level_m":0,"wind_azimuth_deg":225,"current_band_m":3000}}'
# sea.current → seabed.current (with sea.exposure, coastal.shore as before)          (noise −300..300 m, 25.6 km, south-westerly)
jd.hydrology.sea_level@1  219 ms (512²; the current adds ~15 ms)      jd.biome.seabed@1  54 ms
current   min 0  max 360  mean 73.3 °        seabed classes changed by the current: 1 650 of 132 094 sea cells (1.2 %)
```

![Four panels of the north-east quarter: the current's alignment with the wind, the seabed classes without and with the current, and the cells whose class changed](images/cli-current.png)

The sea-level node's fourth output, `current`, is the surface drift's direction per cell (degrees clockwise from north the water flows towards): the wind's travel direction in open water, bent to run alongshore within `current_band_m` of land — the tangent of the distance-to-land field, whichever way lies closer to the wind, blended in over the band (unit test on a straight coast under a south-westerly: 45° offshore, 0° — north, alongshore — at the coast, bending between). Wire it into `jd.biome.seabed@1`'s `current` port and the sediment reach of every river and shore cell becomes an ellipse pointing downstream: the full `river_reach_m` with the flow, a quarter of it against, half across — so the mud and the reef-free zone trail off downstream of a mouth instead of ringing it (unit test: a single mouth under an eastward current blocks reefs over twice as far east as west). On the coast above the change is real but modest — a reach of 2 km reshapes 1.2 % of the sea floor — which is the honest size of the effect. A river mouth or shore cell is land, so a land cell beside water carries its water neighbour's direction (the alongshore flow), and inland land the wind. The direction field is faceted near the coast (the 8-neighbour distance transform has corners; smoothing it is the upgrade), and nothing drives it but the wind: no Coriolis, no tides, no pressure set-up, and the bathymetry node's sediment supply still spreads isotropically.

### Sculpt and re-evaluate: only the touched tiles

```
$ cargo build --release -p jd-mcp && jd new Tiles4k.jdproj --extent 40960 --resolution 4096
$ node scripts/tiles-mcp.mjs Tiles4k.jdproj          # noise → sculpt → blur(2), curvature(8), thermal(30) through one MCP server
== cold: total 3097 ms
  jd.sculpt.strokes@1           65 ms cached=false partial=-
  jd.filter.blur@1              97 ms cached=false partial=-
  jd.analysis.curvature@1       99 ms cached=false partial=-
  jd.erosion.thermal@1        2606 ms cached=false partial=-
== one 120 m stroke in the middle: total 532 ms
  jd.erosion.thermal@1         282 ms cached=false partial=4     (blur 86, curvature 88, four tiles each)
== a second stroke elsewhere: total 389 ms
  jd.erosion.thermal@1         141 ms cached=false partial=1
== nothing changed: total 0 ms                                   (everything cached)
thermal content hash (warm server): 844a22c1…  cold server: 2605 ms, hash 844a22c1… IDENTICAL
```

A node that only looks a few cells around each output cell — `jd.filter.blur@1` (`radius`), `jd.analysis.curvature@1` (`radius_px`), `jd.erosion.thermal@1` (`iterations`: each step moves material one cell) — is declared *local* with that stencil halo, and the evaluator keeps, per node, the per-tile hashes of what it last saw and the output it last produced (the hashes come free: a field's content hash is already built from its tile hashes). When such a node's inputs come back changed in a few tiles — a brush stroke, a painted mask — it is re-run on the bounding box of those tiles plus twice the halo, and the inner box plus one halo is spliced into the previous output; an output cell within a halo of a changed input lies in the kept box, and the kept box sits a further halo inside the computed one, so every kept cell saw exactly the inputs it would have seen — the result is bit-identical to a whole run (unit test on a 256² world; above, the warm server's thermal layer hashes the same as a cold server's). Thirty thermal steps on 4096² drop from 2.6 s to 0.14–0.28 s per stroke; blur and curvature gain a tenth, because the fixed cost — clone the previous output, splice, rebuild the halos, re-hash — is about three passes over the field, which is why per-cell maps are not declared local. The report's `partial_tiles` says how many tiles a node re-ran on; the memo holds at most 1 GiB of previous outputs and goes when the result cache is evicted. This only pays inside a long-lived process — the desktop app or an MCP server — since every `jd op` is its own process and starts cold. Not done: tile-level cache blobs on disk (the whole-layer `.jdl` blobs stay) and partial runs for global nodes (hydraulic, rivers, the sea).

### A terrain from the real world: `geo.fetch_dem`

```
$ jd new Nairobi.jdproj --extent 4000 --resolution 513
$ jd --json op geo.fetch_dem --project Nairobi.jdproj --save --params '{"center":[36.82,-1.29],"radius_m":2000,"provider":"terrarium","res_m":30}'
{"asset": "dem-terrarium-m1.290_36.820.tif", "px": [106, 106], "spacing": [38.22, 38.22], "crs": "EPSG:3857", "origin": [4094311.2, -146988.4],
 "height_m": [1640, 1747], "void_share": 0, "fetch": {"requests": 12, "cache_hits": 0, "bytes": 430080, "retries": 0, "connections": 1, "bytes_per_s": 94208, "elapsed_ms": 6353},
 "attribution": {"source": "AWS Terrain Tiles (Terrarium)", "text": "Terrain Tiles was accessed from https://registry.opendata.aws/terrain-tiles. Mapzen terrain tiles: SRTM and 3DEP data courtesy of the U.S. Geological Survey; …"},
 "next": "graph.add_node {kind: \"jd.input.heightmap@1\", params: {path: \"dem-terrarium-m1.290_36.820.tif\", georeference: true}} — set the world's `crs` (a UTM zone) and `origin` first so the DEM lands in metres"}
$ jd op project.set_settings --project Nairobi.jdproj --save --params '{"crs":"EPSG:3857","origin":[4094311.2,-146988.4]}'
$ jd op graph.add_node --project Nairobi.jdproj --save --params '{"kind":"jd.input.heightmap@1","params":{"path":"dem-terrarium-m1.290_36.820.tif","georeference":true}}'   # then connect it to the height output
$ jd op graph.evaluate --project Nairobi.jdproj && jd op terrain.stats --project Nairobi.jdproj --params '{"layer":"height"}'
height   min 1640.1  max 1746.5  mean 1682.4 m          (Nairobi sits at 1 600–1 800 m)
$ jd op terrain.export_profile --project Nairobi.jdproj --params '{"profile":"unity","dir":"unity","layer":"height"}'
exports/unity/heightmap.r16  README.md  ATTRIBUTION.txt
```

One picture of the internet and one of the result: `scripts/geo-mcp.mjs` runs the same steps through the MCP server (`--scope network:geo`) and then the engine checks read the exports back — Unity 6000.4 rebuilt the Terrain at 4000 × 106.3 × 4000 m with sampled heights 1641–1745 m, Unreal 5.8 imported the heightmap as `TSF G16` and the GLB as a StaticMesh with bounds 3992 m square between 1640 and 1746 m, and Blender 5.2 imported the GLB at 3992.2 × 3992.2 × 106.3 m, z 1640.1–1746.5 (headless, 2026-10-23).

**Where the data comes from, and the rules** (`docs/adr/0014-geo-fetch-policy.md`). Three providers, each a single allowlisted host over HTTPS: `terrarium` — AWS Terrain Tiles, no key and no quota, Web Mercator PNG tiles at the zoom nearest `res_m` (z12 ≈ 38 m at the equator, z15 the finest); `copernicus` — Copernicus DEM GLO-30, 1° GeoTIFF tiles of ~25–40 MB from the public AWS bucket, 30 m in EPSG:4326, mosaicked and cropped (a bbox inside one latitude band; up to 16 tiles); `opentopography` — the same GLO-30 cut to the bbox by OpenTopography's API with **your** key (`api_key` or `JD_OPENTOPOGRAPHY_KEY`; 50 calls a day; never stored, never shipped — their terms forbid a built-in key). `center` + `radius_m` or `bbox` {south, west, north, east} name the area. The DEM is written to `assets/` as an f32 GeoTIFF with its tie point, pixel scale and EPSG code, so `jd.input.heightmap@1 {georeference: true}` places it through the usual reprojection — set the world's `crs` and `origin` to the DEM's (as above, or a UTM zone) and the heights land in metres; without a world CRS the node stretches the file over the world instead. The provider's notice is appended to `project.json → attribution[]` (journaled, deduplicated; `geo.attributions` lists it) and every export — heightmaps, meshes, engine profiles, scatter — writes `ATTRIBUTION.txt` beside its files. Copernicus data carry the 6(b) notice and the 6(c) liability sentence; Terrarium the registry citation and Mapzen's per-source credits.

**Robust on a bad link.** Everything goes through one blocking client (`ureq` 3, rustls) under the policy in `crates/jd-geo/src/fetch.rs`: tiles are fetched on a pool whose size follows the link — one connection to start, one more after every clean response that arrives at a megabyte a second or inside 400 ms, halved on every timeout, connection failure, 429 or 5xx (with `Retry-After` honoured, else 0.5 s doubling to 30 s, four retries); the deadline of each request is sized from the expected bytes and the measured throughput (8 s floor, 120 s cap), bodies are capped at 64 MiB, and the first hard failure cancels the batch. Tiles are cached under `cache/geo/` keyed by provider and address, validated by ETag on the next fetch (a 304 serves the cached body), and bounded by `settings.cache_limit_bytes` with the oldest evicted first; `offline: true` (or `JD_OFFLINE=1`) serves the cache only. The `fetch` block of every result says what happened — on a struggling evening link the same 12 tiles took 58.6 s with 4 retries at 48 KB/s and still completed; on the next run 6.4 s at 92 KB/s. The MCP server exposes `geo.*` only under `--scope network:geo` (or `all`).

**Node cache across runs.** Every node's outputs are also kept in `cache/layers/` under the node's input hash (`node:<hash>:<port>` entries beside the published layers, the same content-addressed `.jdl` blobs and the same LRU limit), so a `graph.evaluate` after a restart — or from another process on the same project — reuses every unchanged node: its report lists those nodes as `cached`. `project.cache_gc` evicts them with the rest. Unit test (`jd-graph`): a fresh memory cache with the same tier reports every node cached and identical outputs; without the tier it recomputes.

**OSM features.** `geo.fetch_features {center|bbox, kinds: ["roads", "waterways", "water", "buildings"]}` asks the public Overpass instance for the box (≤ 2 500 km²; its slot limits are respected by the same policy) and writes a GeoJSON FeatureCollection to `assets/osm-<lat>_<lon>.geojson` — LineStrings for roads and waterways, Polygons for closed water bodies and buildings, MultiPolygons for relations, every feature with its OSM id and tags — labelled with the ODbL notice; "© OpenStreetMap contributors" joins the attribution list. The features are a derivative database under the ODbL and stay in that separate file.

Tested without the internet: the unit tests script every response (allowlist, ETag/304, offline, back-off and recovery, the pooled batch), the core test and the desktop e2e run a loopback tile server, and the real buckets are exercised only by `JD_GEO_ONLINE=1 cargo test -p jd-geo --test online`. Desktop: the Project panel's **Real world** row (lon, lat, radius, provider, fetch) does the whole sequence — fetch, place the world, add the node in place of the starter noise, evaluate.

### A terrain from a picture: `vision.depth`

```
$ hf download Ruicheng/moge-2-vitl-normal-onnx model.onnx --local-dir ~/models/moge     # 1.3 GB, MIT
$ jd op vision.depth --project Photo.jdproj --params '{"image":"hetch-hetchy.jpg","model":"~/models/moge/model.onnx","path":"hetch.exr","max_px":1024}'
{"path": "Photo.jdproj/exports/hetch.exr", "px": [1024, 718], "masked_share": 0.031, "model": "moge2", "metric": true, "fov_x_deg": 57.5, "depth_m": [5.5, 18.6], "metric_scale": 6.96, "load_ms": 734, "infer_ms": 2082}
$ jd op project.import_asset --project Photo.jdproj --save --params '{"path":"Photo.jdproj/exports/hetch.exr"}'
$ jd op graph.add_node --project Photo.jdproj --save --params '{"kind":"jd.input.heightmap@1","params":{"path":"hetch.exr"}}'   # → the world's height
height   min 0  max 0.9998  mean 0.490           (7 ms to evaluate; 3 % of the picture — the sky — was masked and reads 0)
max_px 518 / 1200 tokens: 1.2 s, 2.3 GB peak · 1024 / 1800: 2.1 s, 2.7 GB · 1024 / 2500: 3.1 s, 3.4 GB   (Apple Silicon, CPU; model load 0.7 s once per process)
```

![Two panels: the 1914 USGS photograph of Hetch Hetchy Valley, and the relief the depth model read from it, imported as the world's height — near valley floor bright, the far cliffs dark](images/cli-vision.png)

`vision.depth` runs MoGe-2 (Microsoft, MIT; weights `Ruicheng/moge-2-vit{s,b,l}-normal-onnx`, MIT) through ONNX Runtime on a photograph and writes the relief as an OpenEXR heightmap: the model's `points` are affine-invariant camera coordinates, so the relief is the negated depth normalised to 0..1 over the pixels the model trusts (`mask`), near = high, row 0 = the top of the picture; masked pixels read 0, and a picture the model mostly distrusts, or reads as a flat plane, is refused with a reason. `max_px` resizes the long side first and `num_tokens` (1200..3600) sets the token grid — finer and slower; the three rows above are the honest cost on this laptop, and 2 500 tokens already brush the 4 GiB budget. The session stays resident inside a process (the desktop app, an MCP server), so a second picture skips the 0.7 s load; every `jd op` is its own process and loads again. The EXR goes through the same door as any heightmap (`project.import_asset` + `jd.input.heightmap@1`), so the picture becomes a world you can erode, flood and texture. The photograph above is F. E. Matthes's 1914 USGS view of Hetch Hetchy Valley (public domain, Wikimedia Commons `Hetch-Hetchy-dam-site.jpg`): the model reads the near floor as high and the far cliffs as low — a relief of distance, not of the terrain's heights, which is what a monocular depth model gives; its use here is a starting sculpt. **Metric depth.** The ONNX graph is MoGe's raw `forward()`; the post-processing its Python `infer()` does is done in Rust: the focal length (relative to half the image diagonal) and the z shift are recovered by fitting the pinhole projection of the affine points to the view-plane grid — a mask-aware 64×64 subsample, the focal closed-form for any shift, the shift by a geometric scan over the feasible range narrowed by golden-section search (MoGe uses scipy's Levenberg–Marquardt from 0; on the same ONNX outputs the two agree: 57.54° vs 57.57° here, 69.40° vs 69.34° on a Blender render) — then `metric_scale` turns the shifted z into metres. The result reports `fov_x_deg` and the trusted `depth_m` range, and `metric: true` writes the EXR as depth in metres instead of the relief. The honest caveats: on a Blender scene rendered with a 60° camera the model says 69°, and it reads the 1914 Hetch Hetchy photograph as 5.5–18.6 m deep — a valley 1 km wide; MoGe-2's metric head was trained on scenes with scale cues (rooms, streets), and a grand landscape has none, so treat the metres as the model's opinion. On an ordinary photograph with scale cues the picture is better: on the vicuña photograph in `crates/jd-vision/fixtures/` — ground truth from two animals on a flat playa — MoGe-2 puts the camera at 2.17 m and DA3 at 1.20 m against a true 1.53–1.96 m, and both read the far animal 8–12 % too close relative to the near one (`docs/research/research-log/2026-10-26-real-photo-depth.md`); the test holds every model to that accuracy whenever the model files are present. `fov_x_deg` pins the camera when you know it (an EXIF focal length and sensor width): MoGe then fits the shift only (55° on the photograph gives 6.1–19.2 m). **Depth Anything 3** is the second graph `vision.depth` accepts (`depth-anything/DA3METRIC-LARGE`, Apache-2.0, through the community ONNX export `Heliosoph/da3metric-large-onnx`, Apache-2.0, 1.34 GB fp32 or 670 MB fp16): told apart by its `depth` + `sky` outputs, fed a 504×504 ImageNet-normalised square, its maps resampled back to the `max_px` grid; its depth is *canonical* (a 300 px focal length), so metres need `fov_x_deg` (the official `apply_metric_scaling`: depth × mean(fx, fy) / 300, with fx from the horizontal and fy from the vertical field of view of the original aspect ratio) — without it `metric` is false and a `metric: true` export is refused — unless `camera_model` points at the `da3-base` export (`Heliosoph/da3-base-onnx`, Apache-2.0, 413 MB), whose camera head the metric export lacks: it runs on the same 504² input and its `intrinsics` give the focal length (`fov_x_deg` reports the estimate, `fov_source: "camera"`); on the Blender render shot at 60° it says 57.3° where MoGe's fit says 69.4° (`docs/research/research-log/2026-10-23-da3-intrinsics.md`), and both models resident cost 2.8 GB. On this laptop DA3 infers in 1.3–1.5 s at 2.5 GB peak (its 504² input is fixed, so `max_px` only sets the output grid); it reads the photograph as 0.97–3.1 m at MoGe's 57.5° and the 60° Blender render as 1.1–12.6 m against a true 7 m to beyond 100 m — the same lesson as MoGe's metres, one order of magnitude closer. Not done: batching, DA3's intrinsics head (the export has none), and Apple's CoreML provider: ONNX Runtime 1.31 hands this model to CoreML and CoreML fails to compute it, so the session pins the CPU (ort's default device policy would pick CoreML on macOS by itself). The runtime binary is fetched by the `ort` crate at build time (`jd-core` feature `vision`, on by default; build with `--no-default-features` offline); the model is not shipped — point `model` at your download.

### What a photo or video says: `media.metadata`

```
$ jd --json op media.metadata --params '{"path":"/photos/monte-croce-photosphere.jpg"}'
kind photo360 · equirectangular 7168 × 3584 · captured_at_utc 2016-06-23T09:47:04.992Z (gpano_first_photo_date)
heading 233° true (GPano:PoseHeadingDegrees) · north_column_px 6112.7 · gps null
notes: "No GPS position: …", "A phone's panorama heading comes from its compass and can be off by tens of degrees: …"
```

`media.metadata` reads a photo (JPEG, PNG, TIFF, HEIF, WebP), a 360° photo sphere or a video (MP4, MOV, 360° included) and returns what it states: the GPS position, the UTC capture time and where that time came from, the compass heading (true or magnetic), the horizontal field of view, exposure, the projection of panoramas and 360° video, and the column of an equirectangular image that faces north. With a position and a time it adds the sun's azimuth and elevation (NOAA's formulas). Its `suggest` block holds ready params for `geo.fetch_dem`, the sky ops and `vision.depth`, and `notes` say how far to trust each fact. The example is an Android photo sphere from Wikimedia Commons (Cmglee, CC BY-SA 4.0): it has no GPS, its EXIF clock is local time, so the reader takes the UTC time of the first source photo from its GPano tags. The whole method, from a reference picture to a measured world, is in [Reading a landscape](reading-a-landscape.md).

### Measure a terrain against a real one: `terrain.measure`

```
$ jd op terrain.measure --project Matterhorn.jdproj --params '{"layer":"height","search_m":800}'    # 10 km, 256², UTM 32N, Terrarium DEM
relief 2499 m · hypsometric integral 0.40 · slope mean 24.5° p90 46.0°
geomorphons: slope 0.53 hollow 0.20 spur 0.14 valley 0.07 ridge 0.04 …
```

`terrain.measure` returns a layer's fingerprint: relief, hypsometric integral, slope mean, median, 90th percentile and 5° histogram, and the share of each geomorphon class (Jasiewicz & Stepinski 2013). Measure your world and a real DEM of the same landform at the same `search_m` and compare. Raw fBm noise at the same scale measures a 31.7° mean slope and 3 % pits; the Matterhorn measures 24.5° and none. `jd.analysis.geomorphon@1` writes the class map itself, for ridge, valley or footslope masks through `jd.mask.class@1`. Measured exemplars from the Namib to Mauna Loa are in [Reading a landscape](reading-a-landscape.md#exemplars-real-terrains-to-measure-against).

### Sunlight over the year, and terrain that tiles

`jd.analysis.sunlight@1` gives each cell its sunlight over a period relative to flat open ground at the same latitude — 1 = as much, above 1 on slopes facing the sun, 0 in permanent shadow (Gaea's Sunlight): snow that lingers on shaded slopes, vegetation that wants the sun, moss on north faces. The sun is placed every 15° of hour angle on days spread over `days` from `day_start` (365 from day 1 = the year; 90 from day 172 = a northern summer), its declination from Cooper's formula (1969: 23.44° · sin(360° · (284 + n) / 365)) and its altitude and azimuth from `latitude_deg`; each cell's horizon in 16 directions within `reach_m` (default 100 cells) shades it, and the surface's tilt weights it (the cosine of the sun's angle to its normal). `north_deg` turns the map when up is not north. On a 512² world it takes 1.1 s (release). Unit test: at 45° N over a year an east–west ridge's south face gets more than flat ground (> 1.05) and its north face less (< 0.95), flat open ground is exactly 1, and turning the map half round swaps the faces.

`jd.filter.seamless@1` makes a field tile: it is blended with itself shifted by half its size (wrapped), weighted by a window that is 0 at the edges and 1 inside `blend` × half the size, so the far edge continues into the near one and the shifted copy's own seam lies in the middle, where the window hides it (Gaea's Seamless and World Machine's tiling) — a backdrop that repeats, or a world tiled without an edge. The cost is some doubling of features near the edges, where both copies show. Unit test: on a ramp whose two edges are 126 m apart, the wrap from the last column to the first is no bigger than a step inside the field (plus the blend), and the middle is untouched.

### Matching a reference, healing 8-bit data

`jd.filter.match@1` remaps a field's heights onto a `reference` field's (Gaea's Match, World Machine's Mimic "Match Elevations"): `histogram` is quantile mapping — every cell takes the reference height at its own rank (a run of equal heights at the run's middle rank, so a plateau stays flat), so the result has the reference's whole height distribution (its hypsometry) while keeping its own shapes in order; `range` only stretches it onto the reference's min and max. A generated insert that has to sit inside a real DEM, a noise field given a real landscape's proportion of lowland and summit. Sizes may differ. Unit test: a 0..63 ramp matched onto a reference of 100..400 m that is mostly low spans 100..400 m, its middle lands below 160 m (the reference's low-heavy distribution), the order is kept, and `range` is a straight stretch.

`jd.filter.heal@1` undoes the terraces of 8-bit (or any coarsely quantised) heights — old heightmaps from paint programs, game mods, low-bit DEMs (Gaea's Heal): it smooths, then holds every sample inside its own quantisation bin (± `step_m` / 2 of the stored value; 0 detects the step as the smallest gap between the stored levels — the heights that hold at least a quarter as many samples as a typical level, so the in-between values a resampling onto the world adds do not count), `iterations` (60) times — as smooth as the data allows and never contradicting it. It helps where the banding is: gentle ground, where one 8-bit level spans many samples; on ground steeper than a level per sample the stored values are already as good as the bins allow. Non-finite samples (nodata) pass through. Unit test: gentle ground stored at 8 bits over 0..255 m comes back with less than 0.6 × the error, every sample still inside its bin; the same data resampled with in-between values is still found and smoothed; a NaN stays a NaN.

### Glaciers

`jd.erosion.glacier@1` grows ice where the surface stands above the equilibrium line `ela_m` (the snow line: below it a summer melts more than a winter brings; unset, it sits at the 70th percentile of the terrain's heights so the top 30 % gathers ice — a starting point for any world's scale, INFERRED, so the node evaluates as added from a menu), flows it downhill and lets it carve its bed — Gaea's Glacier, but flowing. Mass balance is `gradient` (0.007 m of ice a year per metre above the line; INFERRED, mid-latitude valley glaciers run 0.005–0.01) capped at `max_accumulation_m` (2 m a year); flow is the shallow-ice approximation with Glen's law (n = 3, the temperate-ice rate factor A = 2.4 × 10⁻²⁴ Pa⁻³ s⁻¹ = 75 MPa⁻³ a⁻¹ of Cuffey & Paterson 2010) for `years` (600: the ice approaches its steady shape in a few hundred); erosion is Hallet's ė = `erosion_k` · u (10⁻⁴ per metre of sliding, INFERRED: the usual landscape-model value) over `erosion_years` (20 000) of the steady glacier — the many glacial cycles a U-valley takes, compressed into one pass — under the ice only (more than 1 m of it) and never deeper than the ice is thick. Outputs: the carved terrain, the `ice` thickness in metres over that carved bed (so terrain + ice is the simulated ice surface) and a 0..1 `glacier` mask (for a snow-white material row or a scatter exclusion). The explicit flow step needs dt ≲ dx² / D, so the ice runs on a coarse copy of the terrain (at most 128 cells a side, cells of at least 50 m) and its thickness and erosion return to the full grid by bilinear sampling; a run takes at most 50 000 steps (past that the fastest flow is limited — an approximation on fine, steep worlds), stops on cancel, and refuses nodata (fill it first): 1.6 s on an 8 km, 512² world (release). With the line in the middle of the relief the whole landscape ices over and valleys fill (an ice field: on 32–462 m hills with the line at 300 m, every cell above it iced and 69 % of those below 250 m, thickest in the valleys); with it near the summits only small caps form unless the accumulation area is large — alpine relief makes the long valley tongues. Unit test: on a 1 600 m cone with the line at 1 000 m the summit carries over 20 m of ice that flows below the line, the plain stays bare, the bed is lowered only under moving ice, and a line above the summit grows none; the bed is lowered only where ice lies and never below it; a 1 m-cell 4 000 m cone (thousands of tiny steps at full resolution) finishes in well under a second; a cancelled run and a NaN sample stop with an error. Not modelled: basal temperature (all ice is temperate), calving, moraines.

### Erode a 16k world: the gate pattern

Hydraulic erosion keeps ~40 bytes of state per cell, so a 16 384² world would need 10 GB of it — more than the 4 GiB budget. ADR-0005's answer is the gate: run the erosion chain at a coarser level of detail, publish it, and let the full-resolution chain read that layer back and add the fine detail. One graph, two evaluations:

```
$ jd new Big.jdproj --extent 163840 --resolution 16384 --seed 5
# coarse chain: noise → hydraulic (100 steps) → output `coarse`
# fine chain:   jd.input.layer {name: "coarse#lod2"} → add ← noise (300 m detail, ±4 m) → output `height`
$ jd --json op graph.evaluate --project Big.jdproj --params '{"lod":2,"outputs":["coarse"]}'
   hydraulic 4096²  11.2 s   peak 1.31 GB   publishes coarse#lod2
$ jd --json op graph.evaluate --project Big.jdproj --params '{"lod":0,"outputs":["height"]}'
   input.layer 1.3 s (resampled 4096² → 16384²), add 1.6 s, noise 3.6 s   peak 2.74 GB   publishes height
$ jd --json op graph.evaluate --project Big.jdproj --params '{"lod":0}'
   E_RESOURCE_MEMORY: evaluation needs an estimated 17408 MiB, over the project's 4096 MiB budget
```

`outputs` restricts an evaluation to the named output nodes and whatever feeds them (the pre-flight memory estimate is restricted the same way, which is why the third call is refused and the second admitted). `jd.input.layer@1` reads any layer the project has published — `coarse#lod2` is the coarse chain's output at lod 2 — and resamples it onto the current grid; the layer's content hash is part of the node's cache key, so re-running the coarse chain invalidates the fine one. The thermal node has a cheaper route for the same problem: `tile_px` erodes the full grid tile by tile with a halo of `iterations` cells (bit-identical to the whole field; 16k² × 10 steps in 2.35 GB).

### Timeline: keyframed parameters

```
$ jd op graph.set_param --project Mesa.jdproj --save --params '{"id":"<thermal id>","key":"iterations","value":{"keys":[[0,1],[1,300]]}}'
$ jd op graph.set_time  --project Mesa.jdproj --save --params '{"time":0.25}'      # journaled; graph.list reports `time`
$ jd --json op graph.evaluate --project Mesa.jdproj
time 0     thermal   39 ms  (1 step)     height hash b5ace71e…
time 0.25  thermal  309 ms  (76 steps)   height hash 85cb28e0…
time 0.5   thermal  585 ms  (150 steps)  height hash e3159c0e…
time 1     thermal 1142 ms  (300 steps)  height hash c3b5eeec…
```

Any node parameter can be written as `{"keys": [[t, value], …]}` with `t` in 0..1: the graph carries a `time` (journaled by `graph.set_time`, so it is undoable and saved with the project) and every keyed parameter resolves there before the node runs — numbers interpolate linearly between the neighbouring keys (integers stay integral, values clamp beyond the first and last key), strings and other values step to the last key at or before `time`. The content hash sees the resolved values, so each time position caches on its own and scrubbing back is free. Keyframes are validated at every key when they are set (`graph.set_param` refuses `{"keys": [[0, 10], [1, "many"]]}` with `E_INPUT_INVALID`), and `time` outside 0..1 is refused. This is VUE's animated heightfield terrains as a graph feature (`docs/research/vue-features.md`): erosion steps, sea level, wind speed or snow line can all be keyed, and a sequence of `set_time` + evaluate + export renders the frames. The desktop has the slider and the `t:v, t:v` field syntax (desktop guide, "Timeline"). Not yet: easing curves, exporting a frame sequence in one call.

**Frame sequences.** `timeline.export` evaluates the graph at evenly spaced times and writes one heightmap per frame without touching the project's own `time` or journal — the input for a video, a flipbook, or an engine that streams terrain states:

```
$ jd --json new Dunes.jdproj --extent 2560 --resolution 256 --seed 3                     # desert plain: feature 1200 m, 3 octaves, 0..40 m
$ jd op graph.add_node --project Dunes.jdproj --save --params '{"kind":"jd.erosion.aeolian@1","params":{"iterations":{"keys":[[0,1],[1,300]]}}}'
# noise → aeolian → height
$ jd --json op timeline.export --project Dunes.jdproj --params '{"frames":24,"dir":"dunes","format":"png16"}'
{"status":"ok","result":{"dir":".../exports/dunes","range_m":[-75.18,92.25],"duration_ms":286819,"frames":[
  {"time":0.0,  "file":"height_0000.png","min":0.35,  "max":41.5, "mean":19.96},
  {"time":0.522,"file":"height_0012.png","min":-63.81,"max":76.96,"mean":19.96}, …
  {"time":1.0,  "file":"height_0023.png","min":-75.18,"max":92.25,"mean":19.96}]}}
$ ffmpeg -framerate 8 -i Dunes.jdproj/exports/dunes/height_%04d.png -vf format=gray -pix_fmt yuv420p timeline-dunes.mp4
```

**Video:** [`videos/timeline-dunes.mp4`](videos/timeline-dunes.mp4) (3 s, 24 frames, 768²) — the 16-bit frames above as a greyscale clip: a flat plain at `t = 0` grows transverse dunes across the westerly wind as the keyed `iterations` climb to 300.

Quantised formats share one `range_m` over the whole sequence (the report's `range_m`; pass your own to pin it), so frames do not flicker as each one's min/max moves — the mean stays at 19.96 m because Werner's slabs only move sand. The frames carry the usual `.jd-height.json` sidecars. The 24 frames took 287 s at 256²: every frame is a fresh evaluation at its own time (the cache keys on time), and a 300-step aeolian run is the cost of the last ones — export at a higher `lod` while composing, full resolution once. Memory: the frames are held until the shared range is known, so `frames × field` must fit the project's memory budget (`E_RESOURCE_MEMORY` otherwise).

### Strata: mesas, buttes and stepped canyon walls

```
$ jd --json new Mesa.jdproj --extent 2048 --resolution 256 --seed 11            # noise 0..300 m, feature 1000 m, 3 octaves
$ jd op graph.add_node --project Mesa.jdproj --save --params '{"kind":"jd.filter.terrace@1","params":{"step_m":60,"softness":0.05}}'
$ jd op graph.add_node --project Mesa.jdproj --save --params '{"kind":"jd.terrain.strata@1","params":{"layer_m":60,"hard_fraction":0.3,"warp_m":2}}'
$ jd op graph.add_node --project Mesa.jdproj --save --params '{"kind":"jd.erosion.thermal@1","params":{"talus_deg":34,"iterations":200,"rate":0.2}}'
$ jd op graph.add_node --project Mesa.jdproj --save --params '{"kind":"jd.erosion.stream_power@1","params":{"k":0.0008,"m":0.5,"iterations":40}}'
# noise → terrace → strata.in; terrace → thermal.in, strata.hardness → thermal.hardness; thermal → stream_power.in, strata.hardness → stream_power.hardness
strata 47 ms · thermal 771 ms · stream power 1 751 ms (256²)
faces steeper than 30° / 45° / 60°:  terraced input 10.1 / 9.5 / 8.7 %   with strata 24.6 / 14.6 / 9.1 %   same erosion without strata 54.3 / 0.05 / 0.0 %
```

![Blender render of the strata result: flat-topped mesas with caprock cliffs and fluted talus aprons below each step](images/cli-mesa-strata.png)
![The same terrace and erosion without the hardness input: every riser slumped to the 34° talus angle](images/cli-mesa-plain.png)

`jd.terrain.strata@1` writes a 0..1 hardness field from the height: beds of `layer_m` alternate a hard cap (`hard_fraction` of each cycle, hardness `hard`) and a soft bed (`soft`), with `transition` wide edges, tilted by `dip_deg` towards `dip_azimuth_deg` and undulating by `warp_m` (seeded). The thermal, stream-power and hydraulic nodes take it on their optional `hardness` input: hard rock holds an 88° face and sheds at a tenth of the rate, its stream-power erodibility `k` and its hydraulic dissolving rate drop to a tenth, so the cap keeps the cliff while the shale below it slumps into talus — mesas, buttes, stepped canyon walls, the VUE "strata" filter done as a simulation input. The field is a property of the rock at the *current* surface, so for deep cuts re-evaluate it between erosion passes (strata → erode → strata → erode). Rendered in Blender 5.2 from the GLB exports with `scripts/blender/render_glb.py`; slope shares from `scripts/blender/slope_stats.py` (face normals).

### Karst sinkholes (desert and limestone plains)

```
$ jd --json new Desert.jdproj --extent 4096 --resolution 256 --seed 3
$ jd op graph.set_param --project Desert.jdproj --save --params '{"id":"<noise id>","key":"height_range_m","value":[0,60]}'      # a low-relief plain (also feature_size_m 2500, octaves 4)
$ jd op graph.add_node --project Desert.jdproj --save --params '{"kind":"jd.erosion.karst@1","params":{"seed":1,"density_per_km2":2,"radius_m":[40,120],"depth_m":[4,18],"max_slope_deg":5,"min_spacing_m":200,"profile":"collapse"}}'
$ jd op graph.add_node --project Desert.jdproj --save --params '{"kind":"jd.output.height@1","params":{"layer":"sinkholes"}}'
# noise.out → karst.in; karst.out → height output; karst.sinkholes → sinkholes output
karst node 102 ms (256²)   height min −7.9 (a pit floor)  max 55.9  mean 29.3     sinkholes mask mean 0.025 (2.5 % of the plain is pit floor, ~45 pits)
```

![Sinkhole floor mask on the 4 km desert plain: white discs of 40–120 m radius, at least 200 m apart](images/cli-karst-sinkholes.png) ![The carved height map: the same pits as dark dips in the low-relief plain](images/cli-karst-height.png)

`jd.erosion.karst@1` places dolines where soluble rock dissolves: a seeded stream proposes cells, each accepted when the ground is gentler than `max_slope_deg`, the optional `soluble` mask (0..1) allows it, and it keeps `min_spacing_m` from every accepted centre; `density_per_km2` is counted against the *eligible* area, so steep ground never dilutes it. Each sinkhole draws its radius and depth from the given ranges and is carved as a smooth subsidence `bowl` (raised cosine) or a steep-rimmed `collapse` pit with a flat floor; overlapping pits take the deeper cut. The `sinkholes` output is 1 at the floors and fades to 0 at the rims — colour by it, scatter rubble from it, or mask a material. Same seed, same holes. **Underground drainage:** feed the `sinkholes` mask to the new `drains` input of `jd.hydrology.fill@1` and `jd.hydrology.rivers@1` — cells above 0.5 become outlets like the map edge, so water that reaches a doline leaves the surface: no lake forms in it, nothing spills past it, and a wadi that runs into a swallow hole ends there. Not modelled: caves, doline chains along joints.

### Yardangs: wind abrasion

```
$ jd --json new Yardang.jdproj --extent 2048 --resolution 256 --seed 5        # ridged noise 0..80 m, feature 600 m, 4 octaves
$ jd op graph.add_node --project Yardang.jdproj --save --params '{"kind":"jd.erosion.yardang@1","params":{"iterations":300,"wind_azimuth_deg":270,"rate_m":0.05}}'
# noise.out → yardang.in; yardang.out → height output (noise.out → a `before` output to compare)
yardang node 1 650 ms (256² × 300 steps)      mean height 41.4 → 37.5 m (the dust leaves the field)
sloping faces that face west (into the wind) / east:  before 17.5 % / 17.5 %   after 7.5 % / 11.9 %   (faces > 30°: 25.4 % → 14.0 %)
```

![Blender render before abrasion: symmetric ridged noise](images/cli-yardang-before.png)
![Blender render after 300 steps of westerly abrasion: the spiky ridges smoothed and drawn out west → east along the wind, seen from the south-east](images/cli-yardang-after.png)

`jd.erosion.yardang@1` is the rock-cutting counterpart of the sand-moving aeolian node: each step a cell that meets the wind (higher than its upwind neighbour, normalised by `ref_slope_deg`) loses up to `rate_m`, unless a higher cell upwind within `shelter_m` shadows it (line of sight steeper than `shadow_deg`, Werner's 15°); the lee never erodes, so ridges streamline along the wind. The optional `hardness` input (strata) lets caprock keels survive at a tenth of the rate. The west-facing share of sloping faces halving while the east-facing share falls less is the asymmetry a yardang field has; mass is not conserved (dust). Not modelled: lateral undercutting, fractional wind directions (the azimuth snaps to 45°), sand supply feedback.

### Playas and wadis from the nodes you have

```
$ jd op graph.add_node --project Desert.jdproj --save --params '{"kind":"jd.hydrology.fill@1","params":{"epsilon_m":0.01}}'          # karst.out → fill.in
$ jd op graph.add_node --project Desert.jdproj --save --params '{"kind":"jd.hydrology.rivers@1","params":{"threshold":0.4,"depth_m":3,"method":"dinf"}}'   # karst.out → rivers.in
# fill.out → `playa_floor`, fill.lakes → `playa`; rivers.rivers → `wadi`, rivers.out → `wadi_floor`
fill 106 ms · rivers 158 ms (256²)
playa        depth of standing water 0..24.7 m, mean 0.68 m   (the sinkholes and every closed hollow of the plain, filled level)
playa_floor  min 11.1 m (the plain's lowest floor is now a flat pan), max 55.9
wadi         0..0.92, mean 0.011   (1 % of the plain is an ephemeral channel at this threshold; `depth_m` 3 cuts the bed)
```

![Playa mask: every closed basin of the desert plain filled level — the sinkholes read as bright discs, the broad hollows as soft blobs](images/cli-desert-playa.png) ![Wadi mask: a sparse dendritic network of ephemeral channels across the plain](images/cli-desert-wadi.png)

```
# karst.sinkholes → fill.drains and → rivers.drains on the same plain (256², karst 6/km²):
playa  depth max 14.9 → 6.9 m, mean 0.78 → 0.17 m     (the dolines no longer pond; only hollows without a swallow hole fill)
salt   crust ≥ 0.5 m: 20.4 % → 7.4 % of the plain
wadi   mask mean 1.08 % → 0.69 %                        (streams sink into the dolines instead of running on)
fill 107 ms · rivers 159 ms
```

Two desert landforms need no new node. A **playa** (salt pan) is a closed basin whose floods evaporate: `jd.hydrology.fill@1` levels every closed hollow — on this plain that is each sinkhole and the broad low ground between the dunes — and its `lakes` output is the depth of water that would stand there, so `lakes > 0` is the evaporite floor and `out` the flat pan surface; give it a bright, rough salt material through a biome rule on that mask. A **wadi** (arroyo) is a channel that only runs in flash floods: `jd.hydrology.rivers@1` with a low `threshold` and a shallow `depth_m` on the plain cuts the braided, sparse network above, and `method: dinf` keeps it from locking to the grid. Both are static: no flood timing, no salt crust growth.

### Desert materials: a biome rule set

```
$ jd op graph.add_node --project Desert.jdproj --save --params '{"kind":"jd.analysis.slope@1"}'                                  # karst.out → slope.in
$ jd op graph.add_node --project Desert.jdproj --save --params '{"kind":"jd.hydrology.wetness@1","params":{"method":"mfd"}}'    # karst.out → wetness.in
$ jd op graph.add_node --project Desert.jdproj --save --params '{"kind":"jd.biome.classify@1","params":{"rules":[
    {"name":"wadi gravel","wetness":[0.75,1.01]},
    {"name":"sand sheet","slope":[0,0.06]},
    {"name":"reg (desert pavement)","slope":[0.06,0.2]},
    {"name":"varnished rock","slope":[0.2,1.01]}]}}'
# karst.out → classify.height; slope.out → classify.slope; wetness.out → classify.wetness; classify.biome → `desert_biome`
classify 59 ms (256²)   shares: wadi gravel 0.3 %  sand sheet 95.8 %  reg 2.9 %  varnished rock 1.1 %   (jd.mask.class@1 ids 1..4)
```

![Desert biome class map: a sand-sheet plain with reg rims and varnished rock on the steep sinkhole walls, wadi gravel along the channels](images/cli-desert-biome.png)

The desert surfaces fall out of the same rule engine as the temperate biomes: the wettest cells (the wadi beds, MFD-routed so the index reads as moisture) take gravel first, then slope sorts the rest into sand sheet, reg (the stone pavement that armours gently sloping desert ground) and varnished rock on anything steep — here the sinkhole walls and dune slip faces. Each class is a `jd.mask.class@1` mask for materials and scatter.

**Salt crust on the playa floors.** The classify node also takes a free `mask` input and a `mask` band per rule — any 0..1 field: a painted mask, a corridor, or here the standing-water depth of the fill node, so evaporite floors become a class of their own:

```
$ jd op graph.set_param --project Salt.jdproj --save --params '{"id":"<classify>","key":"rules","value":[
    {"name":"salt crust","mask":[0.5,1e9]},
    {"name":"sand sheet","slope":[0,0.06]},
    {"name":"reg (desert pavement)","slope":[0.06,0.2]},
    {"name":"varnished rock","slope":[0.2,1.01]}]}'
# fill.lakes → classify.mask (fill.out → classify.height, slope.out → classify.slope); jd.mask.class@1 id 1 → `salt`
Desert plain 256² (2.56 km, karst 6/km², fill): playa depth 0..14.9 m, mean 0.78 m
salt crust  playa ≥ 0.05 m: 23.6 %   ≥ 0.5 m: 20.4 %   ≥ 1 m: 17.7 % of the plain   (471 ms per evaluation)
mask port unwired: 0.0 % — a rule with a `mask` band never matches without the input, like `slope` and `wetness`
```

![Salt-crust mask of the desert plain: broad white pans where the filled hollows stand deeper than half a metre, small discs on the sinkhole floors](images/cli-desert-salt.png)

The pans are large because `fill` levels every closed hollow of a noisy plain, not only the sinkholes; raise the band's lower bound to keep the deep basins only, or feed the `sinkholes` mask of the karst node instead for crusts on the dolines alone.

### Snow cover

```
$ jd op graph.add_node --project Bio.jdproj --save --params '{"kind":"jd.climate.snow@1","params":{"snow_line_m":700,"transition_m":120,"wind_azimuth_deg":270,"wind_strength":0.7}}'
$ jd op graph.add_node --project Bio.jdproj --save --params '{"kind":"jd.output.height@1","params":{"layer":"snow"}}'
# land source → snow.in; snow.snow → the output
land          min 51.978  max 1085.047  mean 567.398
snow_default  min 0.0     max 0.999     mean 0.038      (snow_line_m 800, transition 150, sun from the south at 0.5)
snow_windy    min 0.0     max 0.995     mean 0.041      (snow line 700 ± 120, west wind scouring at 0.7)
```

`jd.climate.snow@1` is a static cover mask from the height layer alone — the heightfield form of the snow-distribution literature (`docs/research/materials-geomorphology.md`): a smooth band around `snow_line_m` (half cover at the line, `transition_m` wide), retention falling linearly to zero at `max_slope_deg` (cliffs hold nothing), slopes whose downslope direction faces `sun_azimuth_deg` losing up to `sun_strength` of their cover, and slopes facing into `wind_azimuth_deg` scoured by up to `wind_strength`. Directional terms fade in with the gradient so flat ground never flickers. The mask is 0..1 like `rivers` or a class mask: colour the viewport by it, scatter from it, or feed it to biome rules via `jd.mask.class@1`-style multiplies. On the 5 120 m / 512² biome world the node takes 67 ms; coverage 3.8 % (default) → 4.1 % with the lower, wind-scoured line (the west wind strips the west-facing flanks and leaves more on the lee). Not modelled: sky visibility, melt over time, drifting — see the research notes for the next terms.

### Orographic rain: windward slopes wet, the lee in a rain shadow

```
$ jd new Rain.jdproj --extent 51200 --resolution 256 --seed 11         # 200 m cells; noise set to ridged 200..2800 m, feature 14 km
$ jd op graph.add_node --project Rain.jdproj --save --params '{"kind":"jd.climate.rain@1","params":{}}'   # wind unset → the world's westerly
# noise.out → rain.in; rain.rain → `rain`, rain.moisture → `moisture`
$ jd --json op graph.evaluate --project Rain.jdproj            # jd.climate.rain@1 100 ms (256²)
rain      min 0.027  max 1.0    mean 0.056     (0..1, the 99th percentile at 1)
moisture  min 0.449  max 0.998  mean 0.747     (relative humidity of the air leaving each cell)
$ jd export heightmap --project Rain.jdproj --layer rain --format png16 rain.png
```

![Three panels: the ridged height field; the rain mask with the saturated west edge bright and the interior sparse; the relative humidity falling from white at the upwind edge to grey in the lees](images/cli-rain.png)

`jd.climate.rain@1` is a one-sweep Smith–Barstad-style model: saturated air holds less water the higher it goes (`exp(-h / moisture_scale_m)`, 2 500 m by default), so as a column of air is carried cell to cell along the wind it condenses whatever exceeds the local capacity as rain, drizzles a steady share over flat ground (`base_per_km`), and re-moistens towards saturation over `recovery_km` (40 km — the length of a rain shadow). Descending air rains nothing because its capacity grows, which is why only crests higher than everything upwind of them catch rain and the hills behind a range stay dry until the air has recovered. The wind is the world's (`project.set_settings {wind}`) unless the node sets `wind_azimuth_deg`; unit test: a ridge on a plain under a westerly, then an easterly. `temperature_c` (12 °C at sea level, lapsed by `lapse_c_per_km`) splits the precipitation: where the local air is colder than `snow_below_c` it leaves on the `snowfall` output instead of `rain` — key the temperature over the timeline and the snow line walks down the ridge in winter (unit test: a 1 500 m crest stays rain at 12 °C and snows at 2 °C while the plain still rains; rain + snowfall is the same total). Not modelled: winds off the 8 compass directions (the sweep rounds the wind to a neighbour, hence the row-wise streaks).

```
$ jd op graph.set_param --project Ridge.jdproj --save --params '{"id":"<rain>","key":"delay_km","value":20}'     # a 2.4 km ridge, 100 m cells, westerly, 30 °C
jd.climate.rain@1  107 ms (512²; 106 ms without the delay)
rain   delay 0: max 1  mean 0.127        delay 20 km: max 1  mean 0.406
```

![Three panels: the ridge, the rain mask without delay (a bright band on the windward face only) and with a 20 km delay (a fainter face band, the crest wet, a broad band fading across the lee)](images/cli-rain-delay.png)

`delay_km` is the advection delay of Smith & Barstad's model: condensed water does not fall where it forms — it needs the cloud's conversion and fallout times, ~2 000 s, so a 10 m/s wind carries it some 20 km first. A second scalar of cloud water rides the sweep and rains out by 1 − e^(−step / delay_km) per step; with the default 0 everything falls at once as before. On the ridge above the undelayed rain is confined to the windward face and the lee is bone dry; with 20 km the peak moves from the lower face up to the crest and the rain spills across the lee, fading over the delay length (unit test on a 2 km ridge: the peak moves at least 10 cells downwind and the lee gets more than a tenth of the mask). Cloud carried into descending air keeps falling rather than re-evaporating, cloud still airborne at the downwind edge leaves with the air (so a delay as long as the world loses rain), and the crest's share still turns to snow below `snow_below_c` — at the default 12 °C the top of a 2.4 km ridge is snow, which is why this figure uses 30 °C air.

**Feeding erosion.** The hydraulic node takes the mask on its `rain` port and scales `rain_rate` per cell (and a `drains` mask — a sea or river-mouth layer, > 0.5 — lets water and its sediment leave the field there instead of ponding against the closed boundary; unit test: the water budget drops by over 10 % with the south row as a mouth, on the CPU and the GPU alike) — the same 100-step run twice on the world above, once with the port wired and once without:

```
# rain.rain → hydraulic.rain  (and a second hydraulic node without it)
water_orographic  mean 0.0013  max 0.66   (water depth, m)
water_uniform     mean 0.0236  max 3.72
```

5.5 % of the water for a mask whose mean is 0.056: rivers run where it rains. Biome rules take the same mask through `jd.biome.classify@1`'s `mask` input.

**A soil layer on the rock.** Wire a thickness field into the hydraulic node's `soil` port — a constant from `jd.math.remap@1`, a mask from the biome rules, the `soil` output of an earlier run — and the material stack has two layers: the flow picks up loose soil at the full dissolving rate before it touches the rock underneath (which keeps its `hardness` rate), every deposit and every settling of an over-loaded flow lands on the soil, and the layer comes back as the `soil` output. Without the port the layer rule is off: the node's numbers are exactly what they were (saved projects keep theirs) and the `soil` output simply records the deposits. Both engines carry the layer (the GPU keeps it in the spare lane of its state vector; parity test under 1e-3 m).

```
$ jd op graph.connect --project Soil.jdproj --save --params '{"from":"<remap 1.5>","from_port":"out","to":"<hydraulic>","to_port":"soil"}'
jd.erosion.hydraulic@1  2.6 s (128², 2000 steps, hardness 1, dissolve_k 0.05 — rate-limited so the layer shows)
cut (out − in)   bare rock: min −3.66 max +10.8 mean −0.124 m      with 1.5 m of soil: min −1.60 max +11.2 mean −0.143 m
soil             bare rock: deposits only, mean 0.05 m             with the layer: 0 … 12.7 m, mean 1.36 m
```

![Four panels: the height field, the height change on bare hard rock with dark gullies and bright deposits, the same with a soil layer showing fainter gullies, and the soil thickness afterwards](images/cli-soil.png)

The comparison needs a rate-limited run (a low `dissolve_k`): at the default rate even hard rock saturates the flow's carrying capacity within a step, so both runs cut the same amount and only the `soil` output tells them apart. Rate-limited, the layer changes the pattern: on bare rock lightly loaded water concentrates into gullies up to 3.7 m deep, while on a soil layer the flow loads up with loose material along its whole path and the gullies stay under 1.6 m — the hollows take the difference as deposits. Unit test: wherever the layer is not exhausted the terrain's change equals the layer's change cell by cell (the rock never moves), the layer is stripped on the slopes, and terrain + suspended sediment are conserved.

### Snowpack: a season that falls, drifts and melts

```
$ jd new Alps.jdproj --extent 5120 --resolution 256 --seed 11          # ridged noise 200..2800 m
$ jd op graph.add_node --project Alps.jdproj --save --params '{"kind":"jd.climate.snowpack@1","params":{"steps":60,"temperature_c":{"keys":[[0,-8],[1,14]]}}}'
# noise.out → snowpack.in; snowpack.cover → `snowcover`, snowpack.depth → `snowdepth`
t = 0    −8 °C at sea level   cover  9.8 %   depth max 1.90 m   (snow holds on the gentler ground; the ridges shed it)
t = 0.5  +3 °C                cover  9.7 %   depth max 1.90 m   (the lowlands are bare either way — too steep or too warm)
t = 1    +14 °C               cover  0.4 %   depth max 1.12 m   (only the 2 800 m summits, at −4 °C, keep a pack)
snowpack 180–210 ms per evaluation (256² × 60 steps)
$ jd --json op timeline.export --project Alps.jdproj --params '{"layer":"snowcover","frames":24,"dir":"snow","format":"png16","range_m":[0,1]}'
```

**Avalanches.** Two snowpack nodes on one 20 km fbm world (200–2800 m, 80 m cells, 60 steps, −5 °C), one with `avalanche_strength: 0`:

```
depth_still  min 0  max 3.50 m   mean 0.520 m     298 ms
depth_slid   min 0  max 14.85 m  mean 0.520 m     692 ms   (the default: slopes > 38° slide half their snow per step)
```

![Three panels: the height field; the still snow depth, thinner on steep ground; the avalanched depth with the steep flanks bare and the hollows below them bright](images/cli-snow-avalanche.png)

**Video:** [`videos/snowpack-melt.mp4`](videos/snowpack-melt.mp4) (3 s, 24 frames, 768²) — the cover frames as a greyscale clip: the keyed `temperature_c` warms the season from −8 °C to +14 °C and the pack retreats to the summits.

`jd.climate.snowpack@1` is the time-stepped sibling of the static cover mask: every step snow falls (`accumulation_m`) where the local air is colder than +1 °C and holds in proportion to the slope (nothing above `max_slope_deg`), a degree-day melt (`melt_m_per_c` per degree above freezing) follows the lapse rate (`lapse_c_per_km`) and the sun (`sun_strength` × 5 °C on sun-facing slopes), and the wind drifts a share (`wind_strength`) of every windward face's snow one cell downwind — so lee slopes end up deeper (unit test: a north–south ridge under a westerly); slopes steeper than `avalanche_slope_deg` (38°) slide `avalanche_strength` (0.5) of their snow to the lowest neighbouring snow surface each step, so steep faces stay thin and cones build at their foot (unit test: a 45° face empties to under a third of its still depth, the foot holds 1.5× the plain, mass unchanged). `albedo` (0.4) is the feedback that makes a deep pack outlast a dusting: a full cover reflects that share of the melt energy away (unit test: at +0.9 °C, where it both snows and melts, albedo 0.8 keeps over 10 % more snow than albedo 0). `depth` is metres of snow, `cover` is 0..1 at `cover_depth_m`. The wind is the world's unless the node sets its own. Not modelled: snow density (ponytail).

### Rockfall debris: talus aprons and boulder fields

```
$ jd new Mesa.jdproj --extent 1024 --resolution 512 --seed 5        # noise 0..160 m, feature 900 m
$ jd op graph.add_node --project Mesa.jdproj --save --params '{"kind":"jd.filter.terrace@1","params":{"step_m":40,"softness":0.05}}'
$ jd op graph.add_node --project Mesa.jdproj --save --params '{"kind":"jd.erosion.debris@1","params":{}}'
# noise.out → terrace.in → debris.in; debris.out → height; debris.debris → `debris`; debris.size → `size`
jd.erosion.debris@1  278 ms (512², 2 m cells, defaults)
height  mean 55.771 m before and after (mass conserved)    deposits up to 6.8 m, cliffs lowered 0.5 m
debris  cover 0..1, mean 0.043 (29 748 cells hold blocks)   size  0.3..3 m where blocks rest
$ jd op terrain.scatter --project Mesa.jdproj --params '{"mask":"debris","height":"height","path":"boulders.glb","rock":{},"spacing_m":3,"jitter":1,"seed":1}'
count 5005   (boulders.glb, 229 KB, one generated rock instanced)
```

![Three panels: terraced mesas with 40 m cliffs; the same after the debris node, with dotted aprons of blocks at every cliff foot; the mean block size per cell, coloured blue (0.3 m) to red (3 m)](images/cli-debris.png)

`jd.erosion.debris@1` is World Creator's Debris layer done as a run-out model. Every cell steeper than `source_slope_deg` (45°) sheds `release_m` of rock (times the optional 0..1 `source` mask) as `blocks_per_cell` seeded blocks between `size_min_m` and `size_max_m`. A block rolls downhill while the ground ahead is steeper than the angle of repose (`repose_deg`, 35°) or the line back to its cliff is still steeper than its reach angle (`reach_deg`, 30°, the Fahrböschung of Heim and the shadow angle of Evans & Hungr). With `sorting` the smallest blocks stop at the repose angle and only the largest use the full reach, so boulders run out past the scree. Blocks deposit where they stop, and later blocks roll over earlier ones, so cones build up. Use `debris` as the `mask` of `terrain.scatter` with `rock` set to place boulders. The `size` layer records the mean block size per cell for materials or an engine's own scatter; `terrain.scatter` does not read it yet. Sources, references and measurements: `docs/research/simulation-debris-lava.md`. Not modelled: bouncing, fragmentation and a ballistic leg off overhangs.

### Lava flows: vents, cooling and new ground

```
$ jd new Etna.jdproj --extent 12650 --resolution 1024
$ jd op geo.fetch_dem --project Etna.jdproj --save --params '{"center":[15.03,37.738],"radius_m":5000,"res_m":20}'
# set crs EPSG:3857 + origin, import the DEM (see "A terrain from the real world"), then:
$ jd op graph.add_node --project Etna.jdproj --save --params '{"kind":"jd.volcanic.lava@1","params":{"vents":[{"at":[3528,7248],"rate_m3_s":30}],"eruption_s":86400,"duration_s":86400}}'
# dem.out → lava.in; lava.out → height; lava.lava → `lava`; lava.heat → `heat`
duration_s 86400 (end of eruption)   68 s debug build   lava max 11.2 m   heat max 1.0 (molten)
duration_s 129600 (12 h later)       71 s               lava max 12.2 m   heat max 0.1 (nearly all frozen)
volume on the ground = 2.592·10⁶ m³ = 30 m³/s × 24 h
```

![Two panels of the Etna DEM: a glowing orange lava tongue running east-south-east from a vent on the south-east flank at the end of the eruption, and the same tongue 12 hours later as dark frozen basalt](images/cli-lava.png)

`jd.volcanic.lava@1` is the MAGFLOW / GPUFLOW cellular automaton. `vents` sit in layer metres with an effusion rate in m³/s; with no vents, one vent opens on the highest cell. Lava moves to every neighbour whose lava surface is lower, at the steady-state rate of a Bingham fluid on a slope: no flow until the lava is thicker than the critical thickness its yield strength allows. It cools by radiation with a temperature-dependent emissivity, and its viscosity and yield strength rise as it cools. Below `solid_temp_k` it freezes into new ground, which later lava flows over. Defaults are Etna basalt (2600 kg/m³, 1360 K at the vent, 1143 K solidus). Key `duration_s` on the timeline to watch a flow advance and freeze, and feed `heat` to an emissive material for the glow.

Two things to know:

- **Cell size changes the run-out.** The same eruption runs about 1.1 km at 25 m cells and 2.9 km at 12 m cells. Evaluate lava at the resolution you export, not at a coarse preview level.
- **`cooling` defaults to 0.3.** A flow radiates from a crust cooler than its core. Radiating at the full core temperature froze this eruption into a 70 m tower. Raise it for short, thick flows and lower it for long, thin ones.

Fine cells force short steps (a vent adds at most 0.25 m a step, a cell sheds at most a quarter of its lava), so the 12-hour default eruption cannot finish within `max_steps` on cells finer than about 30 m. Such a run is not lost: it runs at full resolution first, exactly as before — a run that finishes is bit-for-bit unchanged — and only when it falls short it runs again on a grid coarsened by about the square root of the shortfall (round after round, never below 8 cells a side), and brought back onto the full grid: the coarse lava surface (its ground plus lava) is sampled bilinear and the lava fills the full-resolution terrain up to it — deeper in a gully, none on a ridge standing above it, only where the coarse run had lava — scaled to the coarse run's volume (filling up to the surface alone held 36 % more on hills), the glow following. The node logs it (`lava: … simulated on 16 m cells (4× coarser) …`; the result's `coarsened`). Its cost: the full-resolution attempt (what used to fail), then rounds of a quarter of the cells or fewer — together about a third more. With `duration_s` keyed on the timeline, the frames whose run finishes at full resolution stay as they are and the later ones coarsen, so the flow's look can change between those frames; raise `max_steps` (or key a shorter run) to keep one grid throughout. Measured with the node added bare (the desktop's Add): 10 m cells finish in 11 s, 8 m in 17 s, 4 m on 1024² in 24 s, 2 m on 1024² in 41 s (most of it the full-resolution attempt) — all of which used to fail; the one-click Lava (30 minutes) and explicit short eruptions give identical layers before and after (content hashes compared). A flow even the coarsest grid cannot finish fails as before, with the simulated time it reached and what to change. Unit test: a finishing run equals the single full-grid run bit for bit; on a corrugated 2 m-cell cone a run that stops at 150 of 3 600 s finishes coarsened, with lava at the vent, more of it in the troughs than on the crests beside them, and the coarse run's volume within 2 %; a one-step budget keeps the error (naming the coarsest grid tried). A registry test evaluates bare lava on 10 m cells. Sources, the changes we made to the published model and every measurement: `docs/research/simulation-debris-lava.md`.

### Export for Unity or Unreal

```
$ jd --json op terrain.export_profile --project Bio.jdproj --params '{"profile":"unreal","dir":"unreal","layer":"land","masks":["forest"]}'
{"op":"terrain.export_profile","status":"ok","result":{"profile":"unreal","dir":".../exports/unreal",
  "files":["heightmap.png","heightmap.png.jd-height.json","weight_forest.png","README.md"],"size_px":[512,512],
  "settings":{"min_m":51.98,"max_m":1085.05,"unreal_z_scale":201.771,"unreal_location_z_cm":56851.2}},
  "warnings":[{"code":"W_ENGINE_SIZE","message":"Unreal's recommended overall resolutions are 127/253/505/1009/2017/4033/8129; this is 512×512 — …"}]}
$ jd op terrain.export_profile --project Bio.jdproj --params '{"profile":"unity","dir":"unity","layer":"land","masks":["forest"]}'
```

**Detail tiles: grain that repeats.**

```
$ jd --json op terrain.textures --project Bio.jdproj --params '{"layer":"height","max_px":1024,"materials":[{"mask":"mask_rock","albedo":[0.45,0.42,0.38],"roughness":0.85,"detail":{"tile_m":6,"bump":0.8,"contrast":0.45,"seed":7}}]}'
{"width": 512, "height": 512, "albedo_png_base64": "…", "normal_png_base64": "…", "roughness_png_base64": "…",
 "details": [{"layer": 0, "mask": "mask_rock", "tile_m": 6.0, "px": 512, "albedo_png_base64": "…", "normal_png_base64": "…"}], "detail_weights_png_base64": "…"}
$ jd op terrain.export_profile --project Bio.jdproj --params '{"profile":"unity","dir":"unity","layer":"height","materials":[…the same stack…]}'
exports/unity/  heightmap.r16  weight_mask_rock.png  detail_mask_rock_albedo.png  detail_mask_rock_normal.png  materials.json  README.md
```

A material layer's `detail` gives it grain: a seeded, seamless 512² tile (`px`) of fractal value noise — the layer's colour darkened and lightened by `contrast`, and a tangent-space normal tile whose slopes `bump` scales — meant to repeat every `tile_m` metres. It reaches every consumer the same way. The macro maps and the GLB carry it baked by **world position** (the albedo is modulated and the normal map's slope gets the tile's at each texel, so a 2048-texel map over 5 km shows the grain at the map's resolution — macro scale only); `terrain.textures` returns the tiles themselves plus `detail_weights` (the first four detail layers' masks packed RGBA) so a viewer can repeat them at full frequency — the desktop viewport does, blending each tile by its mask on the WebGPU renderer; the Unity and Unreal profiles write `detail_<name>_albedo.png` / `detail_<name>_normal.png` with `tile_m` in `materials.json`, and the headless Unity importer builds a TerrainLayer per weightmap with the tiles as its diffuse and normal maps and `tileSize = tile_m` (verified on Unity 6000.4: two layers at 3 m and 6 m; Unreal 5.8 imports the four tiles as `TSF BGRA8` textures — assigning them to a Landscape layer material is the editor's job). Where a tile's grain lands differs by a flip between engines and the bake (image row 0 is the top for Unity's sampler and the south edge for ours); the look is the same. Not done: a texture library (the tile is procedural; a swatch from ambientCG or Poly Haven would replace the generator, not the plumbing), triplanar projection on cliffs, stochastic tiling.

**Image materials: texture sets.** Instead of (or beside) the procedural grain, a layer may carry `texture: {"albedo": "rock.png", "normal": "rock_n.png", "height": "rock_h.png", "roughness": "rock_r.png", "ao": "rock_ao.png", "metallic": …, "tile_m": 4, "px": 1024}` — tileable images in the project's `assets/` (import them with `project.import_asset`), repeated every `tile_m` metres; only the albedo is required. `normal_directx: true` flips a DirectX normal's green to OpenGL (Unreal, 3ds Max and CryEngine author DirectX; Blender and Unity OpenGL), `smoothness: true` reads the roughness file as smoothness (Unity's convention) and inverts it, and `height_from_albedo: true` derives a height from the albedo's luminance, stretched to the full range, when there is no height map (as Terrain3D's packer does — a stand-in for height-based blending). The albedo is sampled into the macro maps (`terrain.textures`, the GLB's base colour) by world position, so the terrain shows the photo texture at its true scale, and the set is written as the layer's tile for the engines, **channel-packed the way each one reads it**: Unity gets `detail_<name>_mask.png` beside the albedo and normal — the TerrainLayer mask map, R metallic, G ambient occlusion, B height, A smoothness, which URP/HDRP Terrain Lit reads (its height-based blending reads B) and the headless importer assigns; Unreal gets `detail_<name>_albedo_height.png` (A = height, for `LB_HeightBlend`) and `detail_<name>_orm.png` (R ambient occlusion, G roughness, B metallic). Missing maps default to mid height, the layer's roughness, open AO and no metal; the procedural grain packs its relief as the height. `detail` wins when both are given.

**Hiding the repeat.** A layer's `tiling: {"detile": 0.6, "macro_variation": 0.3, "macro_m": 0, "cliff": true}` (all off by default) makes its tile repeat less visibly: `detile` 0..1 blends two copies offset by slowly varying noise (Inigo Quilez's texture repetition, technique 3), `macro_variation` 0..1 varies the brightness by up to ±25 % over `macro_m` metres (0 = 50 × the tile), `cliff` projects the colour (and in Unreal the ORM) tile from the sides on steep ground — the normal tile stays top-down, since a side-projected one would need its axes turned to the face. Studio's viewport draws it; the Unreal profile's `materials.json` carries it and `jd_landscape_material.py` builds it into the Landscape material as Custom HLSL nodes. Out-of-range values are refused when the look is saved (`project.set_look`) and before an export writes anything.

**Placing by height and slope.** A row's `rule` places it automatically — `{"slope_deg": [35, 90]}` puts rock on steep ground, `{"height_m": [1800, 9000], "height_fade_m": 50}` snow above 1 800 m; both bands together multiply, and a row with a `mask` too stays inside it (a painted grass mask with `slope_deg: [0, 30]` never climbs a cliff — the slope filter a brush would otherwise need). Edges are soft over `height_fade_m` (10 m) and `slope_fade_deg` (5°); 0 makes them hard. Slope is the central-difference gradient of the height layer being baked or exported. The profiles name such a row `<mask>_rule` (`rule_<n>` without a mask, n its row) and write its weight as `weight_<name>.png`, so the engines paint what the viewport shows; reversed bands are refused when the look is saved. Unit tests: on a 45° ramp that levels off, the 35–90° band covers the ramp and not the flat, a 0–10 m height band with a 4 m fade is 1 at 5 m, ½ at 10 m and 0 at 13 m, and a hard edge cuts at the line; through the registry a rule row exports as `weight_rule_0.png` with some cells on and some off.

**Colours from a photograph.** `textures.palette {image, colors}` finds a photo's dominant colours (k-means on a 128-px copy, seeded at its luminance quantiles so the answer is always the same) and returns them dark to light with the share of the picture each covers — Gaea's Synth. With `layer`, it also returns one material row per colour on its own height band of that layer (dark low, light high; open-ended at the bottom and top, soft across a tenth of a band), ready for `project.set_look {materials}`: a terrain coloured like the landscape in the photo, which the auto rules, detail tiles and engine exports then treat as any other rows.

```
$ jd op textures.palette --project Hills.jdproj --params '{"image":"kilimanjaro.jpg","colors":5,"layer":"height"}'
# {"stops":[{"srgb":[0.21,0.24,0.15],"share":0.31}, …], "materials":[{"albedo":[…],"rule":{"height_m":[…]}}, …]}
```

Unit tests: an image a third dark green and two thirds sand gives those two colours in that order with a third's share, the same both times; through the registry a three-colour photo gives three stops dark to light and rows the look accepts.

**Tint and wet ground.** A layer with `"blend": "multiply"` does not cover what lies beneath; it multiplies it — the colour by lerp(1, its `albedo`, mask) and the roughness by lerp(1, its `roughness`, mask). A coloured multiply is a tint (Terrain3D's colour map); a grey one with a low roughness is **wet ground**: wet soil and sand reflect about half the light they do dry (sand 0.182 → 0.091, Ångström's measurements via Lekner & Dorf 1988) and turn glossy. sRGB colours multiply as their linear values do, so halving the reflectance is an `albedo` of 0.5^(1/2.2) ≈ **0.73**; roughness 0.4 is our pick for the gloss (not measured). Multiply layers are flat colours (no `detail` or `texture`), do not hide a layer's glow, and follow the stack: a later replace layer covers an earlier tint by its weight. Without a mask a multiply layer tints everywhere. An export refuses a multiply row whose mask also names a paint (replace) row, since engines name layers by it — publish the mask under its own name. The mask usually comes from `jd.hydrology.wet_ground@1`: give it the terrain (`in`) and a `water` depth layer (the rivers node's `water`, `lakes` from the fill node, the sea's `depth`, wetland water) and it returns 1 under the water, fading to 0 over `reach_m` (15 m) along the ground from the edge and over `rise_m` (1 m: the capillary fringe of sand and silt; more in clay) above the nearest water's surface, so a high bank beside a river stays dry. A painted mask works the same way.

```
$ jd op graph.add_node --project Rivers.jdproj --save --params '{"kind":"jd.hydrology.wet_ground@1","params":{"reach_m":40,"rise_m":2}}'   # rivers.out → in, rivers.water → water, → output `wet`
$ jd op project.set_look --project Rivers.jdproj --params '{"materials":[{"mask":"rivers","albedo":[0.45,0.40,0.32],"roughness":0.8},{"mask":"wet","albedo":[0.73,0.73,0.73],"roughness":0.4,"blend":"multiply"}]}'
```

Where it goes: the viewport and the GLB bake it into their maps (the viewport's detail tiles, which replace the baked colour, take a `multiply_png_base64` map from `terrain.textures` so they darken too); the engine profiles write the mask as `multiply_<name>.png` (not a `weight_` file: engines normalise weightmaps against each other, and wetness sits on top of them all) with `"blend": "multiply"` in `materials.json`. Unreal: `jd_landscape_material.py` multiplies the blended colour and roughness by a `LandscapeLayerSample` of a Non Weight-Blended layer of that name. Unity: no terrain shader multiplies, so the importer leaves it out and warns. Unit tests: a 0.5 multiply halves the colour and roughness over a red layer and the base ramp and refuses a detail; beside a 1 m-deep river the ground is fully wet at the edge, half wet 3 m out with a 6 m reach and dry beyond it, and ground 3 m above the water stays dry. UI and engine checks: the Studio materials window test ticks **multiply** on a row and back; a detail-tile render with a grey multiply map comes out darker; on a 512² river project the Unreal check finds the base colour's Multiply over the layer blend and compiles it, and the Unity check imports one terrain layer and warns about `wet`.

**Packing on its own.** `textures.pack {texture, name, dir, roughness}` writes the same packs for any set without a project export — `<name>_albedo_height.png` + `<name>_normal_roughness.png` (Terrain3D's two files), `<name>_mask.png` (Unity), `<name>_orm.png` (Unreal) and `<name>_normal.png` (OpenGL), all `texture.px` square:

```console
$ jd op textures.pack --project Tex.jdproj --params '{"texture":{"albedo":"rock.png","normal":"rock_n.png","normal_directx":true,"height":"rock_h.png","tile_m":4,"px":1024},"name":"rock","dir":"packs"}'
{"dir":"Tex.jdproj/exports/packs","files":["rock_albedo_height.png","rock_normal_roughness.png","rock_mask.png","rock_orm.png","rock_normal.png"],"px":1024}
```

Unit test: four constant maps and a DirectX normal land in every pack's channel exactly (mask = metallic, AO, height, 255 − roughness; ORM = AO, roughness, metallic; green flipped), missing maps take the defaults, a smoothness file is inverted, a two-tone albedo derives a height spanning 0..255. Checked headlessly: Unity 6000.4 imports a textured `snow` layer with its mask map assigned (`mask_maps: 1` in the importer's report).

**Materials across the bridge.** Give the profile the material stack and the translation layer does what it can and says what it could not:

```
$ jd --json op terrain.export_profile --project Acceptance.jdproj --params '{"profile":"unity","dir":"unity","materials":[
    {"mask":"mask_forest","albedo":[0.13,0.30,0.12],"roughness":0.95}, {"mask":"mask_rock","albedo":[0.45,0.43,0.40],"roughness":0.7},
    {"mask":"snow","albedo":[0.95,0.96,0.98],"roughness":0.45},        {"albedo":[0.42,0.52,0.20],"roughness":0.9}]}'
files: heightmap.r16 + sidecar, weight_mask_forest.png, weight_mask_rock.png, weight_snow.png, splat_0.png, ao.png, materials.json, README.md
materials.json → {"name":"snow","weightmap":"weight_snow.png","albedo_srgb":[0.95,0.96,0.98],"roughness":0.45,"smoothness":0.55}, …
loss:
 - layer `material_3` has no mask (it applies everywhere): no weightmap — treat it as the base layer
 - flat colours: both engines paint terrain layers with textures, not colours — assign a texture per layer and use `albedo_srgb` as its tint
 - blend order: the stack lerps layers in order; engine weightmaps blend by normalised weight, so overlapping masks mix instead of the later one winning
 - weights are 8-bit (256 steps) at the heightmap's resolution
 - roughness: a Unity Terrain Layer takes smoothness (= 1 − roughness, listed) through its mask map's alpha, not a scalar   (Unreal: the Landscape material must expose a roughness input per layer)
```

Every masked layer becomes a weightmap in the engine's row order, `materials.json` carries the look per layer, and the README repeats the loss list under *Lost in translation* — the same facts in the result for an agent and on disk for a person. Nothing is silently dropped.

**Verified in Unity.** `scripts/unity-import-check.sh <profile dir>` rebuilds the Terrain in a scratch project headlessly (`integrations/unity/Editor/JengaDuniaImport.cs`: Import Raw conventions, weightmaps → terrain layers tinted from `materials.json`, `trees_unity.json` → tree instances) and prints Unity's own report. On this machine, Unity 6000.4.8f1:

```
$ scripts/unity-import-check.sh Acceptance.jdproj/exports/unity          # extent from the sidecar's spacing_m (10 m × 512)
{"unity":"6000.4.8f1","heightmap_resolution":513,"source_px":512,"terrain_size":[5120,1232.5,5120],
 "sampled_height_min_max":[76.9,1227.5],"alphamap_layers":3,"layers":["weight_mask_forest.png","weight_mask_rock.png","weight_snow.png"],"trees":291,
 "warnings":["source 512×512 is not a 2ⁿ+1 square: TerrainData resolution 513, the extra row/column is left at the edge value"],"ok":true}
```

**The Autodesk FBX SDK as the oracle.** `crates/jd-fbxsdk` links the FBX SDK found on the machine (`FBXSDK_DIR`, or the default install under `/Applications/Autodesk`) through a small C shim at build time — never copied, never shipped; without it the crate is a stub and `fbx.sdk_check` answers `E_DEPENDENCY_MISSING` (ADR-0015). With it, the SDK reads our export and says what every SDK-based importer (Maya, Unreal's default FBX path, 3ds Max) will see:

```
$ jd --json op fbx.sdk_check --project Acceptance.jdproj --params '{"path":"oracle.fbx"}'
{"sdk": "2020.3.9 Release (0)", "file_version": 7400, "meshes": 1, "vertices": 262144, "polygons": 261121, "triangles": 522242,
 "bounds": [[-2555.0, 32.5, -2555.0], [2555.0, 1265.1, 2555.0]], "unit_scale": 100.0, "up_axis": "Y", "has_normals": true, "has_uvs": true,
 "material": "terrain", "texture": "terrain-albedo.png"}
```

The same answer comes through the MCP server. The unit test (`the_fbx_sdk_reads_our_export_exactly_and_we_read_its_files`, skipped where the SDK is absent) compares the SDK's control points with our reader's to 1e-6, its triangle count with our report, confirms normals, UVs, the embedded diffuse texture, metres (`unit_scale` 100) and Y up, and then has the SDK write a 7500 file with its compressed arrays that our reader must read back to 1 mm — the first SDK-written fixture our reader is held to. A binary built on a machine with the SDK contains Autodesk code: *This software contains Autodesk® FBX® code developed by Autodesk, Inc. Copyright 2019 Autodesk, Inc. All rights, reserved. Such code is provided "as is" and Autodesk, Inc. disclaims any and all warranties, whether express or implied, including without limitation the implied warranties of merchantability, fitness for a particular purpose or non-infringement of third party rights. In no event shall Autodesk, Inc. be liable for any direct, indirect, incidental, special, exemplary, or consequential damages (including, but not limited to, procurement of substitute goods or services; loss of use, data, or profits; or business interruption) however caused and on any theory of liability, whether in contract, strict liability, or tort (including negligence or otherwise) arising in any way out of such code.* Release builds are made without the SDK and stay MIT.

**Verified in Unreal.** `scripts/unreal-import-check.sh <profile dir>` writes a Blueprint-only `.uproject` under `target/scratch/UnrealJD`, starts `UnrealEditor-Cmd 5.8` unattended without a renderer and runs `integrations/unreal/jd_import_check.py`, which pushes every PNG of the directory through Unreal's own texture importer and reads back what the asset registry says; `--mesh terrain.glb|terrain.fbx` does the same through the Interchange importer and reports the StaticMesh. A run takes 9–12 s (the scratch project loads only the Python and Interchange plugins — `DisableEnginePluginsByDefault` — which took it from 17–19 s with identical reports). The very first launch of a freshly installed engine on a machine takes minutes, once: macOS validates and pages in the engine's binaries on first load (627 library loads at ~0.4 s each, no shader jobs — `docs/research/research-log/2026-10-22-unreal-first-run.md`).

```
$ scripts/unreal-import-check.sh Acceptance.jdproj/exports/unreal
{"ok": true, "unreal": "5.8.4-58902052+++UE5+Release-5.8", "readme_z_scale": 100.0,
 "heightmap_source_format": "TSF G16", "weightmap_source_formats": ["TSF G8"], "textures": {… 5 × 512×512 …}}        17 s
$ scripts/unreal-import-check.sh --mesh Acceptance.jdproj/exports/terrain_lod0.glb
StaticMesh SM_terrain_lod0: 522 242 triangles, 262 144 vertices (Nanite; fallback 34 171 / 17 300), 1 section, 1 UV channel,
bounds ±255 500 cm (5 110 m = 512 cells of 10 m), 3 Texture2D + 1 MaterialInstanceConstant alongside                        10 s
$ scripts/unreal-import-check.sh --mesh Acceptance.jdproj/exports/terrain.fbx
StaticMesh SM_terrain: 522 242 triangles, 262 144 vertices (Nanite; fallback 31 805 / 16 116), the same bounds, albedo + material   13 s
```

What this proves: the profile's heightmap reaches Unreal as 16-bit grayscale (`TSF G16`) and the weightmaps as 8-bit (`TSF G8`), at the exported size, with the README's Z scale parsed back; our glTF and our own FBX both come through Interchange as one StaticMesh with every triangle and vertex the exporter wrote (511² × 2 = 522 242 and 512² = 262 144), the world's footprint in centimetres, and their textures and material. Interchange makes them **Nanite** meshes by default (UE 5.8's generic mesh pipeline, `bBuildNanite = true`): Nanite renders the full mesh, and the small *fallback* it builds for platforms and passes without Nanite (34 171 triangles here, `FallbackRelativeError` 1.0) is what LOD0 reports — an earlier version of this check printed that fallback as the triangle count. Raise the fallback's detail in the mesh's Nanite settings, or untick Build Nanite on import, if a target cannot render Nanite. What it does not: the Landscape actor — Unreal exposes no scripting entry point that builds a Landscape from a file, so that step stays the editor's Landscape mode → Import from file with the README's numbers. And one loss, read from the engine's source rather than guessed: UE 5.8's glTF parser does not implement `EXT_mesh_gpu_instancing`, so the instanced scatter GLB imports as geometry, not instances (the CSV/DataTable route in the scatter section is the Unreal path).

The acceptance scenario runs this check when an Unreal engine is installed under `/Users/Shared/Epic Games` (and the Unity check when a Unity editor is found) and marks its item 13 from the reports; without them it stays PARTIAL.

`terrain.export_profile` writes one folder an engine importer can take as-is (plus `splat_<k>.png`: the material masks packed four per RGBA image, in layer order, for Unity's alphamaps and Unreal weight packs — `materials.json` lists which layer sits in which channel): **Unreal** gets a 16-bit PNG heightmap with row 0 = north, one 8-bit grayscale weightmap per mask layer at the same resolution, and a README with the Landscape numbers computed from the data — Z scale = (max − min) × 100 / 512 (201.771 here for 52…1085 m) and the Z location that puts mid-grey at the mid height; **Unity** gets `heightmap.r16` (16-bit little-endian, row 0 = south, so *Flip Vertically: off*, Byte Order *Windows*), the weightmaps, and the Terrain Height (1033.07 m) plus the y offset (51.98 m). Sizes an engine does not like are reported as `W_ENGINE_SIZE` (Unity wants 2ⁿ+1 squares, Unreal 1009/2017/4033/8129 — use the world presets). The engine-side steps follow the Unity 6 manual and the Unreal 5 Landscape guide but are **UNVERIFIED** until someone imports once; the README says so.

**Material ID map.** With material layers the profile also writes `material_id.png` (8-bit, row 0 = north like the weightmaps): per sample the strongest paint layer, 1-based in the splat maps' order, 0 where none weighs anything (the base); `materials.json` → `material_id.ids` names them (`["base", "snow", …]`). It is the single-channel ID a custom engine shader, a physics-material lookup (footstep sounds, friction) or a gameplay query reads instead of four splat channels — World Machine exports the same "as bytemap". Unit test: a snow-masked half reads 1, the rest 0.

### Splines out: rivers and roads as GeoJSON

```
$ jd op terrain.export_splines --project Hills.jdproj --params '{"path":"rivers.geojson","rivers":"rivers"}'
rivers 14   splines 2   coordinates local_m   (exports/rivers.geojson)
```

`terrain.export_splines` writes a GeoJSON `FeatureCollection` of `LineString`s: every river reach traced from a 0..1 `rivers` mask (≥ `threshold`) down the height layer's D8 drainage — one line per reach from its headwater to the sea, a drain or the reach it joins (that junction is the line's last point), reaches under `min_length_m` dropped — plus every `jd.terrain.spline@1` node's polyline (`graph_splines`, default on) with its `mode` and `width_m` as properties. `coordinates` picks the numbers: `local_m` (layer metres, the default — what Blender and the engines want), `world` (the CRS units from the georeference origin) or `wgs84` (longitude / latitude through the world's CRS, standard GeoJSON for QGIS; needs a `crs`). The top-level `jd:coordinates` member says which. Blender: **File → Import → Jenga Dunia splines (.geojson)** builds one poly curve per line in a `JD splines` collection (layer metres, z = 0; the properties come along as custom properties). Unit test: a spring-fed river on a tilted plane traces to one monotone reach starting at the spring's cell centre; the Blender bridge test exports a placed spline and reads its three points back as a curve.

### Contour lines

```
$ jd op terrain.export_contours --project Hills.jdproj --params '{"path":"contours.geojson","interval_m":25}'
lines 214   levels 19   (exports/contours.geojson)
```

`terrain.export_contours` writes iso-height lines every `interval_m` as GeoJSON `LineString`s, each with its `elevation_m`: marching squares over the cell centres (saddles resolved by the cell's mean), the pieces of each level joined end to end — closed rings round summits and pits, open lines where a level leaves the world. `min_length_m` drops scraps; `coordinates` is `local_m`, `world` or `wgs84` as for splines, so QGIS can overlay them on a basemap. Unit test: a 300 m cone gives one closed ring per 50 m level at the right radius.

### Holes

```
$ jd op terrain.export_mesh --project Cave.jdproj --params '{"layer":"height","path":"cave.glb","holes":"mask_cave"}'
$ jd op terrain.export_profile --project Cave.jdproj --params '{"profile":"unity","dir":"unity","holes":"mask_cave"}'
```

Any 0..1 layer — a painted mask (`jd.sculpt.strokes@1` with `clamp`), a class mask, a pattern — serves as `holes`: cells at or above 0.5 are left out. `terrain.export_mesh` drops those quads from every format (the report's `triangles` shrinks accordingly; the LOD chain keeps the holes at every level), which is how cave and tunnel mouths and building footprints open a terrain. `terrain.export_profile` writes `holes.png` (255 = hole, row 0 north) and names it in `materials.json`: the Unity import script calls `TerrainData.SetHoles` with it (one cell per quad, so colliders skip the holes too); for Unreal, import it as the landscape's **Visibility** weight layer (the README says so). Unit tests: a 4 × 4 hole in a 16² field removes 32 triangles from the grid mesh, the GLB and the OBJ; the profile's `holes.png` has the north row first; a mask of the wrong size is refused.

### Caves

```
$ jd op graph.add_node --project Hills.jdproj --save \
    --params '{"kind":"jd.cave.system@1","params":{"kind":"karst","seed":3,"reach_m":900}}'
# wire it between the terrain and the height output, and publish its holes and plan:
#   noise.out → cave.in · cave.out → height.in · cave.holes → output "cave_holes" · cave.plan → output "cave_plan"
$ jd op graph.evaluate --project Hills.jdproj
$ jd op caves.export --project Hills.jdproj --params '{"id":"<cave id>","path":"cave.glb"}'
triangles 762 367   voxel 0.31 m   length 2 260 m   6.3 s
entrances: sinkhole (100, 1668, 327) · sinkhole (308, 1492, 398) · sinkhole (356, 1812, 251) · resurgence (620, 996, 54)
$ jd op terrain.export_mesh --project Hills.jdproj --params '{"layer":"height","path":"terrain.glb","holes":"cave_holes"}'
```

A cave is a node, `jd.cave.system@1` ([ADR-0016](../adr/0016-caves-as-an-implicit-volume-beside-the-heightfield.md), research in [docs/research/caves.md](../research/caves.md)). Its params are the editable cave — `kind`, `seed`, the `entrances` you place (`[u, v]` metres east and north), `size`, `reach_m`, `cover_m`, `complexity`, `levels`, `sea_level_m`, `old_sea_levels_m`, `speleothems` (drip sites per 100 m², −1 = the kind's default) and `roughness` — so undo, save and the inspector work as for any node. It passes the terrain through, outputs a **`holes`** mask where the cave breaks the surface (feed it to `holes` on the mesh and engine exports, so the terrain opens exactly over the mouths) and a **`plan`** footprint for a map overlay. Optional inputs: **`water`**, a water depth (a lake's, a river's, the sea's) that floods what lies under its surface and puts springs and mouths under water; **`inlets`**, a mask (the karst node's `sinkholes`) whose cells become a karst cave's sinkholes; and **`cover`**, a 0..1 soil / vegetation layer (a forest or grassland mask) — drip water only grows stalagmites when it picked up CO₂ from soil and plants (Kaufmann 2003), so each speleothem is kept with the probability of the cover over it, a stalactite and its stalagmite together; caves under bare rock or desert stay nearly bare.

The kinds and what drives them:

| kind | Built from | Shape |
|---|---|---|
| `karst` | sinkholes on gentle high ground (or yours) → a spring at the foot of relief or in the nearest water; inception horizons from the water table up; two fracture sets | a branchwork (Paris et al. 2021): each sinkhole's water meets the highest horizon under it, follows the cheapest path, existing conduits 4× cheaper, so tributaries merge into a trunk; side passages every 80–160 m end blind, so the network's statistics match surveyed caves (tested over five seeds against Paris 2021 Table 2: average degree 1.99–2.00 in 1.8–2.6, branch length 110–139 m in 8–331 m, orientation entropy 0.94–0.99 in 0.8–1.0); sizes from 49 surveyed caves (median radius 1.22 m, W/H ≈ 1, log-normal, wandering along the passage, not bigger downstream); phreatic tubes at the water table, flooded; keyhole canyons above it; shafts; chambers at junctions; stalactites, stalagmites and columns in the dry parts; **cenotes** where the water table lies under 25 m of a low plain — the roof over a flooded passage falls in and leaves a round shaft of open water 16–50 m across (Yucatán) |
| `lava_tube` | a vent (yours, or the highest ground) | follows the flow downhill with inertia a few metres under the surface (`cover_m`), 10 m wide and 8 m high by default (big tubes are 7–20 m), round skylights narrower than the tube every 120–250 m, lavacicles up to 0.6 m; **braids** (side tubes that split off and rejoin within 140 m) and stretches of an **upper level** 7.5 m above the floor (Kazumura Cave) |
| `sea_cave` | cliffs rising from the water (`sea_level_m` or the `water` layer) | tall narrow arches cut 15–150 m into the cliff along the uphill direction, floor a metre under the sea, tapering; an arch when it breaks out the other side; a **blowhole** where the rock over the back of the cave is under 30 m; `old_sea_levels_m` cuts a line of **raised sea caves**, dry now, into the cliffs at each old level |
| `mountain` | slopes of 18–50° (or your mouths) | crevice caves as in granite, gneiss or sandstone: tall, narrow passages (about 3 m × 6 m) that dive in, keep `cover_m` of rock overhead, branch and open into chambers — use `karst` for limestone mountains |
| `mine` | a portal on a hillside | an adit 2.0 m × 1.8 m (Hoover 1909) rising 1 in 250 so it drains (Le Neve Foster: 1 in 144–288), crosscuts with stopes, `levels` deeper drifts 30 m apart, and a 4.5 m × 2 m shaft from the surface to the bottom level |
| `tunnel` | two portals | a straight two-lane road tunnel 9 m wall to wall under an arch (FHWA minimum); notes when the grade passes 4 % or the rock cover drops under one diameter |
| `maze` | a centre point (yours, or the world's centre) | a gypsum or flood maze (Klimchouk 1996): two to four storeys of 1.2 m × 3.2 m fissures on a 10 m grid along the fracture strike, 15 % of links never opened — about 170 km of passage per km² (real mazes: 118–321) — storeys joined by shafts, a shaft from the surface |
| `flank_margin` | a coastal ridge (land 10 m above the sea, water within 60 m) | flank-margin caves (Mylroie & Carew 1990): clusters of wide, low, lobed chambers 2–7 m above the sea, joined by short tubes, with blind pockets, and a passage out to the slope |
| `catacombs` | a stair entrance | Roman-style: 1 m × 2.5 m galleries in a maze on an 8 m grid, the first level `cover_m` (6 m) down and `levels` levels 5 m apart joined by stairs, burial chambers, reached by a 35° stair from the surface |

**Into the engines.** `terrain.export_profile {caves: true}` carries every cave along: `cave_<n>.fbx` (Unity) or `cave_<n>.glb` (Unreal) in the terrain frame, the mouths merged into `holes.png`, `caves.json` with each file's bounds and the entrances, and a "Caves" section in the README. Unity: the import script places each cave at rotation Y = 180° and the terrain's centre with mesh colliders — checked headlessly in Unity 6000.4: every entrance lies within 2.25 m of the placed cave mesh. Unreal: Interchange maps the GLB's +x → X, +z → Y, +y → Z (measured headlessly in UE 5.8, 0 m error on each axis), so the cave goes at the Landscape's location plus half the extent, unrotated. Blender: the bridge's **Import Jenga Dunia project** brings every cave in next to the terrain, which it exports with `cave_holes` so the mouth is open (`integrations/blender/test_bridge.py` casts a ray down the mouth and misses the terrain).

`caves.mesh` returns the walls and speleothems as arrays for a viewport (the desktop uses it), with the entrances, water level, length and the generator's notes; `caves.export` writes them at full resolution as `.glb` or `.fbx` in the terrain export's frame (x east, y up, z south, centred — the cave drops under `terrain.glb` as is), or the skeleton as `.json` (passages, chambers, entrances, speleothems, water level) for gameplay. The walls are a signed distance meshed with surface nets on a sparse voxel grid (a voxel size that keeps about five voxels across the narrowest passage, coarsened to stay near 400 k triangles for a viewport and 1 M for an export; pass `voxel_m` to choose), Taubin-smoothed, put on the surface by two Newton steps along the field's gradient (straight edges on drifts and tunnels; the mean vertex distance to the surface is under 1 cm in the test), and dropped above the ground. Measured above: a 2 km karst system on a 2 km, 256² world evaluates in 0.2 s and exports in 6.3 s (299 k triangles for the viewport); a mine with 624 m of drifts in 0.7 s (85 k triangles). Tests: a buried tube meshes closed at its size with inward normals, an arch has a flat floor, the terrain opens only where the cave breaks the surface, speleothems hang from dry ceilings over their stalagmites, one test per kind with its geology (the mine's adit rises 1 in 200; a spring under a lake is an underwater entrance with the water table at the lake surface), and the op test opens the terrain, meshes and exports GLB, FBX and JSON. Limit: on a coarse grid a mouth is at least one cell wide. To look at a cave outside the app, `scripts/caves/demo.py <dir> <kind>` builds a project with one cave and exports terrain + cave meshes, and `blender -b --python scripts/caves/render.py -- <dir>` renders a top view, an x-ray overview and an optional close-up.

### GIS text formats: ASC and XYZ

```
$ jd op terrain.export_heightmap --project Hills.jdproj --params '{"layer":"height","path":"hills.asc","format":"asc"}'
$ jd op terrain.export_heightmap --project Hills.jdproj --params '{"layer":"height","path":"hills.xyz","format":"xyz"}'
```

`asc` writes an ESRI ASCII grid — the six-line header (`ncols`, `nrows`, `xllcorner`, `yllcorner`, `cellsize`, `NODATA_value`) and the rows north to south — which QGIS, GDAL and World Machine read as-is; it needs square cells, and takes the corner and cell size from the world's georeference when the project has one (else 1 m cells from 0, 0). `xyz` writes one `x y z` line per sample at its centre in world metres, row 0 (south) first. Both are exact and large (text). Unit test: a 4 × 3 field with a 5 m georeference writes the header, the north row first, and sample centres at half a cell; anisotropic cells are refused for ASC.

### Tiled engine export

```
$ jd op terrain.export_profile --project Big.jdproj --params '{"profile":"unreal","dir":"unreal-tiles","tiles":4,"masks":["snow"]}'
exports/unreal-tiles/tile_0_0/ … tile_3_3/   (heightmap.png, weight_snow.png, README.md, materials.json each)   tiles.json
```

`tiles` cuts the world into `tiles × tiles` engine folders named `tile_<x>_<y>` (x east, y north from the south-west corner), every block encoded against **one** height range so they line up, and writes `tiles.json` with each block's origin and extent in metres — World Creator's tiled export for World Partition and streaming terrains. Neighbouring tiles **share their border row** (World Machine's "each tile's edge vertices should match the adjacent tiles"), so every tile has tw + 1 samples and the seams meet without welding (`tiles.json` → `shared_edges`): a 2ⁿ+1 world (size − 1 divides by the tile count, 2–16 — 129, 513, 1025…) is cut exactly with no resampling (129² in 2 × 2 → four 65² tiles of the original samples); any other world whose size divides by the tile count is resampled, bilinear with its corners kept, to tiles × tw + 1 a side (257 for a 512² world in 2 × 2) and the manifest's `loss` says so. `shared_edges: false` gives the old plain cuts, which the engine must weld and the manifest's `loss` says so. With `nav`, each tile's `nav.json` is cut the same way. Unit tests: in 2 × 2 shared tiles of a 64² field each tile is 33², the south-west tile's east column is the south-east tile's west column and its north row the north-west tile's south row, the far corner is the world's; a 64² field in plain 2 × 2 blocks writes four heightmaps, the fourth block's origin is half the extent, and a tile count that does not divide is refused. Checked in Unity: a 257² shared tile of a 512² river world imports at 257 with no resampling, and a 65² tile cut exactly from a 129² world imports at 65 with its east column equal to its neighbour's west column (the exact cut was refused before: found by the CLI / MCP smoke scenario).

### Bring in a real DEM or engine heightmap

```
$ jd op project.import_asset --project K.jdproj --params '{"path":"~/Downloads/srtm_tile.tif"}'
$ jd op graph.add_node --project K.jdproj --save \
    --params '{"kind":"jd.input.heightmap@1","params":{"path":"srtm_tile.tif"}}'
```

The input node reads from the project's `assets/` only (no absolute paths, no `..`), accepts PNG 16-bit, EXR, TIFF (f32/u16/u8) and headerless RAW (`size_px` required), maps quantised files through `range_m`, and resamples bilinearly onto the world grid. A heightmap Jenga Dunia exported needs none of that: `project.import_asset` copies its `.jd-height.json` sidecar along, and the node takes the range, size and row order from it (your own `range_m` / `size_px` still win; a sidecar whose size does not match the file is refused). Tests: PNG16 and r16 exports re-import to the exported heights at default options; export → import → node preview returns the exported range. Wire it to filters, erosion or an output like any generator.

**GeoTIFF DEMs.** `project.import_asset` reports what a GeoTIFF says about itself — `geo.pixel_scale` (ground size of a pixel in the file's CRS units), `geo.tiepoint` (raster → model coordinates) and `geo.nodata` (`GDAL_NODATA`) — so you can size the world to match (64 px × 30 m = 1 920 m here):

```
$ jd --json op project.import_asset --project Geo.jdproj --params '{"path":"/data/dem.tif"}'
{"op":"project.import_asset","status":"ok","result":{"name":"dem.tif","bytes":12548,
  "geo":{"pixel_scale":[30.0,30.0],"tiepoint":[0,0,0,500000.0,4000000.0,0],"nodata":-9999.0}}}
```

Void cells (the file's nodata value, an explicit `nodata` parameter on the input node, or non-finite samples) are filled with the lowest valid height so erosion and hydrology never see −9999 m cliffs; a file that is entirely void is an error (`E_FORMAT_CORRUPT`). Verified on a 64×48 GeoTIFF with an 8×8 void block: `terrain.stats` of the imported layer reports min 80.08 m (the lowest real sample), max 319.99 m, 0 non-finite. Projections are not applied — the file's grid is resampled onto the world as-is; CRS-aware import comes with `jd-geo`. The same tags are **written** on export: a `.tif` from `jd export heightmap` / `jd terrain generate --out x.tif` carries `ModelPixelScaleTag` (the sample spacing), `ModelTiepointTag` (the north-west corner, from the project's `origin` + extent) and GeoKeys for the project's `crs` when it is `EPSG:<code>` (projected or geographic), and is always written north-up. Round trip checked: a project created with `origin [500000, 4000000]`, 128 px × 30 m and `crs EPSG:32637` exports a GeoTIFF whose tags read back as scale 30/30, tie point (500000, 4003840) and EPSG 32637 through `project.import_asset`; QGIS/GDAL place it accordingly. Pass `"georeference": false` in the export options for a plain TIFF.

## 5. Build a procedural graph

Terrain is really a **graph** (`graph.json` in the project): generator → filters → output. Every graph change is a journaled operation (crash-safe, undoable later); undo keeps 100 snapshots / 64 MiB in memory and pages older ones to `<project>/history/` for the session, so it reaches as far as the disk allows; evaluation is incremental — unchanged nodes are served from cache by content hash.

```
$ jd op graph.kinds | head          # node kinds with ports and parameter schemas
$ jd --json op graph.add_node --project G.jdproj --save \
    --params '{"kind":"jd.noise.fbm@1","params":{"seed":9,"fractal":"ridged","height_range_m":[0,300]}}'
{"op":"graph.add_node", ..., "result":{"id":"01M5AYXA8NG9R58WS7RRM2RMRM"}}
$ jd op graph.add_node --project G.jdproj --save --params '{"kind":"jd.filter.blur@1","params":{"radius":2}}'
$ jd op graph.add_node --project G.jdproj --save --params '{"kind":"jd.output.height@1"}'
$ jd op graph.connect  --project G.jdproj --save --params '{"from":"<noise id>","to":"<blur id>","to_port":"in"}'
$ jd op graph.connect  --project G.jdproj --save --params '{"from":"<blur id>","to":"<output id>","to_port":"in"}'
$ jd --json op graph.evaluate --project G.jdproj --params '{"lod":0}'
{"op":"graph.evaluate","status":"ok","result":{"lod":0,"duration_ms":20,
  "nodes":[{"kind":"jd.noise.fbm@1","duration_ms":15,"cached":false,"hash":"…"},
           {"kind":"jd.filter.blur@1","duration_ms":3,"cached":false,"hash":"…"},
           {"kind":"jd.output.height@1","duration_ms":0,"cached":false,"hash":"…"}],
  "layers":{"height":"55fcde70c90c7fd7…"}}}
```

(512² world, release build.) Every mutation is validated **before** it is journaled, so a rejected request never touches the project: unknown kinds (`E_NODE_UNKNOWN`), parameters that do not match the kind's schema, missing nodes or ports, type mismatches (`E_INPUT_INVALID` / `E_GRAPH_TYPE_MISMATCH`) and cycles (`E_GRAPH_CYCLE`). Errors name the node:

```
$ jd --json op graph.set_param --project G.jdproj --params '{"id":"<noise id>","key":"octaves","value":"many"}'
{"op":"graph.set_param","status":"error","error":{"code":"E_INPUT_INVALID",
  "message":"invalid type: string \"many\", expected u8","why":"Parameters must match the node kind's schema.",
  "next":"See graph.kinds for the schema.","details":{"path":"params","node":"01JDGRAPH000000000000N01SE"}}}
$ jd --json op graph.connect --project G.jdproj --params '{"from":"<noise id>","from_port":"nope","to":"<output id>","to_port":"in"}'
{"op":"graph.connect","status":"error","error":{"code":"E_INPUT_INVALID",
  "message":"node 01JDGRAPH000000000000N01SE (jd.noise.fbm@1) has no output `nope`", ...}}
```

Evaluating with an unconnected required input gives `E_GRAPH_MISSING_INPUT`. Before anything runs the core estimates peak memory (every node's outputs plus the heaviest kernel's scratch — hydraulic 40 B/cell, rivers 32, stream power 28, fill/wetness 24, flow 20, sculpt 12, thermal/droplet 8) and refuses with `E_RESOURCE_MEMORY` when it exceeds `settings.memory_budget_bytes` (default 4 GiB), naming the estimate, the budget and the way out (higher `lod`, smaller world, split the graph, raise the budget). `graph.move_node` (editor position) is journaled like every other change, so the desktop canvas layout survives a crash. `graph.append_param` pushes one element onto an array parameter (how the desktop records brush strokes): the journal entry holds just that element, so a long sculpt session grows the write-ahead log linearly instead of re-journaling the whole stroke list each time (20 strokes: 4.7 KB vs 22.8 KB). `graph.undo` / `graph.redo` step through the session's edit history (up to 100 steps) and are journaled as `graph.restore` with the full graph, so recovery replays them too; every `graph.*` response carries `undo_depth` / `redo_depth`. `graph.evaluate` with `lod > 0` publishes a reduced-resolution preview under `<layer>#lod<N>` (e.g. `height#lod1`) and never overwrites the full-resolution layer.

Layers persist in the project's disposable cache (`cache/layers/<blake3>.jdl` + `index.json`, see `docs/spec/project-format.md`), so one invocation can evaluate and the next one export — the same path the desktop app and MCP server use:

```
$ jd --json op graph.evaluate --project G.jdproj
{"op":"graph.evaluate","status":"ok","result":{"lod":0,"duration_ms":194,"layers":{"height":"5e12d1d98c5c7402…"}}}
$ ls G.jdproj/cache/layers
5e12d1d98c5c7402….jdl  index.json
$ jd --json op terrain.export_heightmap --project G.jdproj --params '{"path":"height.exr","format":"exr"}'
{"op":"terrain.export_heightmap","status":"ok","result":{"path":"G.jdproj/exports/height.exr",
  "sidecar":"G.jdproj/exports/height.exr.jd-height.json","format":"exr","size_px":[512,512],
  "range_m":[181.76539611816406,392.8346862792969],"quantisation_step_m":0.0, ...}}
```

(512² world, debug build.) Deleting `cache/` never breaks a project; the next `graph.evaluate` recreates the layers. The cache also trims itself: every write evicts the oldest blobs (by last use) until the store fits `settings.cache_limit_bytes` in `project.json` (default 2 GB), and `jd op project.cache_gc --project X.jdproj` does the same on demand, reporting blobs/bytes kept and evicted. Change the limit (or the autosave interval / preview LOD) with `jd op project.set_settings --project X.jdproj --save --params '{"cache_limit_bytes":536870912}'` — fields left out keep their value, and values out of range are refused with `E_INPUT_INVALID`. Verified with the limit set to three 256² layers: generating five kept exactly three blobs and index entries, the newest layer still read back, the oldest reported `no heightfield layer named h1`.

The first simulation node is thermal erosion. Insert it between the starter noise and output (ids from `graph.list`):

```
$ jd --json op graph.add_node --project K.jdproj --save \
    --params '{"kind":"jd.erosion.thermal@1","params":{"talus_deg":33,"iterations":50}}'
$ jd op graph.connect --project K.jdproj --save --params '{"from":"<noise id>","to":"<thermal id>","to_port":"in"}'
$ jd op graph.connect --project K.jdproj --save --params '{"from":"<thermal id>","to":"<output id>","to_port":"in"}'
$ jd --json op graph.evaluate --project K.jdproj
{"op":"graph.evaluate","status":"ok","result":{"lod":0,"duration_ms":952,
  "nodes":[{"kind":"jd.noise.fbm@1","duration_ms":64,...},{"kind":"jd.erosion.thermal@1","duration_ms":887,...},
           {"kind":"jd.output.height@1","duration_ms":0,...}],"layers":{"height":"…"}}}
```

(2048² world, 50 steps, release build on the M-series reference Mac: 0.98 s wall, 130 MB peak RSS; 512² takes ~65 ms.) Material steeper than `talus_deg` slides to lower neighbours; the step is mass-conserving, so `terrain.stats` reports the same mean before and after.

**On the GPU.** The thermal node takes `engine: "gpu"`: the same kernel as WGSL on a headless wgpu device (`crates/jd-gpu`), hardness included. Two nodes on one 1024² world, 50 steps each, debug build:

```
$ jd op graph.add_node --project Gpu.jdproj --save --params '{"kind":"jd.erosion.thermal@1","params":{"iterations":50,"engine":"gpu"}}'
jd.erosion.thermal@1 (cpu)  3144 ms      min 154.69759  max 1343.82214  mean 751.28409
jd.erosion.thermal@1 (gpu)   295 ms      min 154.69759  max 1343.82239  mean 751.28409      Apple M4, Metal
```

The hydraulic node has the same switch — its three passes (rain, pipe flux, water/sediment update) ported pass for pass, hardness and the `rain` mask included:

```
jd.erosion.hydraulic@1 (cpu)  6486 ms   min 82.98583  max 1398.07007  mean 751.27712      1024² × 100 steps, debug build
jd.erosion.hydraulic@1 (gpu)   578 ms   min 82.98581  max 1398.07007  mean 751.27719
```

Release build, thermal 2048² × 50: GPU 146 ms against CPU 683 ms (`docs/spec/performance-targets.md`). The two agree to ~1e-7 relative (the parity test in `jd-gpu` runs on every machine with an adapter and skips elsewhere); `cpu` stays the default because it is bit-reproducible across machines, which the GPU is not. Without a GPU adapter the node fails with `E_DEPENDENCY_MISSING` and names the fix.

**Octave strengths.** `jd.noise.fbm@1` takes `octave_weights` (one 0..2 strength per octave, coarsest first; fbm only — weights of 1 reproduce the plain fractal, `[1, 0, 0, …]` keeps only the coarsest octave) and `strength` (0..4, scales the relief around the middle of `height_range_m`). Unit test: weights of 1 match the plain fbm within 1 cm, a single kept octave matches a one-octave field, strength 0 is the middle height.

**The project's log.** Every operation on an open project appends one JSON line to `<project>/logs/ops.log` — time, op, request id, client kind (`cli`, `mcp`, `gui`, `gui-editor`), outcome, duration, warning codes or the error code and message — whichever front end ran it (CLI, MCP, desktop). The file rolls to `ops.log.1` past 8 MiB. Unit test: create, rename and a failing `graph.set_param` give three lines in order, the last an error with its code.

Every kind can be added with no params (the desktop's Add and the stack's +): its settings have defaults — a placed primitive or stamp sits at the world's centre, 200 m across and 0–50 m tall (a primitive is a dome), an inflate inflates, a curve is a smoothstep, a pattern dots, an action flips east–west, a class mask takes class 1 (the first rule), a polygon or spline with no points yet passes the terrain through until drawn — and a file node with no file says so (`no heightmap file chosen yet`). A registry test adds every kind bare and evaluates every chain node spliced bare. Output nodes are not offered by the stack's +: an output publishes a layer, it is not one.

Built-in kinds today: `jd.noise.fbm@1`, `jd.math.add@1`, `jd.math.multiply@1`, `jd.math.scale@1`, `jd.math.remap@1`, `jd.math.min@1` / `jd.math.max@1` / `jd.math.lerp@1` (the blend operations of a layer stack: the chain on `in`, another layer on `b`, lerp with an optional 0..1 `t` mask, each with an `opacity`), `jd.shape.primitive@1` / `jd.shape.stamp@1` (placed shapes: cone, dome, plateau, ramp, crater or a heightmap file at a centre, size and rotation, combined by add / max / min / lerp), `jd.shape.bomber@1` (many copies of a primitive or a stamp field at seeded spots, sizes, heights and rotations, thinned by a mask), `jd.shape.polygon@1` (a closed outline in layer metres flattened, lifted or clipped to a height with an edge falloff), `jd.filter.inflate@1` (morphological inflate / deflate within a pixel radius: grow or shrink masks and landforms), `jd.filter.denoise@1` (median filter: single-cell spikes and pits go, edges stay), `jd.filter.action@1` (whole-terrain flip X / flip Y, 90° turns on square worlds, flatten), `jd.sculpt.transforms@1` (region transforms replayed in order — rotate, scale the relief, tilt, push / grab, align to the best-fit plane, duplicate — on a round or square footprint with a soft edge), `jd.math.curve@1` (reshape a mask or height: smoothstep, gamma, invert, threshold — the curve / smoothstep / step / invert effects), `jd.pattern@1` (dots, grid, stripes or checker in world metres with a period, width, angle and edge softness), `jd.analysis.aspect@1` (sun-direction mask: 1 facing the light from `azimuth_deg`, 0 facing away, 0.5 flat), `jd.analysis.occlusion@1` (sky occlusion from the highest terrain within `reach_m` — ambient occlusion, cavities, shelter), `jd.filter.edge_fade@1` (border fade to `edge_m` over `width_m` so a world tiles without an edge cliff), `jd.filter.seamless@1` (a field that wraps: blended with its half-shifted copy towards the edges), `jd.filter.match@1` (heights remapped onto a reference's distribution or range), `jd.filter.heal@1` (8-bit terraces smoothed within their bins), `jd.analysis.sunlight@1` (sunlight over a period relative to flat ground, with terrain shade), `jd.erosion.glacier@1` (shallow-ice glaciers above an equilibrium line and the U-valleys they carve), `jd.filter.blur@1`, `jd.filter.terrace@1` (quantise heights into `step_m` steps with a smoothstep riser of `softness` × step, `offset_m` shifts the grid — mesas, paddies, strata), `jd.analysis.curvature@1` (Laplacian over a `radius_px` stencil, mapped to −1..1 by `scale`: +1 convex ridges, −1 concave hollows — blur first or raise the radius for landscape-scale masks), `jd.erosion.thermal@1` (talus angle, iterations, rate — mass-conserving; 2048² × 50 steps ≈ 0.9 s release), `jd.analysis.slope@1` (0..1 steepness mask; multiply it into a layer to attenuate by slope), `jd.erosion.hydraulic@1` (virtual-pipe shallow water with conservative sediment transport; outputs `out`, `water`, `sediment`; 2048² × 100 steps ≈ 2.1 s release), `jd.erosion.droplet@1` (Beyer-style particle erosion: seeded droplets with inertia, capacity, brush erosion and deposition — gullies and fans; outputs `out` and signed `delta`; 1024² × 1.5 M droplets ≈ 4.6 s release), `jd.erosion.stream_power@1` (fluvial incision ∝ drainage area^m × slope, implicit/unconditionally stable, `k`/`m`/`uplift_m`/`iterations`/`method`; outputs `out` and `incision`; 2048² × 20 steps ≈ 4.0 s release), `jd.sculpt.strokes@1` (brush strokes as data: `points` in layer metres, `radius_m`, `mode` raise/smooth/flatten/ramp with `strength_m` or `amount` (ramp: an even slope along the stroke from the height under its first point, or `target_m`, to the height under its last, or `end_m`), `gamma` shaping the falloff (the weight to that power, 1 by default), `hardness` 0..1 for a soft or hard edge, `shape` round along the polyline or `square` stamps at each point — a grid selection is one stroke — and flatten's optional `target_m`; cost is independent of brush size — a 600 m smooth stroke on 2048² takes 0.7 s in a debug build, down from 70 s), `jd.analysis.flow@1` (flow accumulation, `method` d8 / dinf / mfd, log-scaled 0..1 — rivers/wetness), `jd.hydrology.fill@1` (priority-flood depression filling; outputs the drainable field and `lakes` depth), `jd.hydrology.rivers@1` (carves channels where flow accumulates; outputs carved terrain and a `rivers` mask), `jd.hydrology.wetness@1` (topographic wetness index 0..1 for moisture/biome masks), `jd.hydrology.sea_level@1` (`ocean` mask below `level_m`, border-connected only so inland basins stay dry, soft `shore_m` edge; `depth` in metres), `jd.biome.classify@1` (ordered rules on height / slope / wetness → class-id map; default temperate set), `jd.mask.class@1` (0/1 mask of one class — feed materials and `terrain.scatter`), `jd.input.heightmap@1` (a PNG-16/EXR/TIFF/RAW file from the project's `assets/`, resampled onto the world; `scale` and `offset_m` turn a normalised file into metres; `project.import_asset` copies files in and warns `W_IMPORT_NORMALISED` when a float heightmap's (EXR, TIFF) heights all lie within ±2 m — a 0..1 file, not metres, Terrain3D's same check), `jd.output.height@1`.

## 6. Diagnostics

```
$ jd diag env
ok  diag.env
{
  "app_version": "0.0.1",
  "os": "Darwin 27.0.1",
  "arch": "aarch64",
  "cpus": 10,
  "memory_total_bytes": 17179869184,
  "memory_available_bytes": 6776995840,
  "cwd": "~/Documents/SoftwareProjects/jenga-dunia",
  "tools": [
    { "name": "blender" },
    { "name": "usdchecker", "path": "/usr/bin/usdchecker" },
    { "name": "usdcat",     "path": "/usr/bin/usdcat" },
    { "name": "usdzip",     "path": "/usr/bin/usdzip" },
    { "name": "gltf-validator" }, { "name": "gltf-transform" }, { "name": "toktx" }
  ]
}
```

A tool without `path` was not found on `PATH`; exporters that need it will report `E_DEPENDENCY_MISSING` with install hints.

```
$ jd --json diag bench s1 | tail -1
{"op":"diag.bench","status":"ok","result":{"scene":"s1","size_px":1024,
  "stages":[{"name":"noise.fbm","ms":30.0},{"name":"noise.ridged","ms":25.3},{"name":"math.add","ms":1.5},{"name":"erosion.thermal×50","ms":250.9}],
  "total_ms":307.6,"peak_rss_bytes":45219840,"profile":"release","content_hash":"859db903b963db8a…"}}
```

**Bug reports.** `jd diag bundle` collects what a report needs and nothing private: the host environment, the project's `project.json` / `graph.json` / `scene.json`, the tail of the journal and the versions — no heightfield or asset data.

```
$ jd diag bundle --project Dunes.jdproj                   # --out <dir>, --journal-lines 200
ok  project.open
ok  diag.bundle
{"dir": "Dunes.jdproj/exports/diagnostics-20261020T174108Z",
 "files": ["env.json", "versions.json", "project.json", "graph.json", "scene.json", "journal-tail.ndjson"], "bytes": 3289}
```

Zip that directory and attach it; the same op is `diag.bundle` for the MCP server and the desktop.

`jd diag bench` runs a benchmark scene from `docs/spec/performance-targets.md` with the real kernels (S1: 1024² fBm + ridged noise, add, 50 thermal steps) and reports wall time per stage, the process's peak resident memory and the content hash of the result — the same hash on every machine means the kernels are deterministic. `--size 2048` scales the scene; `profile` says `debug` when the binary is not optimised (those numbers are not comparable). CI runs S1 on every push as a smoke with a 15 s / 1 GB budget.

## Errors and exit codes

Errors always say what happened, why it matters and what to do next, with a stable code (`docs/spec/error-codes.md`):

```
$ jd open /nowhere.jdproj
error  project.open  E_PROJECT_CORRUPT: cannot read project.json: No such file or directory (os error 2)
  why:  The project directory is missing a required document.
  next: Restore the file from a backup or recreate the project.
$ echo $?
1
```

| Exit | Meaning |
|---|---|
| 0 | ok |
| 1 | generic / internal / corrupt project |
| 2 | invalid input or unknown operation |
| 3 | unsupported or corrupt file format |
| 4 | out of memory / disk |
| 5 | cancelled or timed out |
| 6 | validation or compatibility failure |
| 7 | permission denied / licence not accepted |

Set `JD_LOG=debug` (or `--log`) for structured logs on stderr.

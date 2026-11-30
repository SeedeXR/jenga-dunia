# Plan 2026-11-30 — eight features from Terrain3D, for Blender, Unreal and Unity

Owner, 2026-11-30: "do all 8" (after the Terrain3D comparison: TokisanGames/Terrain3D @ 69699ff,
2026-11-21, MIT). Engines in scope: Unity, Unreal, Blender only. Research and defaults:
`docs/research/research-log/2026-11-30-terrain3d-features.md`.

## Facts the design rests on (see the research log for sources)

- Unity TerrainLayer mask map (URP/HDRP Terrain Lit): R metallic, G AO, B height, A smoothness;
  "Enable Height-based Blend" reads B; ignored above 4 layers. Built-in RP: no height blend.
- Unity 6000.4.8f1 ships URP, HDRP (BuiltInPackages) and com.unity.ai.navigation-2.0.12 offline.
- Unreal ORM: R AO, G roughness, B metallic. LandscapeLayerBlend: LB_ALPHA / LB_HEIGHT / LB_WEIGHT.
- Wet ground: darker (dry/wet sand albedo 0.182/0.091, Ångström via Lekner & Dorf 1988) and
  glossier. Anti-tiling: per-cell random rotation (Terrain3D detiling; hex-tiling, Mikkelsen 2022),
  two scales, macro colour variation, projection on cliffs.

## Stages (in dependency order)

| # | Owner's item | Stage | Status |
|---|---|---|---|
| T1 | 2 | texture packer: `textures.pack` (albedo+height, Unity mask map MOHS, Unreal ORM, normal DX↔GL); texture sets take height/roughness/ao/metallic; profiles write the packs | done |
| T2 | 1 | landscape materials: Unity URP/HDRP Terrain Lit with height blend (≤4 layers) + mask maps; Unreal generated landscape material (LandscapeLayerBlend, height blend) + layer infos; headless checks | done |
| T3 | 3 | anti-tiling: detiling (per-cell rotation), two scales, macro variation, cliff projection — Studio shader, Unreal material, Blender material (box projection); Unity built-in: noted | done (Blender: baked maps never repeat — nothing to do) |
| T4 | 4 | colour (tint) + wetness: `blend: multiply` rows (tint = coloured, wet = grey 0.73 + roughness 0.4) masked by `jd.hydrology.wet_ground@1` or a painted mask; viewport + GLB baked, Unreal LandscapeLayerSample multiply, Unity warns | done (1100f9b) |
| T5 | 5 | automatic texturing rules (slope/height ranges on a material row) + slope filter on paint brushes | done (2c323b1): `rule` on rows; the brush slope filter is mask × rule (no separate brush param) |
| T6 | 6 | scatter assets with LODs: Unity tree prototype from the user's model + LODGroup; Unreal instanced foliage (HISM); LOD / shadow distances | done (ba3d4ec): `*_LOD<n>` FBX → Unity LODGroup prototype + treeDistance; Unreal jd_scatter.py HISM with assembled LODs + cull; scatter `slope_deg` |
| T7 | 7 | info under the cursor: `terrain.sample` + Studio hover readout (height, slope, material weights, water) | done (5a307c0) |
| T8 | 8 | walkable mask: `jd.mask.walkable@1` (slope, water, holes, paint) → Unity NavMeshModifierVolume / Unreal NavModifierVolume; headless checks | done (593a738): nav.json boxes; Unity navmesh blocking proven (8/8 open → 0); Unreal placement read back |
| T9 | addendum | sculpt feel (from the release's editor scripts): two-point ramp (drawable, ramps only along the stroke), Shift = smooth / Ctrl = invert while sculpting, brush falloff gamma | done: ramp mode, gamma, Shift smooth / Ctrl invert |
| T10 | addendum | import sanity: warn when a heightmap's max is ≤ 2 m (0–1 normalised; scale it), height scale/offset on import | done: scale/offset_m, W_IMPORT_NORMALISED on import_asset |
| T11 | addendum | conservative collision/occluder mesh LODs: min-filtered heights (never above the visible surface) for engines | done: export_mesh collision: N (min-filtered ±N) |

Folded into the stages (from the Ghidra/scripts review of Terrain3D v1.1.0): T1 packer extras —
height from the albedo's luminance (stretched 0..1), smoothness input inverted to roughness; T5 —
scatter placement filtered by slope and by a material's weight; T6 — LOD discovery by `*LOD<n>`
names (else children in order, else the root), align-to-normal. Review notes:
`scratchpad/t3d-ghidra/out/` (strings, functions, classes); v1.1.0 = main in functionality.

Each stage: unit + integration (+ window) tests, headless engine check where it touches an
engine, docs, figures viewed, /code-review + /ponytail-review, gates, push after CI.

## Log
- 2026-11-30 T1 done. TextureSet takes height/roughness/ao/metallic (+ normal_directx, smoothness,
  height_from_albedo); every tile carries Packs (albedo_height, normal_roughness, unity_mask MOHS,
  unreal_orm); profiles write detail_<name>_mask.png (Unity) / _albedo_height + _orm (Unreal);
  `textures.pack` op. Unity 6000.4 headless: mask map assigned (mask_maps 1). The image crate is
  built PNG-only, so texture sets are PNG.
- 2026-11-30 T2 done. Unity: importer picks Terrain Lit by pipeline (URP/HDRP), height blend on
  ≤4 layers (read back from the keyword), built-in noted; check `--urp` installs URP 17.4 offline.
  Unreal: integrations/unreal/jd_landscape_material.py builds M_JD_Landscape (4 LandscapeLayerBlend,
  LB_HeightBlend, LandscapeLayerCoords at tile_m); the check builds + reads it back. Found: UE 5.8
  Python cannot set LandscapeLayerInfoObject.LayerName (read-only) — layer infos are made in the
  Paint panel; under -NullRHI shader statistics read 0 (not a compile check). TextureVariation
  material function absent → T3 builds anti-tiling from nodes.
- 2026-11-30 T3 done. `tiling` (detile / macro_variation / macro_m / cliff) on material rows:
  Studio WGSL (IQ technique 3 offsets + value-noise macro + tri-planar on steep normals, explicit
  gradients), the anti-tiling box per row, Unreal Custom HLSL per texture. Found and fixed on the
  way: (1) the Unreal module never saved imported textures — the material failed to compile in a
  fresh session (caught by a new real-RHI compile pass in the check: Metal SM6, 334 instructions;
  a broken snippet → 0, so the pass discriminates); (2) Studio's checkbox read "has a tiling
  object" while the engine writes zeros back on every row → every row showed ticked after a round
  trip and the first click turned it off (guide figure exposed it).
- 2026-11-30 Review of T1–T3 (code-review medium): fixed cliff normals (colour/ORM only, both viewport
  and Unreal), packs opt-in (`with_packs`: the viewport bake no longer encodes four extra PNGs per
  tile), tiling validated at set_look and before any export file, flat albedo → height 128,
  smoothness without a file refused, Unreal build() in place (delete_all_material_expressions, works
  in 5.8), HLSL hash = viewport hash21. Gates also caught new RustSec advisories: rmcp 3.12, url
  2.5.9, cookie 0.18.3; chrono (unmaintained, no upgrade) ignored in deny.toml. Flaky tests found
  under load: Studio job-line test (now waits for the node label) and the Editor hydrology e2e
  wire (passes alone; failed only while a Unity check ran beside the gates — never run engines
  during gates). The Metal "334 instructions" is the same for every material: compiled-or-not only.
- 2026-11-30 T4 design: one mode, `multiply`, instead of tint/wet modes — wet is a grey multiply.
  sRGB multiplies like linear under a pure power law, so halved reflectance (Ångström sand 0.182 →
  0.091) = 0.73. Multiply layers are not weightmaps (`multiply_<name>.png`) because engines
  normalise paint layers. The viewport's tiles replace the baked colour, so terrain.textures
  returns a `multiply` map (binding 16; tile sampler moved to 17) that tints them.
- 2026-11-30 T7: `terrain.sample` (points in metres, viewport mapping: first/last samples on the
  edges; bilinear; default every in-memory layer except `height`/`#lod`). Studio readout bottom
  right (bottom left collided with the hints), one request in flight, not logged, not busy.
- 2026-11-30 T5: `rule {height_m, slope_deg, fades}` → weight = bands × mask, one helper for bake
  and export; profiles name the row `rule_<n>` (its weight differs from its mask's). Brush slope
  filter = paint a mask + slope rule (Terrain3D filters the stroke; here the row filters the paint).
  Scatter slope/material filters (Ghidra note) left to T6.
- 2026-11-30 T6: Blender FBX has no LOD-group node, so Unreal's import_mesh_lods would miss the
  LODs — jd_scatter.py imports meshes separately and set_lod_from_static_mesh assembles them
  (VERIFIED headless: 3 LODs, 56/56 instances). Unity's importer builds the LODGroup from
  `_LOD<n>` names (VERIFIED: lodCount 3). Sidecar `<file>.jd-scatter.json` carries model/lods/cull.
  Shadow distances and align-to-normal not done.
- 2026-11-30 T8: measured defaults — Unreal 5.8.4 AgentMaxSlope 44° (radius 34 cm, height 144);
  Unity 6000.4.8f1 agentSlope 45° (climb 0.75, radius 0.5, height 2). River-project probes were
  off the navmesh before any volume (carved channels too steep) — useless control; a flat checker
  scene gives 8/8 → 0/8. Unreal navmesh doesn't build in one-shot -ExecutePythonScript (async
  over ticks): check reads volumes back instead. A spawned NavModifierVolume has a 200 cm
  CubeBuilder brush and NavArea_Null by default.
- 2026-11-30 T9–T11: ramp blends towards start + (end − start) × arc-length fraction of the nearest
  polyline point; gamma = w^gamma. Ctrl uses egui `command` (⌘ on macOS, as the brush's ⌘+wheel).
  T10 warning only for float files (quantised ones need range_m anyway). T11: coarse vertex =
  min over ±step window ⇒ convex blends stay below the fine surface (proved in the unit test).

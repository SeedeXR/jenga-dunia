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
| T4 | 4 | colour (tint) + wetness: wetness from water layers (+ paint), colour painting (`jd.paint.colour@1`), viewport darkening/gloss, exports (tint.png, wetness.png) to Unreal + Blender | todo |
| T5 | 5 | automatic texturing rules (slope/height ranges on a material row) + slope filter on paint brushes | todo |
| T6 | 6 | scatter assets with LODs: Unity tree prototype from the user's model + LODGroup; Unreal instanced foliage (HISM); LOD / shadow distances | todo |
| T7 | 7 | info under the cursor: `terrain.sample` + Studio hover readout (height, slope, material weights, water) | todo |
| T8 | 8 | walkable mask: `jd.mask.walkable@1` (slope, water, holes, paint) → Unity NavMeshModifierVolume / Unreal NavModifierVolume; headless checks | todo |
| T9 | addendum | sculpt feel (from the release's editor scripts): two-point ramp (drawable, ramps only along the stroke), Shift = smooth / Ctrl = invert while sculpting, brush falloff gamma | todo |
| T10 | addendum | import sanity: warn when a heightmap's max is ≤ 2 m (0–1 normalised; scale it), height scale/offset on import | todo |
| T11 | addendum | conservative collision/occluder mesh LODs: min-filtered heights (never above the visible surface) for engines | todo |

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

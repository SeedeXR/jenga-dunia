# Plan — finish Terrain3D leftovers, then World Machine / Gaea features (owner, 2026-11-30)

Owner: "proceed with finishing terrain3d features when done, work on the gaea and world machine
features". Research: `docs/research/world-machine-gaea-2026-11-30.md` (ranked list, evidence).
Rules as ever: research first, evidence tags, code-review + ponytail before push, gates, CI before
the next push, engine headless checks after importer edits, view every figure. Never run engine
checks while the gates run.

## Stages

| # | Item | Status |
|---|------|--------|
| F1 | Scatter align-to-ground: tilt instances by the ground normal (GLB, Unreal CSV Pitch/Roll; Unity trees cannot tilt — warn) | done: align (GLB, Unreal NX/NY/NZ, Unity warns) |
| F2 | Shadow distances for scattered instances (research what each engine exposes per instance) | done: cast_shadows on/off (no per-instance shadow distance in either engine) |
| F3 | Navigation for tiled exports: a nav.json per tile in the tile's own frame | done: nav.json per tile |
| F4 | Engine agent slope from nav.json: Unity agent type on the NavMeshSurface; Unreal RecastNavMesh | done: Unity "Jenga Dunia" agent type, Unreal RecastNavMesh / CDO |
| G1 | River / lake flow maps (texture beside the water mesh) | done: water_flow.png, Manning n 0.040 (Chow), both engines import linear |
| G3 | Tiles sharing their border row (+ overlap) | done: shared_edges default, tile_of resample, Unity 257 tile |
| G11 | Material ID map | done: material_id.png + ids |
| G9 | Seamless / tileable terrain | done: jd.filter.seamless@1 |
| G5 | Insolation (sunlight over a year) | done: jd.analysis.sunlight@1, 1.1 s at 512² |
| G6 | Stamp scattering (bomber) | done: jd.shape.bomber@1 (heights above local ground) |
| G7 | Match a reference terrain | done: jd.filter.match@1 histogram/range |
| G8 | Heal 8-bit banding | done: jd.filter.heal@1 (gentle ground) |
| G10 | Palette from a photo | done: textures.palette (+ height-band rows) |
| G4 | Glaciers | done: jd.erosion.glacier@1 SIA on ≤128² + Hallet erosion |
| G13 | Road / path meshes | done: roads.fbx/glb ribbons + roads.json, both engines; top-of-cell heights |
| G12 | Region builds | done: region_m on export_heightmap / export_mesh (tie point moves) |
| G2 | Overhangs and cliff meshes | done: cliffs.fbx/glb, base heightfield lowered, Unity 0 under |

## Log
- 2026-11-30 F1–F4 pushed (02e7792). Unity NavMesh.CreateSettings returns a copy: the slope must be
  written into ProjectSettings/NavMeshAreas.asset (SerializedObject) to take effect.
- G1: Manning n 0.040 = Chow 1959 "clean, winding" normal (0.033–0.045; SDSU / Oregon State
  reproductions). S capped 0.1 so falls don't set the scale.
- 2026-11-30 G4: A = 2.4e-24 Pa⁻³ s⁻¹ (75 MPa⁻³ a⁻¹, Cuffey & Paterson 2010 via citing papers);
  gradient 0.007 and Hallet K 1e-4 INFERRED. Full-res SIA impossible (dt 0.0015 yr at 4 m), so a
  ≤128² coarse grid. Hills 32–462 m: ELA 300 → ice field; ELA 420 → tiny caps (physical).
- Stale optional files in export folders: fixed, the profile export removes the ones it does not write.
- G13/G2: bilinear heights sink under an engine landscape (Unity triangulates cells): read the
  higher of the two diagonal splits (roads −0.10 → −0.006 m; cliffs 813 → 0 vertices under).
  Engine profiles are corner-aligned (Unity 2ⁿ+1, Unreal extent/(size−1)); GLB terrain mesh is
  cell-centred — do not mix them.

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
| G1 | River / lake flow maps (texture beside the water mesh) | todo |
| G3 | Tiles sharing their border row (+ overlap) | todo |
| G11 | Material ID map | todo |
| G9 | Seamless / tileable terrain | todo |
| G5 | Insolation (sunlight over a year) | todo |
| G6 | Stamp scattering (bomber) | todo |
| G7 | Match a reference terrain | todo |
| G8 | Heal 8-bit banding | todo |
| G10 | Palette from a photo | todo |
| G4 | Glaciers | todo |
| G13 | Road / path meshes | todo |
| G12 | Region builds | todo |
| G2 | Overhangs and cliff meshes | todo |

## Log

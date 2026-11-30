# World Machine and Gaea: features Jenga Dunia lacks (2026-11-30)

Static study of the owner's installers in `installables/` — names, help text, file formats and
Ghidra-recovered symbols only; nothing was installed or run, no code or algorithm was taken from the
disassembly. Scope rule: features that matter for Blender, Unreal or Unity output.

- **World Machine Basic 4.0.67** (build 4067, "Dragontail Peak"; `Info.plist`, `WhatsNew.txt`).
- **Gaea 2.3.1.0** (`Gaea.dll` / `Gaea.Nodes.dll` version resources).

Tags: VERIFIED = seen in a shipped binary or resource (quotes below were re-checked against the
extracted text); INFERRED = from names or analogy.

| # | Feature | Evidence | Why for the engines | Size |
|---|---------|----------|---------------------|------|
| 1 | **River / lake flow maps** — a texture of water direction and speed beside the water mesh | WM: "export your river and lake geometry and flow map for your renderer, game, or simulation" (VERIFIED); Gaea `FlowMap`, `FlowMapClassic` nodes (VERIFIED). Jenga Dunia has flow and discharge but no flow-map texture | Unreal Water, Unity water shaders and Blender animate rivers from flow maps | S–M |
| 2 | **Overhangs and cliff meshes** — a vector-displaced surface split into a heightfield plus separate cliff meshes | WM: "Convert from a vector displacement map to a heightfield surface with optional cliff meshes", "Overhang areas (>=90deg) are always included"; Ghidra: outputs Base Heightfield, Cliff mesh, Cliff mask, Cliff-mesh mask (VERIFIED) | Landscapes are heightfields; overhangs must be static meshes placed on them | L |
| 3 | **Tiles that share their border row**, overlap blending, tileset import | WM: "Each tile's edge vertices should match the adjacent tiles on the border" (VERIFIED); Gaea `TileInput` (VERIFIED). Our profiles say tiles are plain cuts | Unity neighbour terrains (2ⁿ+1, matching borders), World Partition | S |
| 4 | **Glaciers** | Gaea `Glacier`: "creates flowing glaciers on mountain tops" — Thickness, Breakage, Flow Breakage, Substructure (VERIFIED). Our `environments.md`: "Not modelled: glaciers" | Alpine worlds | M |
| 5 | **Insolation (sunlight over time)** | Gaea `Sunlight`: sunlight summed over up to 365 days, Latitude, North (VERIFIED) | Drives snow melt, vegetation masks | S–M |
| 6 | **Stamp scattering** — one shape many times | Gaea `Bomber` (count, size/rotation ranges, Random/Grid, blend); WM `ProbScatter` (VERIFIED) | Dune fields, boulder fields, crater fields as relief | S–M |
| 7 | **Match a reference terrain** | Gaea `Match` (height, histogram); WM `Mimic` (Match Elevations, Match Roughness, Detail Fidelity; Ghidra) (VERIFIED). Our `terrain.measure` only measures | Blend a generated insert into a real DEM | S–M |
| 8 | **Heal 8-bit banding** | Gaea: rebuilds 8-bit data with 16-bit fidelity (VERIFIED) | Old 8-bit heightmaps imported into engines | S–M |
| 9 | **Seamless / tileable terrain** | Gaea `Seamless`, `Repeat`; WM `LocalTiling` (VERIFIED) | Repeating backdrops, tiled worlds | S |
| 10 | **Palette from a photo** | Gaea `Synth`, `SatMap` (VERIFIED) | Colour maps for the baked albedo | S |
| 11 | **Material ID map** | WM: "Material ID now exported as bytemap" (VERIFIED); our lack of it INFERRED | One-channel ID splats for custom engine shaders | S |
| 12 | **Region builds** | Gaea `RegionManager`, WM `RenderExtent` (names VERIFIED, behaviour INFERRED) | Rebuild one area of a big world | M |
| 13 | **Road / path meshes** | WM `PathExtruder`, `PathMesh` (names VERIFIED, behaviour INFERRED). We carve roads and export GeoJSON | Road meshes for Unreal / Unity | M |

Minor: Gaea's Unreal node picks the nearest Unreal size (we warn); Gaea `IceFloe`, `Island`.

**Not analysed.** Gaea's installer is Inno Setup 6.5 (innoextract stops at 6.3.3): its LZMA2 stream
was decompressed and 182 executables carved out, but the file table was not parsed. Gaea's
assemblies are Babel-obfuscated, so UI strings were not read (type and member names and a plain
182-node help JSON were). Gaea's CUDA / SYCL libraries were not analysed. World Machine Basic is the
reduced edition: Pro-only export features appear as strings only. Ghidra ran on WM's
`DevicesStandard` plugin (arm64 slice, 12 824 functions).

Raw material (session scratch, not kept): extracted help text, device classes, node docs and the
extraction scripts.

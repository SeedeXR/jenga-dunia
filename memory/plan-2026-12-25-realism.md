# Plan 2026-12-25 — realism pass (loop until every stage is done)

Owner's request: review the codebase, find what to improve and fix, without regressions or trouble
for interoperability. Named effects: displacement mapping, alpha mapping, soft shadows (PCSS),
ambient occlusion, planar reflection for water, flow maps for waterfalls, mist and spray particles,
waves hitting rocks, volumetric lighting, emissive bloom, noise displacement, subsurface scattering,
desert and land dust (wind, storms, settling on surfaces afterwards), volcano smoke, boiling and
flowing emissive lava with a flow map and cooling, sand particles. Key properties editable in Jenga
Dunia AND after export in Blender, Maya, Unity, Unreal. Tested as usual, code review + ponytail
review, every finding fixed, before each commit.

## Survey (2026-12-25, main at 0c57659)

Has: Studio's own wgpu renderer (`apps/studio/src/viewport.rs`, `post.rs`): GGX PBR, 4 detail tiles
with anti-tiling, sky dome, distance fog, bloom / exposure / vignette (session only, never saved),
Gerstner sea with baked foam, falls as static ribbons, rain lines. Engine profile export with
materials.json, water + `water_flow.png`, caves, roads, cliffs, nav.
Missing: shadows, AO in the viewport, reflections, volumetric light, SSS, parallax / displacement,
alpha maps, animated falls, every particle system, animated lava, dust. `grep` finds none of them.
Also stale: ADR-0009 (out-of-process plugins) contradicts the shipped plugin system.

## Design

One typed document, `Effects`, saved with the project's look (`scene.json` → `look.effects`,
`project.set_look`), read by Studio's renderer and written by the export as `effects.json` with SI
units and a stable schema. Each engine's importer turns it into that engine's own editable objects.
Emitters are computed by the core from the world (`effects.plan`), so Studio and the four engines
place the same mist, surf, dust and smoke. Everything off = today's render, bit for bit.

## Formulas and evidence

- Dust threshold: u*t = A_N·sqrt((ρp−ρa)/ρa·g·D + γ/(ρa·D)), A_N 0.111, γ 2.9e-4 N/m (Shao & Lu 2000
  and Kok & Renno 2006, read in Kok et al. 2012, arXiv 1201.4353, eq. 2.8) VERIFIED.
- Sand flux: Q = C_K·ρa/g·u*³·(1−u*t²/u*²)(1+u*t/u*), C_K 2.61 (Kawamura / White, same review, table 2.1) VERIFIED.
- Size regimes: long suspension < 20 µm, short 20–70 µm, saltation 70–500 µm (same review) VERIFIED.
- Plume height: H = 0.304·MER^0.241 km, MER kg/s (Mastin et al. 2009, table 1 of Aubry et al. 2023) VERIFIED.
- PCSS: w = (d_recv − d_block)·w_light/d_block (Fernando 2005, NVIDIA) VERIFIED. A directional light
  uses w = (d_recv − d_block)·2·tan(angle/2): geometry of the sun's disc, 0.53° real. DERIVED.
- Water F0 0.02, Beer–Lambert absorption: already in the renderer.
- Waterfall mist and surf splash rates: no source found. From falling-water / wave energy, tagged [E].

## Stages (tick when committed with gates green)

- [x] S1 core: `Effects`, validation, physics, `effects.plan`, saved in the look, tests, schemas
- [x] S2 light: sun shadow map + PCSS, AO, subsurface, volumetric light, bloom saved
- [x] S3 surface: parallax displacement from the tiles' height, noise displacement, alpha maps
- [x] S4 water: planar reflection, flow-mapped falls and rivers, surf on rocks
- [x] S5 particles: mist, spray, surf, dust, sand, smoke; dust settling; lava flow, boil, crust
- [x] S6 Studio: Effects card for every property, presets, saved
- [x] S7 export: effects.json + textures; Blender, Unity, Unreal, Maya importers with editable
      properties; headless checks in all four
- [x] S8 docs with viewed figures, ADR-0009 superseded, Playwright, performance numbers, final review

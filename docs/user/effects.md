# Effects: light, water, sand, dust, lava and smoke

Every effect is off by default, and an untouched project draws as it always has. Turn them on in Studio's **Effects** card, or from the CLI, MCP or a script with `project.set_look { effects }`. They are saved with the project (`scene.json` → `look.effects`).

## In Studio

![Studio's Effects card, showing the light properties, beside a volcanic coast with lava running from the summit, a smoke column downwind, blowing sand and a waterfall into the sea](images/desktop-effects.png)

- **Look** starts from a preset: clear day, waterfall, stormy coast, desert wind, dust storm, after the storm, eruption. Presets keep your colours and sand layer. **Off** removes everything.
- **Show** picks the group whose properties are listed: light, surface, water, lava, dust, smoke. Hover a property to read what it does; double-click its slider to return to the default.
- **Exposure**, **Bloom** and **Vignette** stay on the Sun card and are saved too.

The viewport follows a slider at once. The look is saved, and the effects placed in the world again, 400 ms after you stop.

## What each effect needs

| Effect | Properties | Needs |
|---|---|---|
| Soft shadows (PCSS) | `light.shadows`, `light.sun_angle_deg` | nothing |
| Ambient occlusion | `light.ao`, `light.ao_reach_m` | nothing |
| Light in the air | `light.volumetric`, `…_height_m`, `…_anisotropy` | nothing; shafts need shadows on |
| Bloom | `light.bloom`, `light.bloom_threshold` | nothing |
| Displacement | `surface.parallax_m` | a material with grain or a texture set |
| Noise displacement | `surface.noise_m`, `surface.noise_size_m` | steep ground: flat ground gets a tenth |
| Subsurface scattering | `surface.subsurface`, `tints.subsurface` | nothing |
| Reflections | `water.reflection`, `water.ripple` | a sea or lakes |
| Running water | `water.flow`, `water.breakup` | a waterfalls node; published `*_water` layers for rivers |
| Mist and spray | `water.mist`, `water.mist_rise`, `water.spray` | a waterfalls node that finds a fall |
| Waves on rocks | `water.surf`, `water.surf_height` | a sea-level node, and deep water at the foot of the shore |
| Lava | `lava.flow`, `boil`, `bubble_m`, `crust`, `glow`, `temperature_k` | a lava node |
| Blowing sand and dust | `dust.sand`, `dust.dust`, `dust.gust`, `grain_um`, `dust_um`, `roughness_mm` | wind above the threshold that lifts the grain |
| Dust storm | `dust.storm`, `tints.dust` | nothing |
| Settled dust | `dust.settle` | nothing; it lies on flat and sheltered ground |
| Smoke | `smoke.amount`, `ash_kg_s`, `rise_mps`, `darkness` | a lava node: smoke rises from its vents |

An effect that is on but has nothing to work with is reported, not ignored: `effects.plan` answers with the warning `W_EFFECTS_IDLE` and says what is missing.

## From the CLI

```
$ jd op effects.fields                      # every property: unit, range, default, help; and the presets
$ jd op project.set_look --project W.jdproj --params '{"effects": {"dust": {"sand": 1, "gust": 1.5}}}'
$ jd op effects.plan --project W.jdproj     # where the emitters stand, and the maps the effects read
```

`effects` replaces the whole set: a property you leave out returns to its default.

## In Blender, Maya, Unity and Unreal

`effects.export` writes `effects.json` and its maps. A profile export carries them too with `"effects": true`; Studio's **Export** adds that by itself when the look has effects.

```
$ jd op effects.export --project W.jdproj --params '{"dir": "effects"}'
$ jd op terrain.export_profile --project W.jdproj --params '{"profile": "unity", "dir": "unity", "water": true, "effects": true}'
```

![The world above in Blender, Maya, Unity and Unreal after import: the same lava, smoke column, blowing sand, falls and sea in each](images/effects-engines.png)

Each importer builds native objects and puts every property in one place. Change one there and what it drives follows.

| | Bring it in | Edit it on |
|---|---|---|
| **Blender** | File ▸ Import ▸ **Jenga Dunia project** (its **Effects** box), or **Jenga Dunia effects (.json)** on selected meshes | the `JD Effects` empty: Object Properties ▸ Custom Properties. Each particle object's modifier also has Size, Speed, Life, Gravity, Drag, Wind and Opacity |
| **Maya** | `jd_maya.import_project(…)`, or `jd_effects.import_effects("…/effects.json", terrain=[…])` | the `JD_Effects` node: Channel Box. The same seven factors are on each particle shape |
| **Unity** | copy `integrations/unity` into `Assets`; **Assets ▸ Jenga Dunia ▸ Import effects…** on a terrain at the origin (the profile import does it for you) | the **Jenga Dunia Effects** component on `JD Effects`; each emitter is an ordinary Particle System |
| **Unreal** | `import jd_effects; jd_effects.build("…/unreal")` with the Landscape in place | the parameter collection `MPC_JD_Effects`; then `jd_effects.apply()` for the sun, fog, post and mirror. `jd_effects.set_property("light_bloom", 0.4)` does both. The seven factors are on each `MI_JD_<kind>` |

Importing again replaces the last import, so change a look in Jenga Dunia, export and import as often as you like; edits made in the engine are replaced too. Blender packs the maps into the `.blend`; Maya keeps them in its project's `sourceimages/JengaDunia/<world>`, with the ground's own texture in a `terrain_1`, `terrain_2`… folder for each import. Keep that folder with your Maya scene. Only the effects are replaced: importing a project again in Blender or Maya adds its terrain beside the earlier one, so delete the old one if you no longer want it. For a tiled Unity world, import the tiles first, then the effects: every terrain in the scene is covered.

The particles are not simulated: a particle under wind, drag and gravity has a formula for its path, and every program uses the same one. Scrub or render any frame and it is the same.

Some properties are worked into the export itself (`ao_reach_m`, `mist_rise`, `surf_height`, `temperature_k`, `gust`, `grain_um`, `dust_um`, `roughness_mm`, `emitters`, `ash_kg_s`, `rise_mps`, `darkness`). Their tooltips say so. Change them in Jenga Dunia and export again, or edit the particles.

What differs:

| | Blender | Maya | Unity | Unreal |
|---|---|---|---|---|
| Soft shadows | sun angle | sun angle | baked shadows only; realtime softness is the pipeline's | sun angle |
| Haze | volume, thinning with height | Viewport 2.0 fog, even | fog, even | height fog, volumetric |
| Noise relief | displacement | displacement (when rendered) | light and shade only | bent normals |
| Bloom, exposure | compositor (Blender 5; before it, exposure only) | bloom; exposure on the sun | URP only | post process volume |
| Vignette | compositor (Blender 5) | none | URP only | post process volume |
| Reflections | ray tracing | ray tracing (when rendered) | planar mirror of the sea | planar, with **Support global clip plane** on in the project settings; otherwise Lumen or screen space |

## What it costs

Measured on an Apple M4 (10 cores, 16 GB), release build. `cargo test --release -p jd-studio --test effects frame_times -- --ignored --nocapture` repeats the first table.

| Look | Frame at 1600×1000 |
|---|---|
| Off | 1.4 ms |
| Eruption, clear day, after the storm | 5–7 ms |
| Waterfall, stormy coast, desert wind | 8–9 ms |
| Dust storm | 14 ms |

On a 4096² world, `effects.plan` takes under 2 s for the particles and about 5 s more for each of ambient occlusion and settled dust, in 0.9 GB. Studio plans on the preview it shows, so it does not wait for that.

## Where the numbers come from

- **Sand and dust** move only where the wind's friction velocity passes the fluid threshold u\*t of Shao & Lu (2000), and in proportion to the Kawamura flux, both as given in Kok et al. (2012), arXiv 1201.4353.
- **Smoke** climbs to 0.304·M^0.241 km for M kg/s of ash (Mastin et al. 2009).
- **Shadows** widen with the distance to what casts them, by the sun's angular size (percentage-closer soft shadows, Fernando 2005).
- **Lava** moves as a thin viscous sheet, ρ·g·d²·S/3η, and its colour is a black body's at its temperature.
- **Mist, spray and surf amounts** are estimates: no measured rates were found. They scale with the fall's drop and width, and the waves' height.

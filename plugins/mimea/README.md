# Mimea vegetation (plugin)

Plants a Jenga Dunia world with [Mimea](https://github.com/SeedeXR/mimea-3d) vegetation.

- **The operation.** `terrain.mimea` gives each point of a mask a species its habitat admits: land, or a sea plant's measured depth band.
- **Local conditions.** Each plant carries the wind its spot on the terrain gets (MicroMet) and the water flow on the seabed (Airy waves).
- **Output.** It writes the `mimea-instances` and `mimea-weather` files and the plants' assets.
- **Engines.** The add-ons below place the plants with Mimea's own importers, so they move.

User guide: [docs/user/mimea.md](../../docs/user/mimea.md). The shared format is specified in Mimea's `integrations/JENGA_DUNIA.md`.

| | |
|---|---|
| `src/model.rs` | Habitat picking; terrain wind; near-bed water; where a plant stands on each engine's terrain (`Ground`); the file writers. Unit tests. |
| `src/lib.rs` | The `terrain.mimea` operation. It runs the `mimea` binary for `info` and the variants, in parallel. An end-to-end test uses a stand-in binary. |
| `blender/jenga_dunia_mimea/` | Blender add-on: **Object ▸ Jenga Dunia ▸ Plant with Mimea** on a terrain the bridge imported. `blender/test_mimea.py` is its headless test. |
| `unreal/jd_mimea.py` | Unreal: `jd_mimea.place(plants.json)` beside the Landscape. `scripts/unreal-import-check.sh --mimea` runs `verify`. |
| `unity/Editor/JengaDuniaMimea.cs` | Unity: `JengaDunia.Mimea.Place(...)` on the Terrain. `scripts/unity-import-check.sh --mimea` runs `Check`. |
| `maya/jd_mimea_maya.py` | Maya: `jd_mimea_maya.plant(group, species)` on a terrain `jd_maya.py` imported. `mayapy jd_mimea_maya.py` runs the headless check. |

The engine checks need Mimea installed. Set these variables:
- `MIMEA_BIN` (the binary);
- `MIMEA_PRESETS` (its `presets/`);
- `MIMEA_BLENDER`, `MIMEA_UNREAL`, `MIMEA_UNITY`, `MIMEA_MAYA` (Mimea's `integrations/<engine>` folders).

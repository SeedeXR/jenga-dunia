# Plugins

Jenga Dunia grows through plugins, as Blender, Maya, Unreal and Unity grow through add-ons. A plugin:

- adds operations to the core: every client offers them like the core's own, including the `jd` CLI, the MCP server for agents, Studio and the desktop app;
- brings its own add-on for each engine or DCC it supports;
- carries its own tests and documentation.

Each plugin lives in its own folder here.

| Plugin | Adds | Engines | Guide |
|---|---|---|---|
| [`mimea`](mimea/) | `terrain.mimea`: plants a world with [Mimea](https://github.com/SeedeXR/mimea-3d) vegetation. Each plant gets a species by habitat, plus the wind its spot on the terrain gets and the water flow on the seabed. | Blender, Unreal, Unity, Maya | [Mimea vegetation](../docs/user/mimea.md) |

## See what is installed

```
$ jd --json op plugins.list
{ "plugins": [ { "id": "mimea", "name": "Mimea vegetation", "version": "0.1.0", "ops": ["terrain.mimea"],
                 "engines": { "blender": "blender/jenga_dunia_mimea", "maya": "maya/jd_mimea_maya.py", … },
                 "tools": [ { "name": "mimea", "env": "MIMEA_BIN", "required": false, … } ],
                 "found": [ "/Users/…/mimea/build/mimea" ], … } ] }
```

Studio's left column has a **Plugins** section listing the same: each plugin's version, its operations, its engines, and whether the tools it calls are installed. A plugin's own controls in Studio appear only when it is in the build. Example: the Mimea row in the Scatter section.

## How plugins are built

Plugins are Rust crates compiled into `jd`. There is no run-time loading, which keeps them fast and type-checked.

- `crates/jd-plugins` registers every plugin beside the core's operations and adds `plugins.list`. The CLI, MCP server, Studio and desktop app all serve `jd_plugins::registry()`.
- Each plugin is a Cargo feature of `jd-plugins`, all on by default. To build without one, depend on `jd-plugins` with `default-features = false, features = [...]`, listing only the plugins you want.
- An installable, out-of-process format is the upgrade path, for plugins that must install without rebuilding `jd`: a manifest plus a command, speaking JSON over stdio. Nothing needs it yet.

## Writing a plugin

A plugin `<id>` is a folder `plugins/<id>/`:

```
plugins/<id>/
├── plugin.json        manifest (below)
├── Cargo.toml         crate `jd-plugin-<id>`, depending on jd-core / jd-terrain / jd-types as needed
├── src/lib.rs         pub const MANIFEST = include_str!("../plugin.json"); pub fn register(&mut Registry)
├── blender/           its Blender add-on (a Blender extension: blender_manifest.toml + __init__.py)
├── unreal/            its Unreal Python module
├── unity/Editor/      its Unity editor scripts
├── maya/              its Maya Python module
└── README.md
```

1. **The crate.** `register` adds operations with `Registry::register`, exactly as the core's built-ins are written in `crates/jd-core/src/ops.rs`.
   - Each operation gets typed params with `#[serde(deny_unknown_fields)]` and doc comments on every field. Those comments become the JSON schema that agents and the UI read.
   - Errors are `JdError`s with a `why` and a `next`.
   - Warnings are `W_*` codes.
   - Read layers with `ctx.with_layer`, and the project with `ctx.with_project`.
2. **Hook it in.** Three small edits:
   - In `crates/jd-plugins/Cargo.toml`, add `jd-plugin-<id> = { path = "../../plugins/<id>", optional = true }`, a feature `<id> = ["dep:jd-plugin-<id>"]`, and the feature in `default`.
   - In `crates/jd-plugins/src/lib.rs`'s `COMPILED`, add `#[cfg(feature = "<id>")] (jd_plugin_<id>::MANIFEST, jd_plugin_<id>::register),`.
   - The workspace already includes `plugins/*`.
3. **Regenerate the schemas**:
   - `cargo run -p jd-cli -- schema --write schemas/v1`
   - `(cd apps/desktop && pnpm types:gen)`
4. **Engine add-ons** act on what the core bridges import, and each core bridge tells them where it came from:
   - Blender: the bridge's terrain objects carry `jd_project`, `jd_layer`, `jd_step` (the mesh's grid step) and, for a region, `jd_region` and `jd_region_centred`. A plugin add-on works on the active object and calls `jd` through the bridge's `jd_binary()` and `run_jd()`.
   - Maya: `integrations/maya/jd_maya.py`'s terrain group carries the `jdProject`, `jdLayer` and `jdStep` attributes.
   - Unreal: the exported frame starts at the Landscape's location, its north-west corner. A world-centred mesh goes at that location + (extent_x × 50, extent_y × 50, 0) cm.
   - Unity: the Terrain's corner is the south-west. A world-centred glTF/FBX goes at the corner + (extent_x / 2, 0, extent_z / 2), turned 180° about Y, because Unity's model import mirrors x.
   - Engines draw terrains from corner-aligned samples, while the mesh export puts its vertices at cell centres. Anything placed on the ground must use the engine's own grid. See `plugins/mimea/src/model.rs` (`Ground`).
5. **Tests**, which are part of a plugin and not optional:
   - unit tests of its model;
   - an end-to-end test of each operation through the registry;
   - for each engine it supports, a headless check that imports real output and measures it. Follow `scripts/unreal-import-check.sh`, `scripts/unity-import-check.sh`, the Blender `test_*.py` scripts and the Maya `mayapy` checks.
   - `crates/jd-plugins`' own test checks that every plugin registers the operations its manifest promises and that its engine add-ons and docs exist.
6. **Docs**: a user guide in `docs/user/`, with real output and pictures you have looked at, linked from the manifest's `docs`.

### `plugin.json`

| Field | |
|---|---|
| `id` | Stable id: the folder name and the Cargo feature. |
| `name`, `version`, `description`, `authors`, `license`, `homepage` | What `plugins.list` and Studio show. The version is the plugin's own. |
| `jd` | The Jenga Dunia versions it works with, as a semver requirement. |
| `ops` | The operations it registers; the `jd-plugins` test holds it to this list. |
| `tools` | External programs it calls: `name` (looked up on PATH), `env` (the variable that points at it), `required`, `why`. `plugins.list` reports where each was found. |
| `engines` | Its add-on for each engine or DCC (`blender`, `unreal`, `unity`, `maya`), as paths relative to the plugin folder. |
| `docs` | Its user guide, relative to the plugin folder. |

Plugins are MIT, like the core. A Blender add-on is GPL-3.0-or-later, because Blender requires that of add-ons, and it talks to the core only through the `jd` CLI.

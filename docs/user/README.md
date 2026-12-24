# User documentation

| Guide | Covers | Status |
|---|---|---|
| [CLI quickstart](cli-quickstart.md) | create/open projects, run operations, diagnostics, exit codes | Phase 1 (real output) |
| [Environments](environments.md) | soil, weather and climate, sand deserts, snow-capped mountains, volcanoes and lava: which nodes, which settings, what is not modelled | real runs, linked |
| [Reading a landscape](reading-a-landscape.md) | building a world from a reference photo, 360° panorama or video: metadata, the reading sheet, landform recipes, real exemplars to measure against | real measurements |
| [MCP setup](mcp-setup.md) | registering `jd-mcp` with Claude Code and other agents, scopes, workspace confinement | Phase 1 (real output) |
| [Desktop app](desktop-app.md) | first working build: project → generate → viewport → export; how the UI is tested | Phase 2 (real screenshot) |
| [Blender bridge](blender.md) | GPL add-on that imports a project through the `jd` CLI; headless round-trip test | Phase 4 (Blender 5.2, real output) |
| [Plugins](../../plugins/README.md) | the plugin ecosystem: what a plugin is, `plugins.list`, writing one (crate, manifest, engine add-ons, tests) | Mimea is the first |
| [Effects](effects.md) | shadows, haze, reflections, running water, mist, surf, blowing and settled sand and dust, lava, smoke: what each needs and how to set it | Studio's render tests |
| [Mimea vegetation](mimea.md) | plants by habitat with each plant's terrain wind and seabed water, in Blender, Unreal, Unity and Maya through Mimea's importers; the shared file format; cost | real runs, headless engine checks |
| Desktop tutorials | Figma-annotated screenshots and screen recordings per workflow | after the workflow panels exist |

Rule for this folder: every command output and screenshot is captured from the real build that the guide describes; nothing is mocked.

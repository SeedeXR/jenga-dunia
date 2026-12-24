# ADR-0018 — Plugins are built-in crates under `plugins/`

**Status:** Accepted · 2026-12-19 (owner decision: "Built-in crates") · supersedes ADR-0009 for plugins that extend Jenga Dunia itself

## Context

ADR-0009 planned every plugin as a separate process speaking JSON-RPC. The first real plugin, Mimea vegetation, needed the graph, the layers and the exporters, and its engine scripts beside it. The owner asked for an ecosystem like Blender's, Maya's, Unity's and Unreal's, with each plugin in its own folder.

## Decision

A plugin is a folder `plugins/<name>/`: a Rust crate, a `plugin.json` manifest and the engine scripts it needs (`blender/`, `maya/`, `unity/`, `unreal/`). `jd-plugins` registers them at build time behind Cargo features, so their operations appear in the CLI, MCP and Studio alike.

## Consequences

- Type-checked and as fast as the core; tested by the same gates.
- Adding a plugin means rebuilding `jd`.
- ADR-0009 still holds for what must not be linked in: licence-incompatible code (the GPL Blender add-ons) and other programs. The Mimea plugin runs the `mimea` program that `MIMEA_BIN` or `PATH` names; a request can never name a program to run.

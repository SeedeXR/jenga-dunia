//! Jenga Dunia's plugins: every plugin in `plugins/` compiled into this build — one Cargo feature
//! each, all on by default — registered beside the core's operations, so the CLI, the MCP server,
//! Studio and the desktop app offer them like any other operation. `plugins.list` reports them
//! (their `plugin.json` manifests) and whether the external tools they call are installed.
//!
//! A plugin is a crate with a `plugin.json` and a `pub fn register(&mut Registry)`, plus whatever
//! it brings for the engines and DCCs (`blender/`, `unreal/`, `unity/`, `maya/`); `plugins/README.md`
//! is the guide to writing one.
//!
//! ponytail: plugins are compiled in (a feature per plugin), not loaded at run time; an
//! out-of-process protocol (manifest + command, JSON over stdio) is the upgrade when plugins must
//! install without rebuilding `jd`.

use jd_core::{Registry, Scope};
use serde::{Deserialize, Serialize};

/// A plugin's `plugin.json`.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Manifest {
    /// Stable id (its folder under `plugins/` and its Cargo feature).
    pub id: String,
    /// Display name.
    pub name: String,
    /// The plugin's own version.
    pub version: String,
    /// What it does.
    pub description: String,
    /// Who wrote it.
    #[serde(default)]
    pub authors: Vec<String>,
    /// SPDX licence.
    pub license: String,
    /// Where to read more.
    #[serde(default)]
    pub homepage: Option<String>,
    /// The Jenga Dunia versions it works with (a semver requirement).
    pub jd: String,
    /// The operations it adds.
    pub ops: Vec<String>,
    /// External programs it calls.
    #[serde(default)]
    pub tools: Vec<Tool>,
    /// Its add-on for each engine or DCC, relative to the plugin's folder.
    #[serde(default)]
    pub engines: std::collections::BTreeMap<String, String>,
    /// Its user guide, relative to the plugin's folder.
    #[serde(default)]
    pub docs: Option<String>,
}

/// An external program a plugin calls.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Tool {
    /// Its executable's name (looked up on PATH).
    pub name: String,
    /// The environment variable that points at it, if any.
    #[serde(default)]
    pub env: Option<String>,
    /// Whether the plugin cannot work without it.
    #[serde(default)]
    pub required: bool,
    /// What it is needed for.
    #[serde(default)]
    pub why: String,
}

/// A plugin as `plugins.list` reports it.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Installed {
    /// Its manifest.
    #[serde(flatten)]
    pub manifest: Manifest,
    /// Each tool and where it was found (null = not found: from its env variable, else PATH).
    pub found: Vec<Option<String>>,
}

/// `plugins.list` result.
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PluginList {
    /// The plugins compiled into this build.
    pub plugins: Vec<Installed>,
}

/// A compiled-in plugin: its `plugin.json` and its registration.
type Compiled = (&'static str, fn(&mut Registry));

/// Every plugin in this build (one line per plugin, behind its feature).
const COMPILED: &[Compiled] = &[
    #[cfg(feature = "mimea")]
    (jd_plugin_mimea::MANIFEST, jd_plugin_mimea::register),
];

/// Every plugin's manifest (a malformed one is reported in its description rather than hidden).
pub fn manifests() -> Vec<Manifest> {
    COMPILED
        .iter()
        .map(|(m, _)| {
            serde_json::from_str(m).unwrap_or_else(|e| Manifest {
                id: "?".into(),
                name: "?".into(),
                version: "?".into(),
                description: format!("malformed plugin.json: {e}"),
                authors: Vec::new(),
                license: "?".into(),
                homepage: None,
                jd: "?".into(),
                ops: Vec::new(),
                tools: Vec::new(),
                engines: Default::default(),
                docs: None,
            })
        })
        .collect()
}

/// Register every plugin's operations, and `plugins.list`.
pub fn register_all(r: &mut Registry) {
    for (_, register) in COMPILED {
        register(r);
    }
    r.register::<jd_core::ops::builtin::NoParams, PluginList, _>(
        "plugins.list",
        "The plugins in this build (their plugin.json: id, version, the operations they add, their engine add-ons, the external tools they call) and whether those tools are installed",
        Scope::None,
        |_, _| {
            let plugins = manifests()
                .into_iter()
                .map(|manifest| {
                    let found = manifest
                        .tools
                        .iter()
                        .map(|t| {
                            t.env
                                .as_deref()
                                .and_then(std::env::var_os)
                                .map(std::path::PathBuf::from)
                                .filter(|p| p.is_file())
                                .map(|p| p.display().to_string())
                                .or_else(|| jd_core::diag::which(&t.name))
                        })
                        .collect();
                    Installed { manifest, found }
                })
                .collect();
            Ok((PluginList { plugins }, Vec::new()))
        },
    );
}

/// The core's operations and every plugin's: what the CLI, MCP, Studio and the desktop serve.
pub fn registry() -> Registry {
    let mut r = Registry::with_builtins();
    register_all(&mut r);
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use jd_core::{Context, Request};

    #[test]
    fn every_plugin_registers_what_its_manifest_promises() {
        let reg = registry();
        let ops: Vec<String> = reg.list().into_iter().map(|o| o.id).collect();
        let list = reg.invoke(
            &Context::default(),
            Request::new("plugins.list", serde_json::json!({})),
        );
        let list: PluginList =
            serde_json::from_value(list.result.unwrap_or_default()).unwrap_or(PluginList {
                plugins: Vec::new(),
            });
        assert_eq!(list.plugins.len(), COMPILED.len());
        for p in &list.plugins {
            assert!(
                !p.manifest.id.contains('?'),
                "malformed manifest: {}",
                p.manifest.description
            );
            assert_eq!(p.found.len(), p.manifest.tools.len());
            for op in &p.manifest.ops {
                assert!(
                    ops.contains(op),
                    "{} promises {op}, which it does not register",
                    p.manifest.id
                );
            }
            // Its engine add-ons and its guide exist where the manifest says.
            let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../plugins")
                .join(&p.manifest.id);
            for (engine, rel) in &p.manifest.engines {
                assert!(
                    dir.join(rel).exists(),
                    "{}: {engine} add-on {rel} missing",
                    p.manifest.id
                );
            }
            if let Some(d) = &p.manifest.docs {
                assert!(dir.join(d).exists(), "{}: docs {d} missing", p.manifest.id);
            }
        }
        #[cfg(feature = "mimea")]
        assert!(ops.contains(&"terrain.mimea".to_owned()));
    }
}

//! **Mimea vegetation**, a Jenga Dunia plugin (`plugin.json`): `terrain.mimea` plants a world with
//! [Mimea](https://github.com/SeedeXR/mimea-3d)'s vegetation — each point of a mask grows a species
//! its habitat admits, with the wind its spot on the terrain gets and the water flow on the seabed
//! ([`model`]) — and writes the files Mimea's importers read in Blender, Unreal, Unity and Maya
//! (this folder's `blender/`, `unreal/`, `unity/`, `maya/`). The two programs share files and
//! Mimea's command line, nothing linked.

pub mod model;

use jd_core::{Registry, Scope, Warning};
use jd_types::{ErrorCode, JdError, JdResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// This plugin's manifest (`plugin.json`).
pub const MANIFEST: &str = include_str!("../plugin.json");

/// `terrain.mimea` params.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainMimea {
    /// 0..1 density mask layer: where plants may grow (unset = everywhere, density 1).
    #[serde(default)]
    pub mask: Option<String>,
    /// Height layer: the plants' `y` and the terrain wind (null = flat, no terrain wind).
    #[serde(default = "default_layer_opt")]
    pub height: Option<String>,
    /// The species to plant; each point grows one whose habitat it lies in (weighted).
    pub species: Vec<MimeaSpecies>,
    /// The `mimea-instances` file to write (`.json`); relative paths resolve against the
    /// project's `exports/`. The weather (`<stem>_weather.json`) and the plants' assets
    /// (`<stem>_plants/`) go beside it.
    pub path: PathBuf,
    /// Sea layers, for sea plants: without them every point counts as land.
    #[serde(default)]
    pub sea: Option<MimeaSea>,
    /// Where bare preset names are looked up (searched recursively for `<name>.species`;
    /// unset: `MIMEA_PRESETS`).
    #[serde(default)]
    pub presets_dir: Option<PathBuf>,
    /// Terrain curvature length scale, metres: about half the distance from a ridge to the
    /// next valley (MicroMet's η).
    #[serde(default = "mimea_curvature")]
    pub curvature_m: f32,
    /// Asset formats Mimea writes (`glb`, `fbx`, `usda`).
    #[serde(default = "mimea_formats")]
    pub formats: Vec<String>,
    /// How far away the plants are still drawn, metres (the engines' cull distance).
    #[serde(default)]
    pub cull_m: Option<f32>,
    /// Whether the plants cast shadows (unset = the engine's default, yes).
    #[serde(default)]
    pub cast_shadows: Option<bool>,
    /// The engine whose terrain the plants stand on: its terrain is drawn from corner-aligned
    /// samples (Unity: a 2ⁿ+1 square; Unreal: the field's size), not the mesh export's cell
    /// centres. Unset = the mesh export (Blender, Maya, glTF) at `step`.
    #[serde(default)]
    pub engine: Option<jd_terrain::EngineProfile>,
    /// With `engine`: the profile export's `tiles` (tiles per side; 1 = one terrain).
    #[serde(default = "one_u32")]
    pub tiles: u32,
    /// With `engine` and `tiles` > 1: the profile export's `shared_edges`.
    #[serde(default)]
    pub shared_edges: bool,
    /// Without `engine`: the mesh export's `step` (`terrain.export_mesh` reports it; 1 = every
    /// sample), so the plants stand on the mesh the terrain was imported as.
    #[serde(default = "one_u32")]
    pub step: u32,
    /// Only this rectangle of the world, metres from the south-west corner `[u0, v0, u1, v1]` —
    /// a region import's (`terrain.export_mesh` `region_m`).
    #[serde(default)]
    pub region_m: Option<[f64; 4]>,
    /// Spacing, jitter, seed, time, slope band.
    #[serde(flatten)]
    pub scatter: jd_terrain::ScatterParams,
}

/// One species for `terrain.mimea`.
#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MimeaSpecies {
    /// A Mimea preset: a `.species` path (relative: the project's `assets/`, then
    /// `presets_dir`) or a bare name found under `presets_dir`.
    pub preset: String,
    /// Share where several species can grow (> 0).
    #[serde(default = "one_f32")]
    pub weight: f32,
    /// Seed variants to generate, 1..=16.
    #[serde(default = "three")]
    pub variants: u32,
    /// Where it grows; unset = what `mimea info` reports (land when it reports nothing).
    #[serde(default)]
    pub habitat: Option<model::Habitat>,
}

/// Sea layers for `terrain.mimea` (the sea-level node's outputs).
#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MimeaSea {
    /// Water depth layer, metres.
    pub depth: String,
    /// Wave exposure layer (0..2); unset = 1.
    #[serde(default)]
    pub exposure: Option<String>,
    /// Current direction layer (degrees clockwise from north, toward); unset = the wind's.
    #[serde(default)]
    pub current: Option<String>,
    /// Fetch for the waves, km; unset = a fully developed sea.
    #[serde(default)]
    pub fetch_km: Option<f32>,
}

/// The first file named `name` under `dir`, at most `depth` folders down (sorted, so stable).
fn find_file(dir: &Path, name: &str, depth: u32) -> Option<PathBuf> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .collect();
    entries.sort();
    entries
        .iter()
        .find(|e| e.is_file() && e.file_name().is_some_and(|n| n == name))
        .cloned()
        .or_else(|| {
            (depth > 0)
                .then(|| {
                    entries
                        .iter()
                        .filter(|e| e.is_dir())
                        .find_map(|d| find_file(d, name, depth - 1))
                })
                .flatten()
        })
}

fn mimea_curvature() -> f32 {
    240.0
}
fn mimea_formats() -> Vec<String> {
    vec!["glb".into(), "fbx".into()]
}
fn one_f32() -> f32 {
    1.0
}
fn three() -> u32 {
    3
}

/// `terrain.mimea` result.
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct MimeaReport {
    /// The instances file.
    pub path: PathBuf,
    /// The weather file.
    pub weather: PathBuf,
    /// The assets directory (null when no `mimea` binary was found).
    pub assets_dir: Option<PathBuf>,
    /// Plants placed.
    pub count: u64,
    /// Scatter points no species' habitat admitted.
    pub dropped: u64,
    /// Variant names, in the instances file's order.
    pub variants: Vec<String>,
    /// Instances file size, bytes.
    pub bytes: u64,
    /// Time spent in `mimea` (info and generation), milliseconds.
    pub mimea_ms: u64,
    /// The world weather written.
    pub sea: Option<model::SeaWeather>,
}

fn default_layer_opt() -> Option<String> {
    Some("height".into())
}
fn one_u32() -> u32 {
    1
}

/// Where `terrain.mimea` finds the `mimea` binary. Never from the request: a request that could
/// name the program to run would let any client — an MCP agent with the export scope — start any
/// executable on the host.
#[derive(Debug, Clone)]
pub enum MimeaBin {
    /// `MIMEA_BIN`, then `PATH` (every front end).
    Lookup,
    /// This binary, or none at all (tests).
    Fixed(Option<PathBuf>),
}

/// Register this plugin's operations, finding `mimea` through `MIMEA_BIN` or `PATH`.
pub fn register(r: &mut Registry) {
    register_with(r, MimeaBin::Lookup);
}

/// [`register`] with the binary chosen by the caller.
pub fn register_with(r: &mut Registry, mimea: MimeaBin) {
    r.register::<TerrainMimea, MimeaReport, _>(
        "terrain.mimea",
        "Plant Mimea vegetation (mimea-instances v1): scatter points from a density mask, give each a species its habitat admits (land, or a sea plant's depth band from `mimea info`), and the local wind (MicroMet: ridges faster, hollows slower, turned along slopes) and near-bed water flow (Airy waves × exposure + drift current); writes the instances, the world weather and, when the `mimea` binary is found, the plants' seed variants",
        Scope::Export,
        move |ctx, p| {
            if p.species.is_empty() {
                return Err(JdError::invalid("species", "give at least one species"));
            }
            if let Some(s) = p.species.iter().find(|s| !(1..=16).contains(&s.variants)) {
                return Err(JdError::invalid("variants", format!("`{}`: variants must be within 1..=16", s.preset)));
            }
            if let Some(f) = p.formats.iter().find(|f| !["glb", "fbx", "usda"].contains(&f.as_str())) {
                return Err(JdError::invalid("formats", format!("`{f}` is not one of glb, fbx, usda")));
            }
            if p.formats.is_empty() {
                return Err(JdError::invalid("formats", "give at least one format"));
            }
            if p.cull_m.is_some_and(|c| !(c > 0.0 && c.is_finite())) {
                return Err(JdError::invalid("cull_m", "must be positive"));
            }
            let (path, extent, wind, assets) = ctx.with_project(|proj| {
                let path = if p.path.is_absolute() { p.path.clone() } else { proj.root().join("exports").join(&p.path) };
                Ok((path, proj.doc.world.extent_m, proj.doc.world.wind, proj.root().join("assets")))
            })?;
            let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
            let bin = match &mimea {
                MimeaBin::Fixed(b) => b.clone(),
                MimeaBin::Lookup => env("MIMEA_BIN").or_else(|| jd_core::diag::which("mimea").map(PathBuf::from)),
            };
            let bin = match bin {
                Some(b) if !b.is_file() => return Err(JdError::new(ErrorCode::E_DEPENDENCY_MISSING, format!("no mimea binary at {}", b.display())).next("Fix MIMEA_BIN, or unset it to plant without assets.")),
                b => b,
            };
            // Presets: the param, MIMEA_PRESETS, else a `presets/` folder up to three levels above
            // the binary (Mimea's repository: build/mimea beside presets/).
            let presets = p.presets_dir.clone().or_else(|| env("MIMEA_PRESETS")).or_else(|| {
                bin.as_ref()?.ancestors().skip(1).take(3).map(|d| d.join("presets")).find(|d| d.is_dir())
            });
            let resolve = |preset: &str| -> JdResult<PathBuf> {
                let given = PathBuf::from(preset);
                let found = [Some(given.clone()).filter(|g| g.is_absolute()), Some(assets.join(&given)), presets.as_ref().map(|d| d.join(&given))]
                    .into_iter()
                    .flatten()
                    .find(|c| c.is_file())
                    .or_else(|| presets.as_ref().and_then(|d| find_file(d, &format!("{preset}.species"), 6)));
                found.ok_or_else(|| {
                    JdError::invalid("preset", format!("no Mimea preset `{preset}`"))
                        .why("A preset is a .species path (relative to the project's assets/ or `presets_dir`) or a bare name under `presets_dir`.")
                        .next("Give the path, or set `presets_dir` / MIMEA_PRESETS to Mimea's presets/ folder.")
                })
            };
            let started = std::time::Instant::now();
            let mut mimea_time = std::time::Duration::ZERO;
            // Each species: its preset file, `mimea info` (when the binary is there), its variants.
            let mut species = Vec::new();
            let mut jobs = Vec::new(); // (preset, seed, variant name)
            let mut warnings = Vec::new();
            let mut unknown = Vec::new(); // species whose habitat nothing told us
            for s in &p.species {
                let preset = match (&bin, resolve(&s.preset)) {
                    (_, Ok(f)) => Some(f),
                    (None, Err(_)) => None, // no binary: the name is all the instances file needs
                    (Some(_), Err(e)) => return Err(e),
                };
                let info = match (&bin, &preset) {
                    (Some(b), Some(f)) => {
                        let t = std::time::Instant::now();
                        let out = std::process::Command::new(b).arg("info").arg(f).arg("--json").output()?;
                        mimea_time += t.elapsed();
                        if !out.status.success() {
                            return Err(JdError::new(ErrorCode::E_DEPENDENCY_MISSING, format!("mimea info {} failed: {}", f.display(), String::from_utf8_lossy(&out.stderr).trim()))
                                .next("Use a mimea with `info` (0.3.0 dev or later)."));
                        }
                        Some(serde_json::from_slice::<Value>(&out.stdout).map_err(|e| JdError::new(ErrorCode::E_FORMAT_UNSUPPORTED, format!("mimea info: {e}")))?)
                    }
                    _ => None,
                };
                let stem = Path::new(&s.preset).file_stem().and_then(|n| n.to_str()).unwrap_or(&s.preset).to_owned();
                let name = info.as_ref().and_then(|i| i["name"].as_str()).map_or(stem, str::to_owned);
                let habitat = match (&s.habitat, info.as_ref().map(|i| &i["habitat"])) {
                    (Some(h), _) => h.clone(),
                    (None, Some(h)) if !h.is_null() => serde_json::from_value(h.clone()).map_err(|e| JdError::new(ErrorCode::E_FORMAT_UNSUPPORTED, format!("mimea info habitat: {e}")))?,
                    _ => {
                        unknown.push(s.preset.clone());
                        model::Habitat::default()
                    }
                };
                let base = info.as_ref().and_then(|i| i["seed"].as_u64());
                let variants: Vec<String> = (0..s.variants).map(|k| format!("{name}_v{k}")).collect();
                if let Some(f) = &preset {
                    for (k, v) in variants.iter().enumerate() {
                        // Variant 0 keeps the preset's own seed (its look); the rest step from it.
                        jobs.push((f.clone(), (k > 0).then(|| base.unwrap_or(0) + k as u64), v.clone()));
                    }
                }
                species.push(model::Species { variants, weight: s.weight, habitat });
            }
            if !unknown.is_empty() {
                warnings.push(Warning::new("W_MIMEA_HABITAT", format!("no habitat known for {} (no `mimea info`, no `habitat` given): planted as land plants — give a sea plant its `habitat`", unknown.join(", "))));
            }
            let names: Vec<String> = species.iter().flat_map(|s| s.variants.iter().cloned()).collect();
            if let Some(d) = names.iter().enumerate().find(|(i, n)| names[..*i].contains(n)).map(|(_, n)| n) {
                return Err(JdError::invalid("species", format!("two species share the variant name `{d}`")));
            }
            // The layers, cloned out one at a time (the layer lock is not re-entrant).
            let layer = |n: &str| ctx.with_layer(n, |hf| Ok(hf.clone()));
            let height = p.height.as_deref().map(layer).transpose()?;
            let mask = match (&p.mask, &height) {
                (Some(m), _) => layer(m)?,
                (None, Some(h)) => {
                    let mut ones = h.clone();
                    ones.fill_with(|_, _| 1.0);
                    ones
                }
                (None, None) => {
                    let res = ctx.with_project(|proj| Ok(proj.doc.world.resolution_px))?;
                    let mut ones = jd_terrain::Heightfield::new(res[0], res[1], 256, 0)?;
                    ones.fill_with(|_, _| 1.0);
                    ones
                }
            };
            if let Some([u0, v0, u1, v1]) = p.region_m
                && !(0.0 <= u0 && u0 < u1 && u1 <= extent[0] && 0.0 <= v0 && v0 < v1 && v1 <= extent[1])
            {
                return Err(JdError::invalid("region_m", "a rectangle [u0, v0, u1, v1] inside the world"));
            }
            let ground = match p.engine {
                Some(engine) => {
                    if p.step != 1 {
                        return Err(JdError::invalid("step", "is the mesh export's: leave it 1 with `engine`"));
                    }
                    if p.tiles > 1
                        && let Some(h) = &height
                        && (jd_terrain::profiles::tile_span(h.width(), p.tiles, p.shared_edges).is_none() || jd_terrain::profiles::tile_span(h.height(), p.tiles, p.shared_edges).is_none())
                    {
                        return Err(JdError::invalid("tiles", format!("{} tiles do not cut this world (as terrain.export_profile would refuse)", p.tiles)));
                    }
                    model::Ground::Engine { engine, tiles: p.tiles.max(1), shared: p.shared_edges }
                }
                None => {
                    if p.step > 1 && p.region_m.is_some() {
                        return Err(JdError::invalid("step", "a region's mesh grid starts at the region's own corner: plant a region imported at step 1")
                            .next("Re-import the region with step 1 (regions are full resolution), then plant it."));
                    }
                    if p.tiles != 1 || p.shared_edges {
                        return Err(JdError::invalid("tiles", "tiles and shared_edges describe an engine export: give `engine`"));
                    }
                    model::Ground::Mesh { step: p.step.max(1) }
                }
            };
            let sea_layers = p
                .sea
                .as_ref()
                .map(|s| -> JdResult<_> { Ok((layer(&s.depth)?, s.exposure.as_deref().map(layer).transpose()?, s.current.as_deref().map(layer).transpose()?, s.fetch_km)) })
                .transpose()?;
            let sea = sea_layers.as_ref().map(|(d, e, c, f)| model::Sea { depth: d, exposure: e.as_ref(), current: c.as_ref(), fetch_km: *f });
            let mut points = jd_terrain::scatter_points(&mask, height.as_ref(), extent, &p.scatter)?;
            if let Some([u0, v0, u1, v1]) = p.region_m {
                points.retain(|q| (u0..=u1).contains(&(q.u as f64)) && (v0..=v1).contains(&(q.v as f64)));
            }
            let (plants, weather, dropped) = model::plant(&points, height.as_ref(), extent, &species, wind.azimuth_deg, wind.speed_mps, p.curvature_m, sea.as_ref(), ground, p.scatter.seed)?;
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("plants").to_owned();
            let dir = path.parent().unwrap_or(Path::new(".")).to_path_buf();
            let assets_name = format!("{stem}_plants");
            let draw = model::Draw { cull_m: p.cull_m, cast_shadows: p.cast_shadows };
            let bytes = model::write_instances(&path, extent, &stem, &assets_name, &names, &plants, &draw)?;
            let weather_path = dir.join(format!("{stem}_weather.json"));
            model::write_weather(&weather_path, &weather)?;
            // The variants, generated in parallel (one process each, as many at once as cores).
            let assets_dir = match &bin {
                Some(b) => {
                    let out_dir = dir.join(&assets_name);
                    std::fs::create_dir_all(&out_dir)?;
                    let t = std::time::Instant::now();
                    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
                    let formats = p.formats.join(",");
                    for chunk in jobs.chunks(cores) {
                        let results: Vec<_> = std::thread::scope(|sc| {
                            let handles: Vec<_> = chunk
                                .iter()
                                .map(|(preset, seed, name)| {
                                    let (out_dir, formats) = (&out_dir, &formats);
                                    sc.spawn(move || {
                                        let mut c = std::process::Command::new(b);
                                        c.arg(preset).args(["-n", name, "-f", formats, "--portable", "--json", "-o"]).arg(out_dir);
                                        if let Some(s) = seed {
                                            c.args(["-s", &s.to_string()]);
                                        }
                                        (name.clone(), c.output())
                                    })
                                })
                                .collect();
                            handles.into_iter().map(|h| h.join().unwrap_or_else(|_| (String::new(), Err(std::io::Error::other("a mimea thread panicked"))))).collect()
                        });
                        for (name, out) in results {
                            let out = out?;
                            if !out.status.success() {
                                return Err(JdError::new(ErrorCode::E_DEPENDENCY_MISSING, format!("mimea failed on {name}: {}", String::from_utf8_lossy(&out.stderr).trim())));
                            }
                        }
                    }
                    mimea_time += t.elapsed();
                    Some(out_dir)
                }
                None => {
                    warnings.push(Warning::new("W_MIMEA_MISSING", "no mimea binary (MIMEA_BIN or PATH): the instances and the weather are written, the plants' assets are not"));
                    None
                }
            };
            if dropped > 0 && plants.is_empty() {
                warnings.push(Warning::new("W_EMPTY", format!("no species' habitat admits any of the {dropped} points: the instances file is empty")));
            }
            tracing::info!(plants = plants.len(), dropped, ms = started.elapsed().as_millis() as u64, "terrain.mimea");
            Ok((
                MimeaReport { path, weather: weather_path, assets_dir, count: plants.len() as u64, dropped, variants: names, bytes, mimea_ms: mimea_time.as_millis() as u64, sea: weather.sea },
                warnings,
            ))
        },
    );
}

// Unix only: the end-to-end test's stand-in `mimea` is a shell script.
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use jd_core::{Context, Request};
    use jd_types::WorldSettings;

    fn registry_with(bin: Option<PathBuf>) -> Registry {
        let mut r = Registry::with_builtins();
        register_with(&mut r, MimeaBin::Fixed(bin));
        r
    }

    /// `terrain.mimea` end to end: without a binary (instances + weather, W_MIMEA_MISSING) and
    /// with a stand-in `mimea` that answers `info` and writes the variants the way the real one
    /// does — the habitat from `info` decides land vs sea, every variant is generated once.
    #[test]
    fn mimea_plants_land_and_sea_and_runs_the_binary() {
        use std::os::unix::fs::PermissionsExt;
        let reg = registry_with(None); // no binary
        let dir = tempfile::tempdir().expect("tmp");
        let ctx = Context::default();
        let world = WorldSettings {
            resolution_px: [64, 64],
            extent_m: [640.0, 640.0],
            tile_size: 64,
            halo: 0,
            ..Default::default()
        };
        reg.invoke(&ctx, Request::new("project.create", serde_json::json!({ "path": dir.path().join("m.jdproj"), "name": "M", "world": world })));
        for (layer, range) in [("height", [1.0, 2.0]), ("depth", [-10.0, 20.0])] {
            let r = reg.invoke(&ctx, Request::new("terrain.generate", serde_json::json!({ "layer": layer, "noise": { "height_range_m": range, "feature_size_m": 200.0 } })));
            assert!(r.error.is_none(), "{:?}", r.error);
        }
        let presets = dir.path().join("presets/sub");
        std::fs::create_dir_all(&presets).expect("presets");
        for n in ["oak", "kelp"] {
            std::fs::write(presets.join(format!("{n}.species")), "{}").expect("preset");
        }
        let args = || {
            serde_json::json!({
                "mask": "height", "spacing_m": 20.0, "path": "veg/forest.json", "presets_dir": dir.path().join("presets"),
                "species": [{ "preset": "oak", "variants": 2 }, { "preset": "kelp", "variants": 1 }],
                "sea": { "depth": "depth", "fetch_km": 30.0 }, "cull_m": 250.0,
            })
        };
        // No binary: both species count as land (no habitat known), assets skipped.
        let r = reg.invoke(&ctx, Request::new("terrain.mimea", args()));
        assert!(r.error.is_none(), "{:?}", r.error);
        assert!(
            r.warnings.iter().any(|w| w.code == "W_MIMEA_MISSING"),
            "{:?}",
            r.warnings
        );
        assert!(r.result.as_ref().expect("res")["assets_dir"].is_null());
        // The request cannot name a program to run.
        let mut a = args();
        a["mimea_bin"] = serde_json::json!("/bin/sh");
        assert!(
            reg.invoke(&ctx, Request::new("terrain.mimea", a))
                .error
                .is_some()
        );
        // A stand-in binary: `info` gives kelp a 2..15 m sea habitat; generation writes `<name>.glb`.
        let fake = dir.path().join("mimea");
        std::fs::write(
            &fake,
            "#!/bin/sh\nif [ \"$1\" = info ]; then\n  case \"$2\" in *kelp*) echo '{\"name\":\"kelp\",\"seed\":5,\"habitat\":{\"medium\":\"water\",\"depth_m\":[2,15]}}';;\n  *) echo '{\"name\":\"oak\",\"seed\":9,\"habitat\":{\"medium\":\"air\"}}';; esac\n  exit 0\nfi\nwhile [ $# -gt 0 ]; do case \"$1\" in -n) n=$2; shift;; -o) o=$2; shift;; -s) s=$2; shift;; --portable) p=1;; esac; shift; done\necho \"seed=$s portable=$p\" > \"$o/$n.glb\"\necho '{}'\n",
        )
        .expect("fake");
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let none = reg;
        let reg = registry_with(Some(fake.clone()));
        let r = reg.invoke(&ctx, Request::new("terrain.mimea", args()));
        assert!(r.error.is_none(), "{:?}", r.error);
        let res = r.result.expect("res");
        assert_eq!(
            res["variants"],
            serde_json::json!(["oak_v0", "oak_v1", "kelp_v0"])
        );
        let out = dir.path().join("m.jdproj/exports/veg");
        // Variant 0 keeps the preset's seed (no -s), the next steps from it.
        assert_eq!(
            std::fs::read_to_string(out.join("forest_plants/oak_v0.glb"))
                .expect("v0")
                .trim(),
            "seed= portable=1"
        );
        assert_eq!(
            std::fs::read_to_string(out.join("forest_plants/oak_v1.glb"))
                .expect("v1")
                .trim(),
            "seed=10 portable=1"
        );
        assert!(out.join("forest_plants/kelp_v0.glb").exists());
        let inst: Value =
            serde_json::from_slice(&std::fs::read(out.join("forest.json")).expect("inst"))
                .expect("json");
        assert_eq!(
            (
                inst["format"].as_str(),
                inst["assets_dir"].as_str(),
                inst["cull_m"].as_f64()
            ),
            (Some("mimea-instances"), Some("forest_plants"), Some(250.0))
        );
        let rows = inst["instances"].as_array().expect("rows");
        assert_eq!(rows.len() as u64, res["count"].as_u64().expect("count"));
        assert!(
            res["dropped"].as_u64() > Some(0),
            "deep water and the shallows grow nothing"
        );
        // Kelp rows carry water > 0, oaks water 0; both kinds are present.
        let kinds = |v: u64| {
            rows.iter()
                .filter(|r| r[0].as_u64() == Some(v))
                .collect::<Vec<_>>()
        };
        assert!(!kinds(0).is_empty() && !kinds(2).is_empty());
        assert!(
            kinds(2).iter().all(|r| r[8].as_f64() > Some(0.0))
                && kinds(0).iter().all(|r| r[8].as_f64() == Some(0.0))
        );
        let weather: Value =
            serde_json::from_slice(&std::fs::read(out.join("forest_weather.json")).expect("w"))
                .expect("json");
        assert_eq!(
            (
                weather["format"].as_str(),
                weather["wind"]["toward_deg"].as_f64()
            ),
            (Some("mimea-weather"), Some(0.0))
        );
        assert!(
            weather["sea"]["wave_height_m"].as_f64() > Some(0.0)
                && res["sea"]["depth_m"]
                    .as_f64()
                    .is_some_and(|d| (2.0..=15.0).contains(&d))
        );
        // A missing preset, a bad variant count and a bad format fail cleanly.
        for (k, v) in [
            ("species", serde_json::json!([{ "preset": "nope" }])),
            (
                "species",
                serde_json::json!([{ "preset": "oak", "variants": 0 }]),
            ),
            ("formats", serde_json::json!(["obj"])),
        ] {
            let mut a = args();
            a[k] = v;
            assert!(
                reg.invoke(&ctx, Request::new("terrain.mimea", a))
                    .error
                    .is_some(),
                "{k}"
            );
        }
        // No mask: density 1 everywhere; a region keeps only its rectangle (a region import's
        // plants stand on its patch, not in the air around it); the engine's tiles must cut the world.
        let mut a = args();
        a.as_object_mut().expect("args").remove("mask");
        a["region_m"] = serde_json::json!([100.0, 200.0, 300.0, 400.0]);
        let r = reg.invoke(&ctx, Request::new("terrain.mimea", a));
        assert!(r.error.is_none(), "{:?}", r.error);
        let inst: Value =
            serde_json::from_slice(&std::fs::read(out.join("forest.json")).expect("inst"))
                .expect("json");
        let rows = inst["instances"].as_array().expect("rows");
        assert!(!rows.is_empty());
        assert!(rows.iter().all(|r| {
            let (u, v) = (
                r[1].as_f64().unwrap_or(0.0) + 320.0,
                320.0 - r[3].as_f64().unwrap_or(0.0),
            );
            (100.0..=300.0).contains(&u) && (200.0..=400.0).contains(&v)
        }));
        for (k, v) in [
            ("tiles", serde_json::json!(5)),
            ("region_m", serde_json::json!([300.0, 0.0, 100.0, 50.0])),
        ] {
            let mut a = args();
            a["engine"] = serde_json::json!("unity");
            a[k] = v;
            assert!(
                reg.invoke(&ctx, Request::new("terrain.mimea", a))
                    .error
                    .is_some(),
                "{k}"
            );
        }
        // Without a binary and without a `habitat`, a species is planted as land — and says so.
        let mut a = args();
        a["species"] = serde_json::json!([{ "preset": "oak" }, { "preset": "kelp", "habitat": { "medium": "water", "depth_m": [2.0, 15.0] } }]);
        let r = none.invoke(&ctx, Request::new("terrain.mimea", a));
        let habitat: Vec<_> = r
            .warnings
            .iter()
            .filter(|w| w.code == "W_MIMEA_HABITAT")
            .collect();
        assert!(
            habitat.len() == 1
                && habitat[0].message.contains("oak")
                && !habitat[0].message.contains("kelp"),
            "{:?}",
            r.warnings
        );
        // A region imported at a coarser step is refused (its grid starts at the region's corner).
        let mut a = args();
        a["region_m"] = serde_json::json!([100.0, 200.0, 300.0, 400.0]);
        a["step"] = serde_json::json!(2);
        assert!(
            none.invoke(&ctx, Request::new("terrain.mimea", a))
                .error
                .is_some()
        );
    }
}

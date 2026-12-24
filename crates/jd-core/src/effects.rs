//! Effects operations: where the look's effects (`Effects`, `project.set_look`) happen in the open
//! world. `effects.plan` evaluates the graph once and reads the terrain, sea, lakes, falls and lava
//! from that run, so every field has the same size; Studio draws its result and `effects.export`
//! writes it for the engines.

use crate::envelope::Warning;
use crate::ops::{Context, Registry, Scope, graph};
use base64::Engine as _;
use jd_terrain::fx::{self, Effects, Emitter, Field, Scene};
use jd_terrain::{FallSheet, Heightfield, WaveSpectrum};
use jd_types::{JdError, JdResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `effects.plan` params.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EffectsPlanParams {
    /// Settings to plan with (unset: the project's look).
    #[serde(default)]
    pub effects: Option<Effects>,
    /// The terrain layer the effects stand on.
    #[serde(default = "height_layer")]
    pub layer: String,
    /// Downsample factor exponent the graph is evaluated at (0 = full).
    #[serde(default)]
    pub lod: u8,
}
fn height_layer() -> String {
    "height".into()
}

/// `effects.plan` result.
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct EffectsPlan {
    /// Mist, spray, surf, sand, dust and smoke emitters (metres from the south-west corner).
    pub emitters: Vec<Emitter>,
    /// 8-bit grey PNG, row 0 south: 0 open sky .. 255 hidden (empty while ambient occlusion is off).
    pub occlusion_png_base64: String,
    /// 8-bit grey PNG, row 0 south: where dust settles (empty while none does).
    pub dust_png_base64: String,
    /// The lava's flow map, row 0 south: R, G east and north velocity as 0.5 + 0.5·v / max speed,
    /// B heat, A lava (empty without lava, or while it neither flows nor boils).
    pub lava_png_base64: String,
    /// The speed R and G are scaled by, m/s.
    pub lava_max_speed_mps: f32,
    /// The rivers' and lakes' flow map, row 0 south, encoded like the lava's with B depth (empty
    /// without water, or while `water.flow` is 0).
    pub water_png_base64: String,
    /// The speed its R and G are scaled by, m/s.
    pub water_max_speed_mps: f32,
    /// The melt's colour at heat 0, 1/3, 2/3 and 1 (linear RGB, luminance 1 at 1 400 K).
    pub lava_colors: [[f32; 3]; 4],
    /// Haze a storm adds, per metre.
    pub storm_extinction: f32,
}

/// `effects.export` params.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EffectsExportParams {
    /// Output folder; relative paths resolve against the project's `exports/`. Beside a
    /// `terrain.export_profile` export, that engine's import script picks the effects up.
    pub dir: std::path::PathBuf,
    /// Settings to export (unset: the project's look).
    #[serde(default)]
    pub effects: Option<Effects>,
    /// The terrain layer the effects stand on.
    #[serde(default = "height_layer")]
    pub layer: String,
}

/// `effects.export` result.
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct EffectsExported {
    /// The folder.
    pub dir: std::path::PathBuf,
    /// Files written there: `effects.json` and the maps it names.
    pub files: Vec<String>,
    /// Emitters listed.
    pub emitters: usize,
}

/// `effects.fields` result.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct EffectsFields {
    /// Every property: group, key, label, unit, range, step, default, help.
    pub fields: Vec<Field>,
    /// Looks to start from.
    pub presets: Vec<EffectsPreset>,
}

/// A look to start from.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct EffectsPreset {
    /// Its name.
    pub name: &'static str,
    /// What it looks like.
    pub help: &'static str,
    /// Its settings, for `project.set_look { effects }`.
    pub effects: Effects,
}

/// The effects and everything of the world they read, from one evaluation.
pub(crate) struct World {
    pub effects: Effects,
    pub height: Heightfield,
    pub extent_m: [f64; 2],
    pub wind: [f32; 2],
    /// Depth, wave exposure and level (m). The level is the sea node's own: ground laid after the node
    /// (sediment) does not lift it.
    pub sea: Option<(Heightfield, Heightfield, f32)>,
    pub waves: Option<WaveSpectrum>,
    pub water: Option<Heightfield>,
    pub falls: Vec<FallSheet>,
    pub vents: Vec<([f32; 2], f32)>,
    pub lava: Option<Lava>,
    pub sand: Option<Heightfield>,
}

/// A lava node's result and the melt it ran with.
pub(crate) struct Lava {
    pub thickness: Heightfield,
    pub heat: Heightfield,
    pub params: jd_terrain::LavaParams,
}

impl World {
    /// Read the open project: its effects (or `effects`), and the graph evaluated at `lod`.
    pub fn read(ctx: &Context, effects: Option<Effects>, layer: &str, lod: u8) -> JdResult<Self> {
        let (root, graph, world, saved) = ctx.with_project(|p| {
            Ok((
                p.root().to_path_buf(),
                p.graph.clone(),
                p.doc.world.clone(),
                p.scene.look.effects.clone(),
            ))
        })?;
        let effects = effects.or(saved).unwrap_or_default();
        effects
            .validate()
            .map_err(|e| JdError::invalid("effects", e))?;
        let outputs = graph::evaluate_at(ctx, &root, &graph, &world, lod)?;
        let into = |id: &jd_types::NodeId, port: &str| {
            graph
                .edges
                .iter()
                .find(|e| e.to.node == *id && e.to.port == port)
                .and_then(|e| outputs.get(&(e.from.node.clone(), e.from.port.clone())))
                .map(|v| v.as_field().as_ref().clone())
        };
        let of = |id: &jd_types::NodeId, port: &str| {
            outputs
                .get(&(id.clone(), port.to_owned()))
                .map(|v| v.as_field().as_ref().clone())
        };
        let kind = |k: &str| {
            graph
                .nodes
                .iter()
                .filter(move |(_, n)| n.kind.0 == k && !n.bypass)
                .collect::<Vec<_>>()
        };
        // A published layer from this run; one no output node publishes (terrain.generate) as stored.
        let published = |name: &str| {
            graph
                .nodes
                .iter()
                .find(|(_, n)| {
                    n.kind.0.starts_with("jd.output.height@")
                        && n.params
                            .get("layer")
                            .and_then(Value::as_str)
                            .unwrap_or("height")
                            == name
                })
                .and_then(|(id, _)| into(id, "in"))
        };
        // A stored layer keeps the size it was made at: bring it to this evaluation's.
        let stored = |name: &str| {
            ctx.with_layer(name, |f| {
                let [w, h] = jd_graph::eval::lod_world(&world, lod).resolution_px;
                if (f.width(), f.height()) == (w, h) {
                    return Ok(f.clone());
                }
                let mut out = Heightfield::new(w, h, world.tile_size, 0)?;
                let cell = [
                    (world.extent_m[0] / f64::from(w)) as f32,
                    (world.extent_m[1] / f64::from(h)) as f32,
                ];
                out.fill_with(|x, y| {
                    let (u, v) = ((x as f32 + 0.5) * cell[0], (y as f32 + 0.5) * cell[1]);
                    jd_terrain::scatter::sample(f, world.extent_m, u, v)
                });
                Ok(out)
            })
        };
        let height = match published(layer) {
            Some(h) => h,
            None => stored(layer)?,
        };
        let fits = |f: &Heightfield| (f.width(), f.height()) == (height.width(), height.height());
        let wind = [world.wind.azimuth_deg, world.wind.speed_mps];
        let sea_node = kind("jd.hydrology.sea_level@1").into_iter().next();
        let sea = sea_node
            .and_then(|(id, n)| {
                let level = jd_graph::model::resolve_keys(&n.params, graph.time)
                    .get("level_m")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                Some((of(id, "depth")?, of(id, "exposure")?, level as f32))
            })
            .filter(|(d, e, _)| fits(d) && fits(e));
        let waves = match (&sea, sea_node) {
            (Some(_), Some((_, n))) => {
                let params = jd_graph::model::resolve_keys(&n.params, graph.time);
                let num = |k: &str| params.get(k).and_then(Value::as_f64).map(|v| v as f32);
                Some(jd_terrain::wave_spectrum(&jd_terrain::WaveParams {
                    wind_speed_mps: num("wind_speed_mps").unwrap_or(wind[1]),
                    fetch_km: num("fetch_km"),
                    wind_azimuth_deg: num("wind_azimuth_deg").unwrap_or(wind[0]),
                })?)
            }
            _ => None,
        };
        // Lakes and rivers: the deepest of the published water layers.
        let mut water: Option<Heightfield> = None;
        for n in graph.nodes.values() {
            let name = n.params.get("layer").and_then(Value::as_str).unwrap_or("");
            if !n.kind.0.starts_with("jd.output.height@")
                || !(name == "lakes" || name.ends_with("_water"))
            {
                continue;
            }
            let Some(f) = published(name).filter(&fits) else {
                continue;
            };
            water = Some(match water {
                None => f,
                Some(w) => {
                    let mut both = w.clone();
                    both.fill_with(|x, y| w.get(x, y).max(f.get(x, y)));
                    both
                }
            });
        }
        let falls = graph::build_falls(ctx, None, lod)?
            .into_iter()
            .map(|f| FallSheet {
                lip: f.lip,
                base: f.base,
                width_m: f.width_m,
            })
            .collect();
        let (mut lava, mut vents) = (None, Vec::new());
        for (id, n) in kind("jd.volcanic.lava@1") {
            let params: jd_terrain::LavaParams = serde_json::from_value(Value::Object(
                jd_graph::model::resolve_keys(&n.params, graph.time),
            ))
            .map_err(|e| JdError::invalid("params", e.to_string()))?;
            if params.vents.is_empty() {
                // The automatic vent: the highest cell of the ground the lava ran over.
                if let Some(g) = into(id, "in") {
                    let mut top = (f32::MIN, 0, 0);
                    for y in 0..g.height() {
                        for x in 0..g.width() {
                            if g.get(x, y) > top.0 {
                                top = (g.get(x, y), x, y);
                            }
                        }
                    }
                    let at =
                        |c: u32, n: u32, e: f64| ((f64::from(c) + 0.5) * e / f64::from(n)) as f32;
                    vents.push((
                        [
                            at(top.1, g.width(), world.extent_m[0]),
                            at(top.2, g.height(), world.extent_m[1]),
                        ],
                        params.vent_rate_m3_s,
                    ));
                }
            } else {
                vents.extend(params.vents.iter().map(|v| (v.at, v.rate_m3_s)));
            }
            if let (Some(t), Some(h)) = (of(id, "lava").filter(&fits), of(id, "heat").filter(&fits))
            {
                // ponytail: one lava field — the last lava node's (it runs over the others').
                lava = Some(Lava {
                    thickness: t,
                    heat: h,
                    params,
                });
            }
        }
        let sand = match &effects.sand_layer {
            None => None,
            Some(name) => Some(match published(name) {
                Some(f) => f,
                None => stored(name)?,
            }),
        };
        Ok(Self {
            effects,
            height,
            extent_m: world.extent_m,
            wind,
            sea,
            waves,
            water,
            falls,
            vents,
            lava,
            sand,
        })
    }

    /// Metres per cell, east and north.
    pub fn spacing_m(&self) -> [f32; 2] {
        [
            (self.extent_m[0] / f64::from(self.height.width())) as f32,
            (self.extent_m[1] / f64::from(self.height.height())) as f32,
        ]
    }

    /// The emitters.
    pub fn emitters(&self) -> JdResult<Vec<Emitter>> {
        fx::plan(
            &self.effects,
            &Scene {
                height: &self.height,
                extent_m: self.extent_m,
                wind: self.wind,
                sea: self.sea.as_ref().map(|(d, e, l)| (d, e, *l)),
                waves: self.waves.as_ref(),
                water: self.water.as_ref(),
                falls: &self.falls,
                vents: &self.vents,
                sand: self.sand.as_ref(),
            },
        )
    }

    /// The world's wind as a velocity: east and north, m/s (it blows from its azimuth).
    pub fn emitter_wind(&self) -> [f32; 2] {
        let (s, c) = self.wind[0].to_radians().sin_cos();
        [-s * self.wind[1], -c * self.wind[1]]
    }

    /// How much of the sky terrain hides, 0..1, while ambient occlusion is on.
    pub fn occlusion(&self) -> JdResult<Option<Heightfield>> {
        let s = self.spacing_m();
        let l = &self.effects.light;
        (l.ao > 0.0)
            .then(|| {
                jd_terrain::occlusion_mask(
                    &self.height,
                    s,
                    (l.ao_reach_m as f32).max(s[0].max(s[1])),
                )
            })
            .transpose()
    }

    /// Where dust has settled, 0..1, while any does.
    pub fn dust(&self) -> JdResult<Option<Heightfield>> {
        if self.effects.dust.settle <= 0.0 {
            return Ok(None);
        }
        let mut d = fx::dust_deposit(
            &self.height,
            self.spacing_m(),
            self.wind[0],
            self.effects.light.ao_reach_m as f32,
        )?;
        let dry = d.clone();
        d.fill_with(|x, y| {
            let wet = self.water.as_ref().is_some_and(|w| w.get(x, y) > 0.0)
                || self.sea.as_ref().is_some_and(|(s, ..)| s.get(x, y) > 0.0);
            if wet { 0.0 } else { dry.get(x, y) }
        });
        Ok(Some(d))
    }

    /// The rivers' and lakes' flow map (B depth), while water runs.
    pub fn river_flow(&self) -> JdResult<Option<jd_terrain::FlowMap>> {
        match &self.water {
            Some(d) if self.effects.water.flow > 0.0 => {
                jd_terrain::flow_map(&self.height, d, self.spacing_m())
            }
            _ => Ok(None),
        }
    }

    /// The lava's flow map (B heat), when there is lava and it flows or boils.
    pub fn lava_flow(&self) -> Option<jd_terrain::FlowMap> {
        let l = self.lava.as_ref()?;
        if self.effects.lava.flow <= 0.0 && self.effects.lava.boil <= 0.0 {
            return None;
        }
        fx::lava_flow_map(
            &self.height,
            &l.thickness,
            &l.heat,
            self.spacing_m(),
            l.params.density_kg_m3,
            l.params.viscosity_pa_s,
            l.params.viscosity_decades,
        )
    }

    /// The melt's colour at heat 0, 1/3, 2/3 and 1: from the solidus to `lava.temperature_k`.
    pub fn lava_colors(&self) -> [[f32; 3]; 4] {
        let top = self.effects.lava.temperature_k as f32;
        let solid = self
            .lava
            .as_ref()
            .map_or(1143.0, |l| l.params.solid_temp_k)
            .min(top);
        [0.0, 1.0, 2.0, 3.0].map(|k: f32| fx::blackbody(solid + (top - solid) * k / 3.0))
    }
}

/// Write `effects.json` and its maps into `dir`: everything an engine needs to rebuild the effects as
/// its own editable objects. Returns the files and the emitter count, and what had nothing to do.
pub(crate) fn export(
    ctx: &Context,
    dir: &std::path::Path,
    effects: Option<Effects>,
    layer: &str,
) -> JdResult<(EffectsExported, Vec<Warning>)> {
    let sun = ctx.with_project(|p| Ok(p.scene.look.sun.clone()))?;
    let w = World::read(ctx, effects, layer, 0)?;
    let emitters = w.emitters()?;
    let lava = w.lava_flow();
    std::fs::create_dir_all(dir)?;
    let mut files = vec!["effects.json".to_owned()];
    let mut write = |name: &str, bytes: Vec<u8>| -> JdResult<Value> {
        std::fs::write(dir.join(name), bytes)?;
        files.push(name.to_owned());
        Ok(Value::from(name))
    };
    let mut maps = serde_json::Map::new();
    for (key, field) in [("occlusion", w.occlusion()?), ("dust", w.dust()?)] {
        if let Some(f) = field {
            let name = format!("effects_{key}.png");
            maps.insert(key.into(), write(&name, fx::unit_png(&f, true)?)?);
        }
    }
    if let Some(m) = &lava {
        maps.insert("lava".into(), write("effects_lava.png", m.png(true)?)?);
    }
    let river = w.river_flow()?;
    if let Some(m) = &river {
        maps.insert("river".into(), write("effects_river.png", m.png(true)?)?);
    }
    let mut values = w.effects.clone();
    let properties: Vec<Value> = Effects::fields()
        .filter_map(|f| {
            let mut p = serde_json::to_value(f).ok()?;
            p["value"] = Value::from(*values.slot(f.group, f.key)?);
            p["baked"] = Value::from(f.baked());
            Some(p)
        })
        .collect();
    let mut range = [f32::MAX, f32::MIN];
    for y in 0..w.height.height() {
        for x in 0..w.height.width() {
            let h = w.height.get(x, y);
            range = [range[0].min(h), range[1].max(h)];
        }
    }
    let sun = sun.map_or([140.0, 35.0], |s| [s.azimuth_deg, s.elevation_deg]);
    let doc = serde_json::json!({
        "format": "jenga-dunia-effects/1",
        "frame": "metres; positions are u east, v north from the world's south-west corner, z height; headings and azimuths are degrees clockwise from north; maps have their first row north and cover the whole world; colours are linear RGB",
        "world_extent_m": w.extent_m,
        "height_range_m": range,
        "sea_level_m": w.sea.as_ref().filter(|(d, ..)| d.stats().max > 0.0).map(|(.., level)| level),
        "sun": { "azimuth_deg": sun[0], "elevation_deg": sun[1] },
        "wind_mps": w.emitter_wind(),
        "properties": properties,
        "tints": w.effects.tints,
        "lava": {
            "colors": w.lava_colors(),
            "max_speed_mps": lava.as_ref().map_or(0.0, |m| m.max_speed_mps),
            "map": "R, G: east and north velocity as 0.5 + 0.5·v / max_speed_mps; B heat; A lava",
        },
        "river": {
            "max_speed_mps": river.as_ref().map_or(0.0, |m| m.max_speed_mps),
            "map": "R, G as the lava's; B depth; A water",
        },
        "falls": w.falls,
        "maps": maps,
        "emitters": emitters,
    });
    std::fs::write(
        dir.join("effects.json"),
        serde_json::to_vec_pretty(&doc)
            .map_err(|e| JdError::new(jd_types::ErrorCode::E_INTERNAL, e.to_string()))?,
    )?;
    let warnings = nothing_to_show(&w, &emitters, lava.is_some())
        .map(|why| Warning::new("W_EFFECTS_IDLE", why))
        .into_iter()
        .collect();
    let done = EffectsExported {
        dir: dir.to_owned(),
        files,
        emitters: emitters.len(),
    };
    Ok((done, warnings))
}

/// Register the effects operations.
pub fn register_all(r: &mut Registry) {
    r.register::<crate::ops::builtin::NoParams, EffectsFields, _>(
        "effects.fields",
        "Every effects property (light, surface, water, lava, dust, smoke): label, unit, range, step, default and what it does, and presets to start from (clear day, waterfall, stormy coast, desert wind, dust storm, after the storm, eruption) — set them with project.set_look { effects }",
        Scope::None,
        |_, _| {
            Ok((
                EffectsFields {
                    fields: Effects::fields().copied().collect(),
                    presets: fx::PRESETS
                        .iter()
                        .filter_map(|(name, help, _)| {
                            Some(EffectsPreset {
                                name,
                                help,
                                effects: Effects::preset(name)?,
                            })
                        })
                        .collect(),
                },
                Vec::new(),
            ))
        },
    );
    r.register::<EffectsPlanParams, EffectsPlan, _>(
        "effects.plan",
        "Where the look's effects happen in the evaluated world: mist and spray emitters at the falls, surf where deep water meets land, sand and dust where the wind passes the threshold that lifts them, smoke over lava vents; plus the sky-occlusion, settled-dust and lava-flow maps they need — what Studio draws and effects.export hands to the engines",
        Scope::ProjectRead,
        |ctx, p| {
            let w = World::read(ctx, p.effects, &p.layer, p.lod)?;
            let b64 = |bytes: Vec<u8>| base64::engine::general_purpose::STANDARD.encode(bytes);
            let grey = |f: Option<Heightfield>| -> JdResult<String> {
                Ok(match f {
                    Some(f) => b64(fx::unit_png(&f, false)?),
                    None => String::new(),
                })
            };
            let (lava, river) = (w.lava_flow(), w.river_flow()?);
            let emitters = w.emitters()?;
            let mut warnings = Vec::new();
            if let Some(why) = nothing_to_show(&w, &emitters, lava.is_some()) {
                warnings.push(Warning::new("W_EFFECTS_IDLE", why));
            }
            Ok((
                EffectsPlan {
                    emitters,
                    occlusion_png_base64: grey(w.occlusion()?)?,
                    dust_png_base64: grey(w.dust()?)?,
                    lava_max_speed_mps: lava.as_ref().map_or(0.0, |m| m.max_speed_mps),
                    lava_png_base64: match &lava {
                        Some(m) => b64(m.png(false)?),
                        None => String::new(),
                    },
                    water_max_speed_mps: river.as_ref().map_or(0.0, |m| m.max_speed_mps),
                    water_png_base64: match &river {
                        Some(m) => b64(m.png(false)?),
                        None => String::new(),
                    },
                    lava_colors: w.lava_colors(),
                    storm_extinction: fx::storm_extinction(w.effects.dust.storm as f32),
                },
                warnings,
            ))
        },
    );
    r.register::<EffectsExportParams, EffectsExported, _>(
        "effects.export",
        "Write the look's effects for the engines: effects.json (every property with its unit, range and help, the sun, the haze, the emitters, SI units) and the occlusion, settled-dust, lava and river maps it names — the Blender, Maya, Unity and Unreal importers rebuild them as native objects whose properties stay editable",
        Scope::Export,
        |ctx, p| {
            let dir = if p.dir.is_absolute() {
                p.dir.clone()
            } else {
                ctx.with_project(|proj| Ok(proj.root().join("exports").join(&p.dir)))?
            };
            export(ctx, &dir, p.effects, &p.layer)
        },
    );
}

/// Effects switched on that this world has nothing for, said plainly instead of doing nothing.
fn nothing_to_show(w: &World, emitters: &[Emitter], lava: bool) -> Option<String> {
    use jd_terrain::fx::EmitterKind::{Dust, Mist, Sand, Smoke, Spray, Surf};
    let has = |k| emitters.iter().any(|e| e.kind == k);
    let fx = &w.effects;
    let mut idle = Vec::new();
    if (fx.water.mist > 0.0 && !has(Mist)) || (fx.water.spray > 0.0 && !has(Spray)) {
        idle.push("mist and spray need a waterfalls node that finds a fall");
    }
    if fx.water.surf > 0.0 && !has(Surf) {
        idle.push(
            "surf needs a sea-level node, and waves reaching a shore with deep water at its foot",
        );
    }
    if (fx.dust.sand > 0.0 && !has(Sand)) || (fx.dust.dust > 0.0 && !has(Dust)) {
        idle.push("the wind is too weak to lift this sand (raise the wind or `dust.gust`, or use a finer grain)");
    }
    if fx.smoke.amount > 0.0 && !has(Smoke) {
        idle.push("smoke needs a lava node");
    }
    if (fx.lava.flow > 0.0 || fx.lava.boil > 0.0) && !lava {
        idle.push("moving lava needs a lava node with lava in it");
    }
    (!idle.is_empty()).then(|| format!("Nothing to show for some effects: {}.", idle.join("; ")))
}

#[cfg(test)]
mod tests {
    use crate::ops::{Context, Registry};
    use crate::{Request, Response, Status};
    use serde_json::{Value, json};

    fn ok(r: Response) -> Value {
        assert_eq!(r.status, Status::Ok, "{:?}", r.error);
        r.result.unwrap_or(Value::Null)
    }

    /// Set through the look, saved with the project, planned from the evaluated graph.
    #[test]
    fn effects_are_saved_with_the_look_and_planned_from_the_world() {
        let reg = Registry::with_builtins();
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tmp");
        let path = dir.path().join("fx.jdproj");
        let call = |op: &str, p: Value| reg.invoke(&ctx, Request::new(op, p));
        ok(call(
            "project.create",
            json!({ "path": path, "name": "Fx", "world": {
            "resolution_px": [128, 128], "extent_m": [2560.0, 2560.0], "tile_size": 128, "halo": 4, "origin": [0.0, 0.0], "seed": 3,
            "wind": { "azimuth_deg": 270.0, "speed_mps": 14.0 } } }),
        ));
        let list = ok(call("graph.list", json!({})));
        let id = |k: &str| {
            list["nodes"]
                .as_array()
                .and_then(|n| {
                    n.iter()
                        .find(|n| n["kind"].as_str().is_some_and(|x| x.starts_with(k)))
                })
                .map(|n| n["id"].clone())
                .expect("node")
        };
        let (noise, out) = (id("jd.noise"), id("jd.output"));
        let height = out.clone();
        ok(call(
            "graph.set_param",
            json!({ "id": noise, "key": "height_range_m", "value": [-120.0, 300.0] }),
        ));
        let add = |kind: &str, p: Value| {
            ok(call("graph.add_node", json!({ "kind": kind, "params": p })))["id"].clone()
        };
        let lava = add(
            "jd.volcanic.lava@1",
            json!({ "eruption_s": 600.0, "duration_s": 900.0, "vent_rate_m3_s": 60.0 }),
        );
        let sea = add("jd.hydrology.sea_level@1", json!({ "level_m": 0.0 }));
        for (f, fp, t, tp) in [
            (&noise, "out", &lava, "in"),
            (&lava, "out", &out, "in"),
            (&lava, "out", &sea, "in"),
        ] {
            ok(call(
                "graph.connect",
                json!({ "from": f, "from_port": fp, "to": t, "to_port": tp }),
            ));
        }
        ok(call("graph.evaluate", json!({})));

        // Untouched: nothing planned, nothing in the saved look.
        let idle = ok(call("effects.plan", json!({})));
        assert_eq!(idle["emitters"], json!([]));
        assert_eq!(
            (
                idle["occlusion_png_base64"].as_str(),
                idle["dust_png_base64"].as_str(),
                idle["lava_png_base64"].as_str()
            ),
            (Some(""), Some(""), Some(""))
        );
        ok(call("project.save", json!({})));
        let scene = |p: &std::path::Path| -> Value {
            serde_json::from_slice(&std::fs::read(p.join("scene.json")).expect("scene"))
                .expect("json")
        };
        assert!(scene(&path)["look"].get("effects").is_none());

        // Out of range, or misspelt: refused before it is journaled.
        for bad in [
            json!({ "water": { "surf": 99 } }),
            json!({ "water": { "mist_x": 1 } }),
        ] {
            assert_eq!(
                call("project.set_look", json!({ "effects": bad })).status,
                Status::Error
            );
        }
        let fx = json!({ "light": { "ao": 0.8 }, "water": { "surf": 1.0 }, "dust": { "sand": 1.0, "settle": 0.5 }, "smoke": { "amount": 1.0 }, "lava": { "flow": 1.0 } });
        ok(call("project.set_look", json!({ "effects": fx })));
        let r = call("effects.plan", json!({}));
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let plan = ok(r);
        let count = |k: &str| {
            plan["emitters"]
                .as_array()
                .map_or(0, |e| e.iter().filter(|e| e["kind"] == k).count())
        };
        assert!(
            count("surf") > 0 && count("sand") > 0 && count("smoke") == 1,
            "{} {} {}",
            count("surf"),
            count("sand"),
            count("smoke")
        );
        for map in ["occlusion_png_base64", "dust_png_base64", "lava_png_base64"] {
            assert!(plan[map].as_str().is_some_and(|m| m.len() > 100), "{map}");
        }
        // The emitters stand on the ground they are said to (sea level for the surf).
        for e in plan["emitters"].as_array().expect("emitters") {
            let (u, v, z) = (
                e["at"][0].as_f64().expect("u"),
                e["at"][1].as_f64().expect("v"),
                e["at"][2].as_f64().expect("z"),
            );
            assert!((0.0..=2560.0).contains(&u) && (0.0..=2560.0).contains(&v));
            assert!(
                if e["kind"] == "surf" {
                    z.abs() < 0.01
                } else {
                    z >= -0.01
                },
                "{e}"
            );
        }
        // Saved, and there when the project is opened again; a partial write keeps the rest.
        ok(call(
            "project.set_look",
            json!({ "sun": { "azimuth_deg": 100.0, "elevation_deg": 30.0 } }),
        ));
        ok(call("project.save", json!({})));
        ok(call("project.open", json!({ "path": path })));
        let look = &ok(call("project.info", json!({})))["look"];
        assert_eq!(
            (
                look["effects"]["water"]["surf"].as_f64(),
                look["effects"]["dust"]["settle"].as_f64()
            ),
            (Some(1.0), Some(0.5))
        );
        // Exported beside an engine profile: every property with its range, the maps it names, the
        // same emitters as planned.
        ok(call(
            "terrain.export_profile",
            json!({ "profile": "unity", "dir": "unity", "effects": true }),
        ));
        let out = path.join("exports/unity");
        let doc: Value =
            serde_json::from_slice(&std::fs::read(out.join("effects.json")).expect("effects.json"))
                .expect("json");
        let ao = doc["properties"]
            .as_array()
            .and_then(|p| p.iter().find(|p| p["group"] == "light" && p["key"] == "ao"))
            .expect("ao");
        assert_eq!(
            (ao["value"].as_f64(), ao["max"].as_f64()),
            (Some(0.8), Some(1.0))
        );
        assert_eq!(
            doc["emitters"].as_array().map(Vec::len),
            plan["emitters"].as_array().map(Vec::len)
        );
        assert_eq!(doc["sea_level_m"], json!(0.0));
        // Ground raised after the sea was worked out lifts neither the sea nor its surf.
        let bank = add("jd.math.scale@1", json!({ "factor": 0.9 }));
        ok(call(
            "graph.connect",
            json!({ "from": lava, "from_port": "out", "to": bank, "to_port": "in" }),
        ));
        ok(call(
            "graph.connect",
            json!({ "from": bank, "from_port": "out", "to": height, "to_port": "in" }),
        ));
        let raised = ok(call(
            "effects.export",
            json!({ "dir": dir.path().join("raised"), "effects": { "water": { "surf": 1.0 } } }),
        ));
        let raised: Value = serde_json::from_slice(
            &std::fs::read(
                std::path::Path::new(raised["dir"].as_str().expect("dir")).join("effects.json"),
            )
            .expect("file"),
        )
        .expect("json");
        assert_eq!(raised["sea_level_m"], json!(0.0));
        let surf = raised["emitters"].as_array().expect("emitters");
        assert!(
            !surf.is_empty() && surf.iter().all(|e| e["at"][2] == json!(0.0)),
            "{surf:?}"
        );
        ok(call(
            "graph.connect",
            json!({ "from": lava, "from_port": "out", "to": height, "to_port": "in" }),
        ));
        // A profile written again without effects leaves none for an importer to find.
        let (kit, effects) = (dir.path().join("kit"), dir.path().join("kit/effects.json"));
        for on in [true, false] {
            ok(call(
                "terrain.export_profile",
                json!({ "profile": "unity", "dir": kit, "effects": on }),
            ));
            assert_eq!(effects.exists(), on);
        }
        assert!(!kit.join("effects_occlusion.png").exists());
        // The wind blows from the west: eastwards.
        assert!(
            doc["wind_mps"][0]
                .as_f64()
                .is_some_and(|u| (u - 14.0).abs() < 1e-3)
        );
        for map in ["occlusion", "dust", "lava"] {
            let file = doc["maps"][map].as_str().expect(map);
            let img = image::open(out.join(file)).expect("a PNG");
            assert_eq!((img.width(), img.height()), (128, 128), "{map}");
        }
        // A sand layer no output node publishes, at another lod than it was stored at: it fits.
        ok(call(
            "terrain.generate",
            json!({ "layer": "dunes", "noise": { "height_range_m": [0.9, 1.0] } }),
        ));
        let coarse = ok(call(
            "effects.plan",
            json!({ "effects": { "dust": { "sand": 1.0 }, "sand_layer": "dunes" }, "lod": 1 }),
        ));
        assert!(coarse["emitters"].as_array().is_some_and(|e| !e.is_empty()));
        // Surf follows a keyed wind: calm at the start of the timeline, a storm at its end.
        ok(call(
            "graph.set_param",
            json!({ "id": sea, "key": "wind_speed_mps", "value": { "keys": [[0.0, 3.0], [1.0, 25.0]] } }),
        ));
        let burst = |t: f64| {
            ok(call("graph.set_time", json!({ "time": t })));
            let p = ok(call(
                "effects.plan",
                json!({ "effects": { "water": { "surf": 1.0 } } }),
            ));
            p["emitters"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|e| e["speed_mps"][1].as_f64())
                .fold(0.0, f64::max)
        };
        let (calm, storm) = (burst(0.0), burst(1.0));
        assert!(storm > calm * 1.5, "{calm} {storm}");
        // Something asked of a world that has none of it: said, not ignored.
        let r = call(
            "effects.plan",
            json!({ "effects": { "water": { "mist": 1.0 } } }),
        );
        assert!(
            r.warnings
                .iter()
                .any(|w| w.code == "W_EFFECTS_IDLE" && w.message.contains("fall")),
            "{:?}",
            r.warnings
        );
        assert!(
            ok(call("effects.fields", json!({})))["fields"]
                .as_array()
                .is_some_and(|f| f.len() > 40)
        );
    }

    /// Unity's component is written out by hand: it must list every property, with the same range and
    /// default (the other importers read the properties from effects.json).
    #[test]
    fn unitys_component_lists_every_property() {
        let cs = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../integrations/unity/Runtime/JengaDuniaEffects.cs"
        ))
        .expect("the component");
        for f in super::Effects::fields() {
            // Its group's class: `flow` is both the water's and the lava's.
            let class = format!("class {}{}", f.group[..1].to_uppercase(), &f.group[1..]);
            let line = cs
                .lines()
                .skip_while(|l| !l.contains(&class))
                .find(|l| l.contains(&format!("public float {} =", f.key)))
                .unwrap_or_else(|| panic!("{}.{} is missing", f.group, f.key));
            assert!(
                line.contains(&format!("Range({}f, {}f)", f.min, f.max))
                    && line.contains(&format!("= {}f;", f.default))
                    && line.contains(f.help),
                "{}: {line}",
                f.key
            );
        }
    }
}

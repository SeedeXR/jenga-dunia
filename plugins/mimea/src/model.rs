//! Mimea vegetation: each plant's local wind and water flow, in the files Mimea's importers read
//! (`mimea-instances` / `mimea-weather` v1; the canonical spec is Mimea's
//! `integrations/JENGA_DUNIA.md`, mirrored in `docs/user/mimea.md`).
//!
//! Frame: the terrain export's (and glTF's): +X east, +Y up, +Z south, metres, origin at the
//! world centre, `y` the absolute height. Yaw is radians turning +x toward +z. A plant stands on
//! the lower of its cell's two triangulations: engines pick the diagonal, so it never floats over
//! any of them and sinks at most the difference (bilinear floated 1.1 m over Blender's mesh on
//! 8 m cells of 500 m relief). And on the grid the terrain is drawn from ([`Ground`]): the mesh
//! export's cell centres at its `step`, or an engine's corner-aligned samples — Unity's Terrain puts
//! sample i at i × extent / (res − 1) on a 2ⁿ+1 square (the extra samples repeat the edge), Unreal's
//! Landscape at i × extent / (n − 1), each tile of a tiled export on its own block of the world
//! (resampled when the tiles share their edges, as the profile export does); read off the cell
//! centres instead, plants floated 1.4 m over Unity's terrain on 2 m cells (measured headless).
//!
//! **Wind over the terrain** is MicroMet's (Liston & Elder 2006, J. Hydrometeorology 7:217) as
//! MeteoIO implements it (`Interpol2D::ListonWind`, `DEMObject::getCurvature`): the slope along
//! the wind Ωs = β·cos(θ − ξ) (β the slope in radians, ξ the aspect — compass bearing of the
//! downslope — and θ the direction the wind blows from); the curvature Ωc = the mean over the
//! W–E, S–N, SW–NE and NW–SE lines through the cell of (z − mean of the two ends η away) / 2η
//! (2√2·η on the diagonals); both scaled over the field to −0.5..+0.5 by their largest magnitude,
//! so flat ground stays 0 (MeteoIO maps min..max instead, which moves a plain under one hill to
//! a 0.79 wind; MicroMet's text asks only for the −0.5..0.5 range); the speed factor
//! Ww = 1 + 0.58·Ωs + 0.42·Ωc (ridges and windward slopes above 1, hollows and lee slopes
//! below); the direction turned by θd = −0.5·Ωs·sin(2(ξ − θ)) (Ryan 1977), so the wind bends
//! along the slope. The factors are relative to the world wind.
//!
//! **Water under the sea**: linear (Airy) waves move the bed at u_b = π·H / (T·sinh(k·d)), with
//! k from the dispersion relation (Fenton & McKee 1990's explicit form, within 1.7 %). A plant's
//! `water` factor is its near-bed speed — the wave height scaled by the sea's `exposure` there and
//! capped at 0.78 × the depth (waves higher than that have broken), plus the wind-drift
//! current — over the same speed at the weather file's reference depth, so
//! Mimea multiplies its own orbital velocity and current by it. The drift current is 3 % of the
//! wind speed [E] (the wind-drift rule of thumb).
//!
//! ponytail: no forest-canopy shelter and no ground-normal tilt (the instance format has no tilt);
//! one wind; the current's speed is uniform, only its direction (`current` layer) varies.

use jd_terrain::roads::splits;
use jd_terrain::scatter::{ScatterPoint, mix, sample, unit};
use jd_terrain::{EngineProfile, Heightfield, WaveParams, wave_spectrum};
use jd_types::{JdError, JdResult};
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;
use std::io::Write;

const G: f32 = 9.81;
/// MicroMet's slope and curvature weights (γs + γc = 1).
const GAMMA_S: f32 = 0.58;
const GAMMA_C: f32 = 0.42;
/// Depth-limited breaking: no wave stays higher than this share of the water depth (H/d = 0.78).
const BREAKING: f32 = 0.78;
/// Wind-drift surface current as a share of the 10 m wind [E].
const DRIFT_SHARE: f32 = 0.03;

/// Where a species grows (`mimea info` → `habitat`).
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, schemars::JsonSchema)]
pub struct Habitat {
    /// `air` (land plants) or `water` (sea plants).
    #[serde(default)]
    pub medium: Medium,
    /// Depth band for sea plants, metres `[min, max]`; either end may be open (null).
    #[serde(default)]
    pub depth_m: Option<[Option<f32>; 2]>,
}

/// The medium a plant lives in.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Medium {
    /// On land.
    #[default]
    Air,
    /// Under water.
    Water,
}

/// A species to plant: its variants' names (as written to the instances file), its share and habitat.
#[derive(Debug, Clone)]
pub struct Species {
    /// Variant names, e.g. `oak_v0`, `oak_v1`.
    pub variants: Vec<String>,
    /// Relative share where several species can grow (> 0).
    pub weight: f32,
    /// Where it grows.
    pub habitat: Habitat,
}

/// One plant row: `[variant, x, y, z, yaw, scale, wind, wind_dir, water, water_dir]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plant {
    /// Index into the instances file's `variants`.
    pub variant: u32,
    /// Position in the export frame (x east, y up, z south), metres.
    pub pos: [f32; 3],
    /// Radians, turning +x toward +z.
    pub yaw: f32,
    /// Uniform scale.
    pub scale: f32,
    /// Local wind speed / world wind speed.
    pub wind: f32,
    /// Local wind direction − world wind direction, radians (same sense as yaw).
    pub wind_dir: f32,
    /// Local near-bed water speed / the reference's (0 on land).
    pub water: f32,
    /// Local current direction − world current direction, radians.
    pub water_dir: f32,
}

/// The terrain surface the plants stand on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ground {
    /// The mesh export's grid (`terrain.export_mesh`: vertices at cell centres, every `step`-th
    /// sample and the last) — Blender, Maya, glTF.
    Mesh {
        /// The export's `step` (1 = every sample).
        step: u32,
    },
    /// An engine profile's terrain (`terrain.export_profile`): `tiles` × `tiles` blocks, sharing
    /// their border samples or not, each drawn from corner-aligned samples.
    Engine {
        /// Unity or Unreal.
        engine: EngineProfile,
        /// Tiles per side (1 = one terrain).
        tiles: u32,
        /// Whether the tiles share their border samples (`shared_edges`).
        shared: bool,
    },
}

impl Default for Ground {
    fn default() -> Self {
        Ground::Mesh { step: 1 }
    }
}

/// A [`Ground`] resolved for one field: the blocks it is drawn from and how world metres map onto them.
struct Surface {
    blocks: Vec<Heightfield>,
    tiles: u32,
    kind: Ground,
    /// Engine: samples per side of every block as the engine holds it.
    samples: [u32; 2],
}

impl Surface {
    fn new(ground: Ground, h: &Heightfield) -> JdResult<Self> {
        let (blocks, tiles, samples) = match ground {
            Ground::Mesh { step } => {
                if step == 0 {
                    return Err(JdError::invalid("step", "must be ≥ 1"));
                }
                (Vec::new(), 1, [0, 0])
            }
            Ground::Engine {
                engine,
                tiles,
                shared,
            } => {
                let blocks = if tiles <= 1 {
                    vec![h.clone()]
                } else {
                    let mut b = Vec::with_capacity((tiles * tiles) as usize);
                    for ty in 0..tiles {
                        for tx in 0..tiles {
                            b.push(jd_terrain::profiles::tile_of(h, tiles, tx, ty, shared)?);
                        }
                    }
                    b
                };
                let (w, ht) = (blocks[0].width(), blocks[0].height());
                // Tiles are terrains of their block's own samples (2ⁿ+1 blocks: a shared-edge cut of
                // a 2ⁿ+1 world; the profile notes any other size as a loss). One untiled Unity
                // terrain is the importer's 2ⁿ+1 at or above the field, its extra samples the edge.
                let samples = match engine {
                    _ if tiles > 1 => [w, ht],
                    EngineProfile::Unity => {
                        let mut res = 33;
                        while res < w.max(ht) {
                            res = (res - 1) * 2 + 1; // the importer's 2ⁿ+1 at or above the block
                        }
                        [res, res]
                    }
                    EngineProfile::Unreal => [w, ht],
                };
                (blocks, tiles.max(1), samples)
            }
        };
        Ok(Self {
            blocks,
            tiles,
            kind: ground,
            samples,
        })
    }

    /// The ground's height under world metres (`u` east, `v` north): the lower of the two
    /// triangulations of the cell it falls in.
    fn height(&self, h: &Heightfield, extent_m: [f64; 2], u: f32, v: f32) -> f32 {
        let low = |f: &Heightfield, x: f32, y: f32| {
            let (a, b) = splits(f, x, y);
            a.min(b)
        };
        match self.kind {
            Ground::Mesh { step } => {
                // Grid vertex g sits on sample min(g · step, n − 1): the last span may be short.
                let along = |m: f32, n: u32, ext: f64| {
                    let s = (m / ext as f32 * n as f32 - 0.5).clamp(0.0, (n - 1) as f32);
                    let last = (n - 1).div_ceil(step); // the last grid vertex
                    let g = ((s / step as f32).floor() as u32).min(last.saturating_sub(1));
                    let (a, b) = ((g * step) as f32, ((g + 1) * step).min(n - 1) as f32);
                    (
                        g,
                        if b > a {
                            ((s - a) / (b - a)).clamp(0.0, 1.0)
                        } else {
                            0.0
                        },
                    )
                };
                if step == 1 {
                    return low(
                        h,
                        u / extent_m[0] as f32 * h.width() as f32 - 0.5,
                        v / extent_m[1] as f32 * h.height() as f32 - 0.5,
                    );
                }
                let ((gx, tx), (gy, ty)) = (
                    along(u, h.width(), extent_m[0]),
                    along(v, h.height(), extent_m[1]),
                );
                let at = |g: u32, n: u32| (g * step).min(n - 1);
                let (x0, x1, y0, y1) = (
                    at(gx, h.width()),
                    at(gx + 1, h.width()),
                    at(gy, h.height()),
                    at(gy + 1, h.height()),
                );
                let (a, b, c, d) = (h.get(x0, y0), h.get(x1, y0), h.get(x0, y1), h.get(x1, y1));
                let sw_ne = if tx >= ty {
                    a + (b - a) * tx + (d - b) * ty
                } else {
                    a + (c - a) * ty + (d - c) * tx
                };
                let se_nw = if tx + ty <= 1.0 {
                    a + (b - a) * tx + (c - a) * ty
                } else {
                    d + (c - d) * (1.0 - tx) + (b - d) * (1.0 - ty)
                };
                sw_ne.min(se_nw)
            }
            Ground::Engine { .. } => {
                let n = self.tiles;
                let (te, tn) = (extent_m[0] as f32 / n as f32, extent_m[1] as f32 / n as f32);
                let (tx, ty) = (((u / te) as u32).min(n - 1), ((v / tn) as u32).min(n - 1));
                let (lu, lv) = (u - tx as f32 * te, v - ty as f32 * tn);
                let f = &self.blocks[(ty * n + tx) as usize];
                low(
                    f,
                    lu / te * (self.samples[0] - 1) as f32,
                    lv / tn * (self.samples[1] - 1) as f32,
                )
            }
        }
    }
}

/// The sea layers a planting reads.
pub struct Sea<'a> {
    /// Water depth, metres (0 or less on land).
    pub depth: &'a Heightfield,
    /// Wave exposure 0..2 (the sea-level node's `exposure`); unset = 1 everywhere.
    pub exposure: Option<&'a Heightfield>,
    /// Current direction, degrees clockwise from north the water flows towards; unset = the wind's.
    pub current: Option<&'a Heightfield>,
    /// Fetch for the wave height, km (unset = a fully developed sea).
    pub fetch_km: Option<f32>,
}

/// The world's weather in Mimea's frame (`mimea-weather` v1).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Weather {
    /// The air.
    pub wind: WindWeather,
    /// The sea, when any plant grows under water.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sea: Option<SeaWeather>,
}

/// World wind in Mimea's frame.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WindWeather {
    /// Speed 10 m above the ground, m/s.
    pub speed_mps: f32,
    /// Direction the wind blows toward, degrees from +x toward +z.
    pub toward_deg: f32,
}

/// World sea in Mimea's frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SeaWeather {
    /// Significant wave height, m.
    pub wave_height_m: f32,
    /// Peak period, s.
    pub period_s: f32,
    /// Reference bed depth the `water` factors are relative to, m (the plants' median depth).
    pub depth_m: f32,
    /// Wind-drift current, m/s (3 % of the wind [E]).
    pub current_mps: f32,
    /// Direction the current flows toward, degrees from +x toward +z.
    pub current_toward_deg: f32,
}

/// Compass bearing (clockwise from north) → Mimea angle (from +x toward +z), degrees 0..360.
pub fn compass_to_mimea_deg(bearing_deg: f32) -> f32 {
    (bearing_deg - 90.0).rem_euclid(360.0)
}

/// Wrap radians to (−π, π].
fn wrap(a: f32) -> f32 {
    let a = (a + PI).rem_euclid(2.0 * PI) - PI;
    if a <= -PI { a + 2.0 * PI } else { a }
}

/// MicroMet's terrain wind: the speed factor Ww and the direction offset θd (radians, clockwise
/// seen from above — the same sense as Mimea's yaw) per cell, for the wind blowing from
/// `azimuth_deg` (clockwise from north), with curvature length scale `eta_m`.
pub fn terrain_wind(
    h: &Heightfield,
    spacing_m: [f32; 2],
    azimuth_deg: f32,
    eta_m: f32,
) -> JdResult<(Heightfield, Heightfield)> {
    if !azimuth_deg.is_finite() {
        return Err(JdError::invalid("wind_azimuth_deg", "must be finite"));
    }
    if !(eta_m > 0.0 && eta_m.is_finite()) {
        return Err(JdError::invalid("curvature_m", "must be positive"));
    }
    if !spacing_m.iter().all(|s| *s > 0.0 && s.is_finite()) {
        return Err(JdError::invalid(
            "spacing_m",
            "sample spacing must be positive",
        ));
    }
    let (w, hh) = (h.width() as i64, h.height() as i64);
    let at = |x: i64, y: i64| h.get(x.clamp(0, w - 1) as u32, y.clamp(0, hh - 1) as u32);
    let theta = azimuth_deg.to_radians();
    // Curvature ends η away, at least one cell (MeteoIO rounds η / cell, minimum 1).
    let sx = ((eta_m / spacing_m[0]).round() as i64).clamp(1, (w - 1).max(1));
    let sy = ((eta_m / spacing_m[1]).round() as i64).clamp(1, (hh - 1).max(1));
    let (lx, ly) = (
        2.0 * sx as f32 * spacing_m[0],
        2.0 * sy as f32 * spacing_m[1],
    );
    let ld = lx.hypot(ly);
    let n = (w * hh) as usize;
    let (mut os, mut oc, mut aspect) = (vec![0.0f32; n], vec![0.0f32; n], vec![0.0f32; n]);
    for y in 0..hh {
        for x in 0..w {
            let i = (y * w + x) as usize;
            let z = at(x, y);
            let dx = (at(x + 1, y) - at(x - 1, y))
                / ((x + 1).min(w - 1) - (x - 1).max(0)).max(1) as f32
                / spacing_m[0];
            let dn = (at(x, y + 1) - at(x, y - 1))
                / ((y + 1).min(hh - 1) - (y - 1).max(0)).max(1) as f32
                / spacing_m[1];
            let beta = dx.hypot(dn).atan();
            let xi = (-dx).atan2(-dn);
            aspect[i] = xi;
            os[i] = beta * (theta - xi).cos();
            let line = |ax: i64, ay: i64, len: f32| {
                (z - 0.5 * (at(x - ax, y - ay) + at(x + ax, y + ay))) / len
            };
            oc[i] =
                0.25 * (line(sx, 0, lx) + line(0, sy, ly) + line(sx, sy, ld) + line(sx, -sy, ld));
        }
    }
    // Scale each over the field to −0.5..+0.5 by its largest magnitude, so 0 (flat, straight)
    // stays 0 and a plain keeps the world wind; under 1e-6 the field counts as flat.
    let scaled = |v: &mut [f32]| {
        let big = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        v.iter_mut()
            .for_each(|x| *x = if big > 1e-6 { *x / (2.0 * big) } else { 0.0 });
    };
    scaled(&mut os);
    scaled(&mut oc);
    let mut speed = Heightfield::new(h.width(), h.height(), h.tile_size(), h.halo())?;
    let mut turn = Heightfield::new(h.width(), h.height(), h.tile_size(), h.halo())?;
    let idx = |x: u32, y: u32| y as usize * w as usize + x as usize;
    speed.fill_with(|x, y| 1.0 + GAMMA_S * os[idx(x, y)] + GAMMA_C * oc[idx(x, y)]);
    turn.fill_with(|x, y| -0.5 * os[idx(x, y)] * (2.0 * (aspect[idx(x, y)] - theta)).sin());
    Ok((speed, turn))
}

/// Wavenumber (rad/m) of waves of period `period_s` in `depth_m` of water (Fenton & McKee 1990).
fn wavenumber(period_s: f32, depth_m: f32) -> f32 {
    let k0 = (2.0 * PI / period_s).powi(2) / G;
    k0 / (k0 * depth_m).powf(0.75).tanh().powf(2.0 / 3.0)
}

/// Airy near-bed orbital speed, m/s, under waves of height `height_m` and period `period_s` in
/// `depth_m` of water (0 for a calm sea; vanishes in deep water).
pub fn near_bed_speed(height_m: f32, period_s: f32, depth_m: f32) -> f32 {
    if !(height_m > 0.0 && period_s > 0.0 && depth_m > 0.0) {
        return 0.0;
    }
    let kd = wavenumber(period_s, depth_m) * depth_m;
    if kd > 40.0 {
        0.0
    } else {
        PI * height_m / (period_s * kd.sinh())
    }
}

/// Nearest sample (for direction fields, which must not be averaged across 0°/360°).
fn nearest(f: &Heightfield, extent_m: [f64; 2], u: f32, v: f32) -> f32 {
    let x = ((u as f64 / extent_m[0] * f.width() as f64) as i64).clamp(0, f.width() as i64 - 1);
    let y = ((v as f64 / extent_m[1] * f.height() as f64) as i64).clamp(0, f.height() as i64 - 1);
    f.get(x as u32, y as u32)
}

/// The least and the most of the four samples bilinear sampling blends at (`u`, `v`).
fn corners(f: &Heightfield, extent_m: [f64; 2], u: f32, v: f32) -> (f32, f32) {
    let (w, h) = (f.width() as f32, f.height() as f32);
    let x = ((u as f64 / extent_m[0] * w as f64) as f32 - 0.5)
        .floor()
        .clamp(0.0, w - 1.0) as u32;
    let y = ((v as f64 / extent_m[1] * h as f64) as f32 - 0.5)
        .floor()
        .clamp(0.0, h - 1.0) as u32;
    let (x1, y1) = ((x + 1).min(f.width() - 1), (y + 1).min(f.height() - 1));
    [f.get(x, y), f.get(x1, y), f.get(x, y1), f.get(x1, y1)]
        .into_iter()
        .fold((f32::MAX, f32::MIN), |(a, b), d| (a.min(d), b.max(d)))
}

/// Plant `points` (a scatter): pick a species each point's habitat admits (weighted, seeded),
/// one of its variants, and the local wind and water. Points no species can grow on are dropped.
/// Returns the plants, the world weather in Mimea's frame, and how many points were dropped.
#[allow(clippy::too_many_arguments)]
pub fn plant(
    points: &[ScatterPoint],
    height: Option<&Heightfield>,
    extent_m: [f64; 2],
    species: &[Species],
    wind_azimuth_deg: f32,
    wind_speed_mps: f32,
    curvature_m: f32,
    sea: Option<&Sea>,
    ground: Ground,
    seed: u64,
) -> JdResult<(Vec<Plant>, Weather, u64)> {
    let surface = height.map(|h| Surface::new(ground, h)).transpose()?;
    if species.is_empty() {
        return Err(JdError::invalid("species", "give at least one species"));
    }
    if let Some(s) = species
        .iter()
        .find(|s| !(s.weight > 0.0 && s.weight.is_finite()) || s.variants.is_empty())
    {
        return Err(JdError::invalid(
            "species",
            format!(
                "`{}`: weight must be positive and variants ≥ 1",
                s.variants.first().map_or("", |v| v)
            ),
        ));
    }
    if !(wind_speed_mps >= 0.0 && wind_speed_mps.is_finite()) {
        return Err(JdError::invalid("wind_speed_mps", "must be ≥ 0"));
    }
    let wind = match height {
        Some(h) => {
            let spacing = [
                (extent_m[0] / h.width() as f64) as f32,
                (extent_m[1] / h.height() as f64) as f32,
            ];
            Some(terrain_wind(h, spacing, wind_azimuth_deg, curvature_m)?)
        }
        None => None,
    };
    if let Some(s) = sea {
        for (name, f) in [
            ("depth", Some(s.depth)),
            ("exposure", s.exposure),
            ("current", s.current),
        ] {
            if let (Some(f), Some(h)) = (f, height)
                && (f.width(), f.height()) != (h.width(), h.height())
            {
                return Err(JdError::invalid(
                    name,
                    "sea layers must match the height layer's size",
                ));
            }
        }
    }
    let first: Vec<u32> = species
        .iter()
        .scan(0u32, |n, s| {
            let at = *n;
            *n += s.variants.len() as u32;
            Some(at)
        })
        .collect();
    // `wet`: (all four samples under water, none of them).
    let admits = |s: &Species, depth: f32, wet: (bool, bool)| match s.habitat.medium {
        Medium::Air => wet.1,
        Medium::Water => {
            wet.0
                && s.habitat.depth_m.is_none_or(|[lo, hi]| {
                    lo.is_none_or(|lo| depth >= lo) && hi.is_none_or(|hi| depth <= hi)
                })
        }
    };
    let (ex, ey) = (extent_m[0] as f32 / 2.0, extent_m[1] as f32 / 2.0);
    let mut plants = Vec::with_capacity(points.len());
    let mut src = Vec::with_capacity(points.len()); // the point each plant came from
    let mut water_depths = Vec::new();
    let mut dropped = 0u64;
    for (i, p) in points.iter().enumerate() {
        let depth = sea.map_or(0.0, |s| sample(s.depth, extent_m, p.u, p.v));
        let wet = sea.map_or((false, true), |s| {
            let (lo, hi) = corners(s.depth, extent_m, p.u, p.v);
            (lo > 0.0, hi <= 0.0)
        });
        let total: f32 = species
            .iter()
            .filter(|s| admits(s, depth, wet))
            .map(|s| s.weight)
            .sum();
        if total <= 0.0 {
            dropped += 1;
            continue;
        }
        let h = mix(seed ^ mix(i as u64 ^ 0x6d69_6d65_6100_0000));
        let mut pick = unit(h) * total;
        let admitted: Vec<_> = species
            .iter()
            .enumerate()
            .filter(|(_, s)| admits(s, depth, wet))
            .collect();
        let Some(&last) = admitted.last() else {
            continue;
        }; // total > 0: one admits
        let (k, s) = admitted
            .into_iter()
            .find(|(_, s)| {
                pick -= s.weight;
                pick < 0.0
            })
            .unwrap_or(last); // rounding left the pick just past the last share
        let variant = first[k]
            + ((unit(mix(h ^ 1)) * s.variants.len() as f32) as u32)
                .min(s.variants.len() as u32 - 1);
        let (wf, wd) = wind.as_ref().map_or((1.0, 0.0), |(sp, tn)| {
            (
                sample(sp, extent_m, p.u, p.v),
                sample(tn, extent_m, p.u, p.v),
            )
        });
        if s.habitat.medium == Medium::Water {
            water_depths.push(depth);
        }
        src.push(i);
        let y = match (height, &surface) {
            (Some(h), Some(s)) => s.height(h, extent_m, p.u, p.v),
            _ => p.z,
        };
        plants.push(Plant {
            variant,
            pos: [p.u - ex, y, ey - p.v],
            yaw: p.r * 2.0 * PI,
            scale: (0.8 + 0.4 * p.r) * p.age,
            wind: wf,
            wind_dir: wd,
            water: if s.habitat.medium == Medium::Water {
                1.0
            } else {
                0.0
            }, // filled below
            water_dir: 0.0,
        });
    }
    let toward = (wind_azimuth_deg + 180.0).rem_euclid(360.0);
    let mut weather = Weather {
        wind: WindWeather {
            speed_mps: wind_speed_mps,
            toward_deg: compass_to_mimea_deg(toward),
        },
        sea: None,
    };
    if let (Some(s), false) = (sea, water_depths.is_empty()) {
        let spectrum = wave_spectrum(&WaveParams {
            wind_speed_mps,
            fetch_km: s.fetch_km,
            wind_azimuth_deg,
        })?;
        let (hs, tp) = (spectrum.significant_height_m, spectrum.peak_period_s);
        let mid = water_depths.len() / 2;
        let d_ref = *water_depths.select_nth_unstable_by(mid, f32::total_cmp).1;
        let c = DRIFT_SHARE * wind_speed_mps;
        // Waves higher than 0.78 × the depth have broken (the breaking index the sea node uses).
        let height_at = |e: f32, d: f32| (e * hs).min(BREAKING * d);
        let reference = near_bed_speed(height_at(1.0, d_ref), tp, d_ref) + c;
        for (row, p) in plants.iter_mut().zip(src.iter().map(|&i| &points[i])) {
            if row.water == 0.0 {
                continue;
            }
            let depth = sample(s.depth, extent_m, p.u, p.v);
            let e = s
                .exposure
                .map_or(1.0, |f| sample(f, extent_m, p.u, p.v).max(0.0));
            row.water = if reference > 1e-6 {
                (near_bed_speed(height_at(e, depth), tp, depth) + c) / reference
            } else {
                1.0
            };
            if let Some(cur) = s.current {
                row.water_dir = wrap((nearest(cur, extent_m, p.u, p.v) - toward).to_radians());
            }
        }
        weather.sea = Some(SeaWeather {
            wave_height_m: hs,
            period_s: tp,
            depth_m: d_ref,
            current_mps: c,
            current_toward_deg: compass_to_mimea_deg(toward),
        });
    }
    Ok((plants, weather, dropped))
}

/// The instances file's columns, in order.
pub const COLUMNS: [&str; 10] = [
    "variant",
    "x",
    "y",
    "z",
    "yaw",
    "scale",
    "wind",
    "wind_dir",
    "water",
    "water_dir",
];

/// Draw settings carried in the instances file.
#[derive(Debug, Clone, Default)]
pub struct Draw {
    /// How far away the plants are still drawn, metres.
    pub cull_m: Option<f32>,
    /// Whether the plants cast shadows.
    pub cast_shadows: Option<bool>,
}

/// Write a `mimea-instances` v1 file (streamed: a million plants is ~70 MB of rows, millimetre
/// positions and four-decimal factors). Returns the bytes written.
pub fn write_instances(
    path: &std::path::Path,
    extent_m: [f64; 2],
    name: &str,
    assets_dir: &str,
    variants: &[String],
    plants: &[Plant],
    draw: &Draw,
) -> JdResult<u64> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = std::fs::File::create(path)?;
    let mut w = std::io::BufWriter::new(file);
    let head = serde_json::json!({
        "format": "mimea-instances", "version": 1, "name": name, "assets_dir": assets_dir,
        "generator": concat!("jenga-dunia ", env!("CARGO_PKG_VERSION")),
        "frame": "+X east, +Y up, +Z south, metres, origin at the world centre",
        // The world's size: engines that place the terrain by a corner (Unreal's Landscape, Unity's
        // Terrain) offset the plants by half of it.
        "world_extent_m": extent_m,
        "variants": variants, "columns": COLUMNS,
    });
    let mut head = serde_json::to_string(&head)?;
    head.pop(); // reopen the object for the optional fields and the rows
    write!(w, "{head}")?;
    if let Some(c) = draw.cull_m {
        write!(w, ",\"cull_m\":{c}")?;
    }
    if let Some(s) = draw.cast_shadows {
        write!(w, ",\"cast_shadows\":{s}")?;
    }
    write!(w, ",\"instances\":[")?;
    for (i, p) in plants.iter().enumerate() {
        if i > 0 {
            w.write_all(b",")?;
        }
        write!(
            w,
            "\n[{},{:.3},{:.3},{:.3},{:.4},{:.3},{:.4},{:.4},{:.4},{:.4}]",
            p.variant,
            p.pos[0],
            p.pos[1],
            p.pos[2],
            p.yaw,
            p.scale,
            p.wind,
            p.wind_dir,
            p.water,
            p.water_dir
        )?;
    }
    w.write_all(b"\n]}\n")?;
    w.flush()?;
    Ok(std::fs::metadata(path)?.len())
}

/// Write a `mimea-weather` v1 file.
pub fn write_weather(path: &std::path::Path, weather: &Weather) -> JdResult<u64> {
    let mut v = serde_json::json!({ "format": "mimea-weather", "version": 1 });
    if let (Some(out), serde_json::Value::Object(w)) =
        (v.as_object_mut(), serde_json::to_value(weather)?)
    {
        out.extend(w);
    }
    let bytes = serde_json::to_vec_pretty(&v)?;
    std::fs::write(path, &bytes)?;
    Ok(bytes.len() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(w: u32, h: u32, f: impl Fn(u32, u32) -> f32 + Sync) -> Heightfield {
        let mut hf = Heightfield::new(w, h, 32, 0).expect("hf");
        hf.fill_with(f);
        hf
    }

    #[test]
    fn a_ridge_speeds_the_wind_up_and_its_lee_hollow_slows_it() {
        // A north–south ridge at x = 32 under a westerly: the windward (west) slope and the crest
        // speed up, the lee foot and the valley floor slow down; no slope turns nothing.
        let h = field(64, 64, |x, _| {
            100.0 * (-((x as f32 - 32.0) / 6.0).powi(2)).exp()
        });
        let (speed, turn) = terrain_wind(&h, [10.0, 10.0], 270.0, 60.0).expect("wind");
        let (windward, crest, lee, flat) = (
            speed.get(26, 32),
            speed.get(32, 32),
            speed.get(40, 32),
            speed.get(2, 32),
        );
        assert!(
            crest > flat && windward > lee,
            "crest {crest} windward {windward} lee {lee} flat {flat}"
        );
        assert!(crest > 1.0 && lee < 1.0, "crest {crest} lee {lee}");
        assert!((0.5..=1.5).contains(&crest) && (0.5..=1.5).contains(&lee));
        // A slope square to the wind does not turn it (sin 2(ξ−θ) = 0 for ξ = θ ± 180°).
        assert!(turn.get(26, 32).abs() < 1e-4 && turn.get(40, 32).abs() < 1e-4);
        // A flat world: every factor exactly 1, no turn.
        let (s, t) =
            terrain_wind(&field(16, 16, |_, _| 5.0), [10.0, 10.0], 270.0, 30.0).expect("flat");
        assert!((0..16).all(|x| s.get(x, 7) == 1.0 && t.get(x, 7) == 0.0));
        // A plain with one hill: the plain far from it keeps the world wind exactly (zero slope and
        // zero curvature stay zero however lopsided the hill's own values are).
        let hill = field(64, 64, |x, y| {
            200.0 * (-(((x as f32 - 50.0).powi(2) + (y as f32 - 50.0).powi(2)) / 20.0)).exp()
        });
        let (s, _) = terrain_wind(&hill, [10.0, 10.0], 270.0, 60.0).expect("hill");
        assert!(
            (s.get(5, 5) - 1.0).abs() < 1e-4 && s.get(50, 50) > 1.05,
            "plain {} hilltop {}",
            s.get(5, 5),
            s.get(50, 50)
        );
        // A slope oblique to the wind turns it (Ryan's diverting term).
        let tilted = field(32, 32, |x, y| x as f32 + y as f32 + 0.02 * (x * y) as f32);
        let (_, t) = terrain_wind(&tilted, [10.0, 10.0], 270.0, 30.0).expect("tilted");
        assert!(t.get(16, 16).abs() > 1e-3, "{}", t.get(16, 16));
    }

    #[test]
    fn near_bed_speed_follows_airy_and_fades_with_depth() {
        // Shallow-water limit: u_b → H/2 · √(g/d) as kd → 0.
        let (h, t, d) = (1.0, 10.0, 1.0);
        let shallow = 0.5 * h * (G / d).sqrt();
        assert!(
            (near_bed_speed(h, t, d) / shallow - 1.0).abs() < 0.03,
            "{} vs {shallow}",
            near_bed_speed(h, t, d)
        );
        // Deeper beds move less; deep water not at all; calm is zero.
        assert!(near_bed_speed(1.0, 8.0, 5.0) > near_bed_speed(1.0, 8.0, 20.0));
        assert_eq!(near_bed_speed(1.0, 4.0, 1000.0), 0.0);
        assert_eq!(near_bed_speed(0.0, 8.0, 5.0), 0.0);
    }

    #[test]
    fn plants_pick_their_habitat_and_carry_the_local_flow() {
        // West half land rising east to west, east half sea deepening to 30 m eastwards.
        let (w, h) = (64u32, 32u32);
        let extent = [640.0f64, 320.0];
        let ground = field(w, h, |x, _| 32.0 - x as f32);
        let depth = field(w, h, |x, _| (x as f32 - 32.0).max(0.0));
        let points: Vec<ScatterPoint> = (0..w)
            .flat_map(|x| (0..h).map(move |y| (x, y)))
            .map(|(x, y)| ScatterPoint {
                u: x as f32 * 10.0 + 5.0,
                v: y as f32 * 10.0 + 5.0,
                z: 32.0 - x as f32,
                r: 0.5,
                age: 1.0,
                n: [0.0, 0.0, 1.0],
            })
            .collect();
        let species = vec![
            Species {
                variants: vec!["oak_v0".into(), "oak_v1".into()],
                weight: 1.0,
                habitat: Habitat::default(),
            },
            Species {
                variants: vec!["kelp_v0".into()],
                weight: 1.0,
                habitat: Habitat {
                    medium: Medium::Water,
                    depth_m: Some([Some(7.0), Some(25.0)]),
                },
            },
        ];
        let sea = Sea {
            depth: &depth,
            exposure: None,
            current: None,
            fetch_km: Some(20.0),
        };
        let (plants, weather, dropped) = plant(
            &points,
            Some(&ground),
            extent,
            &species,
            270.0,
            10.0,
            60.0,
            Some(&sea),
            Ground::default(),
            7,
        )
        .expect("plant");
        // Land cells grow oaks; kelp only between 7 and 25 m; the shallows and the deep are bare.
        for p in &plants {
            let u = p.pos[0] + 320.0;
            let d = (u / 10.0 - 0.5 - 32.0).max(0.0);
            match p.variant {
                0 | 1 => assert!(d <= 0.0 && p.water == 0.0, "oak at depth {d}"),
                2 => assert!(
                    (7.0..=25.0).contains(&d) && p.water > 0.0,
                    "kelp at depth {d}"
                ),
                v => panic!("variant {v}"),
            }
        }
        assert!(plants.iter().any(|p| p.variant == 0) && plants.iter().any(|p| p.variant == 1));
        // The waterline column (dry itself, wet beside it) grows neither oaks nor kelp.
        assert!(
            !plants
                .iter()
                .any(|p| (p.pos[0] + 320.0 - 325.0).abs() < 1.0)
        );
        assert!(
            plants
                .iter()
                .any(|p| (p.pos[0] + 320.0 - 315.0).abs() < 1.0)
        );
        assert_eq!(dropped as usize + plants.len(), points.len());
        // Shallower kelp feels more water than deeper kelp.
        let kelp = |du: f32| {
            plants
                .iter()
                .find(|p| p.variant == 2 && (p.pos[0] + 320.0 - du).abs() < 1.0)
                .expect("kelp")
                .water
        };
        assert!(
            kelp(395.0) > kelp(565.0),
            "{} vs {}",
            kelp(395.0),
            kelp(565.0)
        );
        // A westerly blows toward +x (0°); the sea carries the median kelp depth.
        assert_eq!(weather.wind.toward_deg, 0.0);
        let sea = weather.sea.expect("sea");
        assert!(
            (7.0..=25.0).contains(&sea.depth_m)
                && (sea.current_mps - 0.3).abs() < 1e-6
                && sea.current_toward_deg == 0.0,
            "{sea:?}"
        );
        // Frame: x = u − extent/2 (east), z = extent/2 − v (south), y the height.
        let p = plants.iter().find(|p| p.variant < 2).expect("oak");
        assert!(p.pos[0] < 0.0 && p.pos[1] > 0.0);
    }

    #[test]
    fn plants_stand_on_the_lower_triangulation() {
        // A twisted, rough field: each plant at or under both of its cell's triangulations, on one.
        let h = field(32, 32, |x, y| {
            ((x * 7 + y * 13) % 11) as f32 * 3.0 + (x * y) as f32 * 0.1
        });
        let extent = [320.0f64, 320.0];
        let points: Vec<ScatterPoint> = (0..200)
            .map(|i| {
                let (u, v) = (unit(mix(i)) * 310.0 + 5.0, unit(mix(i ^ 99)) * 310.0 + 5.0);
                ScatterPoint {
                    u,
                    v,
                    z: sample(&h, extent, u, v),
                    r: 0.5,
                    age: 1.0,
                    n: [0.0, 0.0, 1.0],
                }
            })
            .collect();
        let sp = [Species {
            variants: vec!["a".into()],
            weight: 1.0,
            habitat: Habitat::default(),
        }];
        let (plants, _, _) = plant(
            &points,
            Some(&h),
            extent,
            &sp,
            270.0,
            8.0,
            60.0,
            None,
            Ground::default(),
            1,
        )
        .expect("plant");
        let mut sank = 0.0f32;
        for (p, q) in plants.iter().zip(&points) {
            let (a, b) = splits(&h, q.u / 10.0 - 0.5, q.v / 10.0 - 0.5);
            assert!(
                p.pos[1] <= a.min(b) + 1e-4 && (p.pos[1] - a.min(b)).abs() < 1e-4,
                "{} vs {a} {b}",
                p.pos[1]
            );
            sank = sank.max(q.z - p.pos[1]);
        }
        assert!(sank > 0.1, "bilinear would have floated: {sank}");
        // Engines read corner-aligned samples: Unity a 33² terrain over this 32² field (sample i at
        // i × extent / 32, the edge repeated), Unreal the field's own 32² (i × extent / 31).
        for (engine, n) in [(EngineProfile::Unity, 32.0), (EngineProfile::Unreal, 31.0)] {
            let g = Ground::Engine {
                engine,
                tiles: 1,
                shared: false,
            };
            let (plants, _, _) =
                plant(&points, Some(&h), extent, &sp, 270.0, 8.0, 60.0, None, g, 1)
                    .expect("engine");
            for (p, q) in plants.iter().zip(&points) {
                let (a, b) = splits(&h, q.u / 320.0 * n, q.v / 320.0 * n);
                assert!(
                    (p.pos[1] - a.min(b)).abs() < 1e-4,
                    "{engine:?}: {} vs {a} {b}",
                    p.pos[1]
                );
            }
        }
        // A tiled Unity export with shared edges: 2 × 2 tiles of 17 samples resampled from the world
        // (tile_of), each 160 m wide and its own terrain; a plant reads its own tile.
        let g = Ground::Engine {
            engine: EngineProfile::Unity,
            tiles: 2,
            shared: true,
        };
        let (plants, _, _) =
            plant(&points, Some(&h), extent, &sp, 270.0, 8.0, 60.0, None, g, 1).expect("tiled");
        for (p, q) in plants.iter().zip(&points) {
            let (tx, ty) = (((q.u / 160.0) as u32).min(1), ((q.v / 160.0) as u32).min(1));
            let tile = jd_terrain::profiles::tile_of(&h, 2, tx, ty, true).expect("tile");
            let (a, b) = splits(
                &tile,
                (q.u - tx as f32 * 160.0) / 160.0 * (tile.width() - 1) as f32,
                (q.v - ty as f32 * 160.0) / 160.0 * (tile.height() - 1) as f32,
            );
            assert!(
                (p.pos[1] - a.min(b)).abs() < 1e-4,
                "tile ({tx}, {ty}): {} vs {a} {b}",
                p.pos[1]
            );
        }
        // The mesh export at step 2: the coarse grid's own triangles (vertices every 2nd sample and
        // the last), never above either of them.
        let (plants, _, _) = plant(
            &points,
            Some(&h),
            extent,
            &sp,
            270.0,
            8.0,
            60.0,
            None,
            Ground::Mesh { step: 2 },
            1,
        )
        .expect("step");
        let coarse = {
            let mut c = Heightfield::new(17, 17, 32, 0).expect("c");
            c.fill_with(|x, y| h.get((x * 2).min(31), (y * 2).min(31)));
            c
        };
        for (p, q) in plants.iter().zip(&points) {
            // Coarse vertex g at sample 2g: s / 2 in coarse samples, the last span 31 − 30 = 1 long.
            let to = |m: f32| {
                let s = (m / 10.0 - 0.5).clamp(0.0, 31.0);
                if s >= 30.0 {
                    15.0 + (s - 30.0)
                } else {
                    s / 2.0
                }
            };
            let (a, b) = splits(&coarse, to(q.u), to(q.v));
            assert!(
                (p.pos[1] - a.min(b)).abs() < 1e-3,
                "step 2: {} vs {a} {b}",
                p.pos[1]
            );
        }
    }

    #[test]
    fn waves_break_in_the_shallows() {
        // Seagrass from 1 cm to 4 m deep under a gale's sea: depth-limited breaking (H ≤ 0.78 d)
        // keeps the near-bed speed finite — without it the 1 cm plant would feel hundreds of times
        // the reference.
        let depth = field(64, 4, |x, _| 0.01 + x as f32 * 0.0625);
        let points: Vec<ScatterPoint> = (0..64)
            .map(|x| ScatterPoint {
                u: x as f32 * 10.0 + 5.0,
                v: 5.0,
                z: 0.0,
                r: 0.3,
                age: 1.0,
                n: [0.0, 0.0, 1.0],
            })
            .collect();
        let grass = [Species {
            variants: vec!["sg_v0".into()],
            weight: 1.0,
            habitat: Habitat {
                medium: Medium::Water,
                depth_m: None,
            },
        }];
        let sea = Sea {
            depth: &depth,
            exposure: None,
            current: None,
            fetch_km: None,
        };
        let (plants, _, _) = plant(
            &points,
            None,
            [640.0, 40.0],
            &grass,
            270.0,
            20.0,
            60.0,
            Some(&sea),
            Ground::default(),
            1,
        )
        .expect("plant");
        let max = plants.iter().map(|p| p.water).fold(0.0f32, f32::max);
        assert!(plants.len() == 64 && max < 3.0, "max water {max}");
    }

    #[test]
    fn conventions_and_the_files() {
        assert_eq!(compass_to_mimea_deg(270.0 + 180.0), 0.0); // a westerly blows toward +x
        assert_eq!(compass_to_mimea_deg(180.0), 90.0); // toward the south = +z
        assert!((wrap(3.5 * PI) - (-0.5 * PI)).abs() < 1e-5 && wrap(PI) == PI);
        let dir = tempfile::tempdir().expect("dir");
        let plants = [Plant {
            variant: 1,
            pos: [1.0, 2.0, -3.0],
            yaw: 0.5,
            scale: 1.0,
            wind: 1.2,
            wind_dir: -0.1,
            water: 0.0,
            water_dir: 0.0,
        }];
        let path = dir.path().join("trees.mimea-instances.json");
        let draw = Draw {
            cull_m: Some(300.0),
            cast_shadows: Some(false),
        };
        write_instances(
            &path,
            [640.0, 320.0],
            "trees",
            "plants",
            &["a_v0".into(), "b_v0".into()],
            &plants,
            &draw,
        )
        .expect("write");
        let v: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).expect("read")).expect("json");
        assert_eq!(v["format"], "mimea-instances");
        assert_eq!(v["world_extent_m"], serde_json::json!([640.0, 320.0]));
        assert_eq!(v["columns"].as_array().expect("cols").len(), 10);
        assert_eq!(
            v["instances"][0],
            serde_json::json!([1, 1.0, 2.0, -3.0, 0.5, 1.0, 1.2, -0.1, 0.0, 0.0])
        );
        assert_eq!(
            (v["cull_m"].as_f64(), v["cast_shadows"].as_bool()),
            (Some(300.0), Some(false))
        );
        let wp = dir.path().join("w.json");
        write_weather(
            &wp,
            &Weather {
                wind: WindWeather {
                    speed_mps: 8.0,
                    toward_deg: 0.0,
                },
                sea: None,
            },
        )
        .expect("weather");
        let v: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&wp).expect("read")).expect("json");
        assert_eq!(
            (v["format"].as_str(), v["wind"]["speed_mps"].as_f64()),
            (Some("mimea-weather"), Some(8.0))
        );
        assert!(v.get("sea").is_none());
    }
}

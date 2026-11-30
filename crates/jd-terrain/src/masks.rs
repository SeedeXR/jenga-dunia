//! Masks and filters from World Creator's distribution and filter lists that the graph lacked
//! (`docs/research/world-creator-parity-2026-10-24.md` gaps 3 and 5): the sun-direction /
//! aspect mask, sky occlusion, and the border fade (zero edge / border blend) — and the wet ground
//! beside water that a material's multiply layer darkens (Terrain3D paints it by hand).

use jd_types::{JdError, JdResult};

use crate::Heightfield;

fn check_spacing(spacing_m: [f32; 2]) -> JdResult<()> {
    if !spacing_m.iter().all(|s| *s > 0.0 && s.is_finite()) {
        return Err(JdError::invalid(
            "spacing_m",
            "sample spacing must be positive",
        ));
    }
    Ok(())
}

/// How much each cell faces `azimuth_deg` (clockwise from north): 1 for a slope falling away
/// from that direction's source — i.e. lit by a sun there — 0 facing away, 0.5 flat. `strength`
/// (0..1) is how fast the mask saturates with slope: at 1 a 45° slope facing the sun is fully 1.
pub fn aspect_mask(
    h: &Heightfield,
    spacing_m: [f32; 2],
    azimuth_deg: f32,
    strength: f32,
) -> JdResult<Heightfield> {
    check_spacing(spacing_m)?;
    if !azimuth_deg.is_finite() || !(0.0..=1.0).contains(&strength) {
        return Err(JdError::invalid(
            "azimuth_deg",
            "azimuth must be finite and strength within 0..=1",
        ));
    }
    let (w, hh) = (h.width() as i64, h.height() as i64);
    let rad = azimuth_deg.to_radians();
    // Direction the light comes from, in layer axes (u east, v north).
    let (lx, ly) = (rad.sin(), rad.cos());
    let mut out = h.clone();
    out.fill_with(|x, y| {
        let (xi, yi) = (x as i64, y as i64);
        let g = |xx: i64, yy: i64| h.get(xx.clamp(0, w - 1) as u32, yy.clamp(0, hh - 1) as u32);
        let dx = (g(xi + 1, yi) - g(xi - 1, yi)) / (2.0 * spacing_m[0]);
        let dy = (g(xi, yi + 1) - g(xi, yi - 1)) / (2.0 * spacing_m[1]);
        // A slope faces the light when its downhill side points at it, i.e. the ground falls
        // towards the light: −∇h · light > 0 (a south-facing slope descends southwards).
        let facing = -(dx * lx + dy * ly) * strength.max(1e-6);
        (0.5 + 0.5 * facing.clamp(-1.0, 1.0)).clamp(0.0, 1.0)
    });
    Ok(out)
}

/// Sky occlusion 0..1: how much of the sky above a cell is hidden by terrain within `reach_m`,
/// from the highest elevation angle seen along each of 8 directions (0 on an open plain, high
/// at the bottom of a gorge). An ambient-occlusion and cavity mask; `1 − occlusion` is the sky view.
pub fn occlusion_mask(h: &Heightfield, spacing_m: [f32; 2], reach_m: f32) -> JdResult<Heightfield> {
    check_spacing(spacing_m)?;
    if !(reach_m >= spacing_m[0].max(spacing_m[1]) && reach_m.is_finite()) {
        return Err(JdError::invalid(
            "reach_m",
            "must reach at least one neighbouring cell",
        ));
    }
    let (w, hh) = (h.width() as i64, h.height() as i64);
    const DIRS: [(i64, i64); 8] = [
        (1, 0),
        (1, 1),
        (0, 1),
        (-1, 1),
        (-1, 0),
        (-1, -1),
        (0, -1),
        (1, -1),
    ];
    let mut out = h.clone();
    out.fill_with(|x, y| {
        let (xi, yi) = (x as i64, y as i64);
        let z0 = h.get(x, y);
        let mut sum = 0.0f32;
        for (dx, dy) in DIRS {
            let step = (dx as f32 * spacing_m[0]).hypot(dy as f32 * spacing_m[1]);
            let mut best = 0.0f32;
            let mut k = 1i64;
            while (k as f32) * step <= reach_m {
                let (nx, ny) = (xi + dx * k, yi + dy * k);
                if nx < 0 || ny < 0 || nx >= w || ny >= hh {
                    break;
                }
                let rise = h.get(nx as u32, ny as u32) - z0;
                if rise > 0.0 {
                    best = best.max((rise / (k as f32 * step)).atan());
                }
                k += 1;
            }
            sum += best / std::f32::consts::FRAC_PI_2;
        }
        (sum / 8.0).clamp(0.0, 1.0)
    });
    Ok(out)
}

/// Border fade: within `width_m` of the layer's edge the heights blend towards `edge_m`
/// (smoothstep), so a world tiles or sits in an engine without a cliff at its border
/// (World Creator's Zero Edge / Border Blend).
pub fn edge_fade(
    h: &Heightfield,
    spacing_m: [f32; 2],
    width_m: f32,
    edge_m: f32,
) -> JdResult<Heightfield> {
    check_spacing(spacing_m)?;
    if !(width_m > 0.0 && width_m.is_finite()) || !edge_m.is_finite() {
        return Err(JdError::invalid(
            "width_m",
            "width must be positive and edge_m finite",
        ));
    }
    let (w, hh) = (h.width() as f32, h.height() as f32);
    let mut out = h.clone();
    out.fill_with(|x, y| {
        let (u, v) = (
            (x as f32 + 0.5) * spacing_m[0],
            (y as f32 + 0.5) * spacing_m[1],
        );
        let d = u
            .min(w * spacing_m[0] - u)
            .min(v)
            .min(hh * spacing_m[1] - v);
        let t = (d / width_m).clamp(0.0, 1.0);
        let s = t * t * (3.0 - 2.0 * t);
        let z = h.get(x, y);
        edge_m + (z - edge_m) * s
    });
    Ok(out)
}

/// Pattern masks: a regular design in world metres (World Creator's Dots / Grid / Stripes
/// distributions) — fields for scatter, materials or a stamp's `t`.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
    Default,
)]
#[serde(rename_all = "snake_case")]
pub enum Pattern {
    /// Discs of radius `width_m` on a `period_m` grid.
    #[default]
    Dots,
    /// Lines of `width_m` along both axes every `period_m`.
    Grid,
    /// Bands of `width_m` every `period_m`, running along the pattern's y axis.
    Stripes,
    /// Alternating `period_m` squares.
    Checker,
}

/// A 0..1 pattern mask over a field's footprint in layer metres (u east from the west edge,
/// v north from the south edge, like placed shapes); `angle_deg` rotates the design clockwise
/// from north, `softness` (0..1, as a share of `width_m`) blurs the edges.
pub fn pattern_mask(
    h: &Heightfield,
    spacing_m: [f32; 2],
    kind: Pattern,
    period_m: f32,
    width_m: f32,
    angle_deg: f32,
    softness: f32,
) -> JdResult<Heightfield> {
    check_spacing(spacing_m)?;
    if !(period_m > 0.0 && period_m.is_finite())
        || !(width_m > 0.0 && width_m.is_finite() && width_m <= period_m)
    {
        return Err(JdError::invalid("period_m", "need 0 < width_m ≤ period_m"));
    }
    if !(0.0..=1.0).contains(&softness) || !angle_deg.is_finite() {
        return Err(JdError::invalid(
            "softness",
            "softness must be within 0..=1 and the angle finite",
        ));
    }
    let (sr, cr) = angle_deg.to_radians().sin_cos();
    let soft = (softness * width_m).max(1e-6);
    let edge = |d: f32| ((d / soft) * 0.5 + 0.5).clamp(0.0, 1.0); // d ≥ 0 inside
    let mut out = h.clone();
    out.fill_with(|x, y| {
        let u = (x as f32 + 0.5) * spacing_m[0];
        let v = (y as f32 + 0.5) * spacing_m[1];
        let (px, py) = (u * cr - v * sr, u * sr + v * cr);
        let (fx, fy) = (px.rem_euclid(period_m), py.rem_euclid(period_m));
        let half = width_m * 0.5;
        match kind {
            Pattern::Dots => {
                let d = (fx - period_m * 0.5).hypot(fy - period_m * 0.5);
                edge(width_m - d)
            }
            Pattern::Grid => {
                let dx = (fx - period_m * 0.5).abs();
                let dy = (fy - period_m * 0.5).abs();
                edge((half - dx).max(half - dy))
            }
            Pattern::Stripes => edge(half - (fx - period_m * 0.5).abs()),
            Pattern::Checker => {
                let cx = (px / period_m).floor() as i64;
                let cy = (py / period_m).floor() as i64;
                let inside = (cx + cy).rem_euclid(2) == 0;
                let dx = (fx.min(period_m - fx)).min(fy.min(period_m - fy));
                let w = edge(dx);
                if inside { w } else { 1.0 - w }
            }
        }
    });
    Ok(out)
}

/// Whole-terrain actions (World Creator's Flip X / Flip Y / Rot Left / Rot Right / Flatten).
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
    Default,
)]
#[serde(rename_all = "snake_case")]
pub enum TerrainAction {
    /// Mirror east ↔ west.
    #[default]
    FlipX,
    /// Mirror north ↔ south.
    FlipY,
    /// Turn 90° counter-clockwise seen from above (east goes north). Square fields only.
    RotateLeft,
    /// Turn 90° clockwise seen from above (east goes south). Square fields only.
    RotateRight,
    /// Every cell to one height: `height_m`, or the field's mean when it is not given.
    Flatten,
}

/// Apply a whole-terrain action. Row 0 is the south edge, column 0 the west edge.
pub fn terrain_action(
    h: &Heightfield,
    action: TerrainAction,
    height_m: Option<f32>,
) -> JdResult<Heightfield> {
    let (w, hh) = (h.width(), h.height());
    if matches!(
        action,
        TerrainAction::RotateLeft | TerrainAction::RotateRight
    ) && w != hh
    {
        return Err(JdError::invalid(
            "action",
            format!("a 90° turn needs a square world; this one is {w}×{hh}"),
        )
        .next("Flip instead, or make the world square."));
    }
    if let Some(v) = height_m
        && !v.is_finite()
    {
        return Err(JdError::invalid("height_m", "must be finite"));
    }
    let mut out = h.clone();
    match action {
        TerrainAction::FlipX => out.fill_with(|x, y| h.get(w - 1 - x, y)),
        TerrainAction::FlipY => out.fill_with(|x, y| h.get(x, hh - 1 - y)),
        // New (x, y) is where old (x0, y0) lands: CCW sends old east (x0 = w − 1) to new north.
        TerrainAction::RotateLeft => out.fill_with(|x, y| h.get(y, hh - 1 - x)),
        TerrainAction::RotateRight => out.fill_with(|x, y| h.get(w - 1 - y, x)),
        TerrainAction::Flatten => {
            let v = height_m.unwrap_or(h.stats().mean as f32);
            out.fill_with(|_, _| v);
        }
    }
    Ok(out)
}

/// Ground wetted by standing water (a `water` depth layer: rivers, lakes, the sea, wetlands): 1
/// under the water, fading to 0 over `reach_m` along the ground from its edge and over `rise_m`
/// above the nearest water's surface (the splash and capillary fringe; a bank 3 m above a river
/// stays dry). Smoothstep falloffs.
pub fn wet_ground(
    h: &Heightfield,
    water: &Heightfield,
    spacing_m: [f32; 2],
    reach_m: f32,
    rise_m: f32,
) -> JdResult<Heightfield> {
    if (water.width(), water.height()) != (h.width(), h.height()) {
        return Err(JdError::invalid("water", "must match the terrain's size"));
    }
    for (name, v) in [("reach_m", reach_m), ("rise_m", rise_m)] {
        if !(v > 0.0 && v.is_finite()) {
            return Err(JdError::invalid(name, "must be positive"));
        }
    }
    let (w, ht) = (h.width() as usize, h.height() as usize);
    let at = |f: &Heightfield, i: usize| f.get((i % w) as u32, (i / w) as u32);
    let wet = |i: usize| at(water, i) > 1e-3;
    let (dist, origin) = crate::dist::nearest_seed(
        &vec![true; w * ht],
        (0..w * ht).filter(|&i| wet(i)),
        w,
        ht,
        spacing_m,
        reach_m,
        None,
    )?;
    let fade = |x: f32| {
        let t = x.clamp(0.0, 1.0);
        1.0 - t * t * (3.0 - 2.0 * t)
    };
    let mut out = Heightfield::new(h.width(), h.height(), h.tile_size(), h.halo())?;
    out.fill_with(|x, y| {
        let i = y as usize * w + x as usize;
        let o = origin[i] as usize;
        if origin[i] == u32::MAX {
            return 0.0;
        }
        let rise = at(h, i) - (at(h, o) + at(water, o));
        fade(dist[i] / reach_m) * fade(rise.max(0.0) / rise_m)
    });
    Ok(out)
}

/// A material row's automatic placement (Terrain3D's autoshader, World Creator's height and slope
/// filters): its weight is band(height) × band(slope), each band soft over its fade.
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// Heights the row covers, metres `[from, to]`; unset = every height.
    #[serde(default)]
    pub height_m: Option<[f32; 2]>,
    /// Slopes the row covers, degrees `[from, to]` (rock on cliffs: `[35, 90]`); unset = every slope.
    #[serde(default)]
    pub slope_deg: Option<[f32; 2]>,
    /// Width of the height band's soft edges, metres (0 = a hard line).
    #[serde(default = "rule_height_fade")]
    pub height_fade_m: f32,
    /// Width of the slope band's soft edges, degrees.
    #[serde(default = "rule_slope_fade")]
    pub slope_fade_deg: f32,
}
fn rule_height_fade() -> f32 {
    10.0
}
fn rule_slope_fade() -> f32 {
    5.0
}

impl Rule {
    /// Bands run from ≤ to, fades are ≥ 0.
    pub fn validate(&self) -> JdResult<()> {
        for (name, band, fade) in [
            ("rule.height_m", self.height_m, self.height_fade_m),
            ("rule.slope_deg", self.slope_deg, self.slope_fade_deg),
        ] {
            if !(fade >= 0.0 && fade.is_finite())
                || band.is_some_and(|[a, b]| !(a.is_finite() && b.is_finite() && a <= b))
            {
                return Err(JdError::invalid(
                    name,
                    "a band is [from, to] with from ≤ to, its fade ≥ 0",
                ));
            }
        }
        Ok(())
    }
}

/// The 0..1 weight `rule` gives every cell of `h`.
pub fn rule_mask(h: &Heightfield, spacing_m: [f32; 2], rule: &Rule) -> JdResult<Heightfield> {
    rule.validate()?;
    // Soft edges: a smoothstep across `fade` centred on each end (a step when fade is 0).
    let edge = |v: f32, at: f32, fade: f32| {
        if fade == 0.0 {
            return f32::from(u8::from(v >= at));
        }
        let t = ((v - at) / fade + 0.5).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    // An end at or past the domain's own limit (0° / 90°, the field's lowest / highest point) has
    // no fade: a band "from 0°" covers flat ground fully, not by half.
    let band = |v: f32, b: Option<[f32; 2]>, fade: f32, [min, max]: [f32; 2]| {
        b.map_or(1.0, |[lo, hi]| {
            let below = if lo <= min { 1.0 } else { edge(v, lo, fade) };
            let above = if hi >= max { 0.0 } else { edge(v, hi, fade) };
            below * (1.0 - above)
        })
    };
    let slope = crate::sim::slope_mask(h, spacing_m, 90.0)?;
    let st = h.stats();
    let mut out = Heightfield::new(h.width(), h.height(), h.tile_size(), h.halo())?;
    out.fill_with(|x, y| {
        band(
            h.get(x, y),
            rule.height_m,
            rule.height_fade_m,
            [st.min, st.max],
        ) * band(
            slope.get(x, y) * 90.0,
            rule.slope_deg,
            rule.slope_fade_deg,
            [0.0, 90.0],
        )
    });
    Ok(out)
}

/// Where a character can walk: 1 on ground no steeper than `max_slope_deg`, not under more than
/// `max_wade_m` of `water`, not in a hole (`holes` ≥ 0.5) and not painted off-limits (`block` ≥
/// 0.5); 0 elsewhere. The second field is 1 only where something other than slope blocks the way —
/// what an engine's navmesh, which measures slope itself, cannot see.
pub fn walkable(
    h: &Heightfield,
    spacing_m: [f32; 2],
    max_slope_deg: f32,
    max_wade_m: f32,
    water: Option<&Heightfield>,
    holes: Option<&Heightfield>,
    block: Option<&Heightfield>,
) -> JdResult<(Heightfield, Heightfield)> {
    if !(max_slope_deg > 0.0 && max_slope_deg <= 90.0) {
        return Err(JdError::invalid("max_slope_deg", "must be within (0, 90]"));
    }
    if !(max_wade_m >= 0.0 && max_wade_m.is_finite()) {
        return Err(JdError::invalid("max_wade_m", "must be ≥ 0"));
    }
    for (name, f) in [("water", water), ("holes", holes), ("block", block)] {
        if f.is_some_and(|f| (f.width(), f.height()) != (h.width(), h.height())) {
            return Err(JdError::invalid(name, "must match the terrain's size"));
        }
    }
    let slope = crate::sim::slope_mask(h, spacing_m, 90.0)?;
    let at = |f: Option<&Heightfield>, x, y| f.map_or(0.0, |f| f.get(x, y));
    let mut blocked = Heightfield::new(h.width(), h.height(), h.tile_size(), h.halo())?;
    blocked.fill_with(|x, y| {
        f32::from(u8::from(
            at(water, x, y) > max_wade_m || at(holes, x, y) >= 0.5 || at(block, x, y) >= 0.5,
        ))
    });
    let mut walk = blocked.clone();
    walk.fill_with(|x, y| {
        f32::from(u8::from(
            blocked.get(x, y) < 0.5 && slope.get(x, y) * 90.0 <= max_slope_deg,
        ))
    });
    Ok((walk, blocked))
}

/// An axis-aligned box in world metres: `u` east, `v` north from the south-west corner, `z` up.
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
pub struct NavBox {
    /// South-west, lowest corner `[u, v, z]`.
    pub min_m: [f32; 3],
    /// North-east, highest corner.
    pub max_m: [f32; 3],
}

/// Cover the cells of `blocked` ≥ 0.5 with as few rectangles as a greedy merge finds (each grows
/// east, then north, over cells not yet covered), as boxes from `pad_m` under the lowest ground to
/// `pad_m` over the highest inside them. As the engines lay the exported heightmap out, the first
/// and last samples sit on the world's edges, so each sample's box reaches half a spacing either
/// side of it (clamped to the world).
pub fn blocked_boxes(
    blocked: &Heightfield,
    h: &Heightfield,
    extent_m: [f64; 2],
    pad_m: f32,
) -> JdResult<Vec<NavBox>> {
    if (blocked.width(), blocked.height()) != (h.width(), h.height()) {
        return Err(JdError::invalid("blocked", "must match the terrain's size"));
    }
    let (w, ht) = (h.width() as usize, h.height() as usize);
    let sp = [
        extent_m[0] as f32 / (w.max(2) - 1) as f32,
        extent_m[1] as f32 / (ht.max(2) - 1) as f32,
    ];
    let edge = |i: usize, k: usize| ((i as f32 - 0.5) * sp[k]).clamp(0.0, extent_m[k] as f32);
    let mut done = vec![false; w * ht];
    let free = |done: &[bool], x: usize, y: usize| {
        !done[y * w + x] && blocked.get(x as u32, y as u32) >= 0.5
    };
    let mut boxes = Vec::new();
    for y in 0..ht {
        for x in 0..w {
            if !free(&done, x, y) {
                continue;
            }
            let mut x1 = x + 1;
            while x1 < w && free(&done, x1, y) {
                x1 += 1;
            }
            let mut y1 = y + 1;
            while y1 < ht && (x..x1).all(|i| free(&done, i, y1)) {
                y1 += 1;
            }
            let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
            for j in y..y1 {
                for i in x..x1 {
                    done[j * w + i] = true;
                    let z = h.get(i as u32, j as u32);
                    (lo, hi) = (lo.min(z), hi.max(z));
                }
            }
            boxes.push(NavBox {
                min_m: [edge(x, 0), edge(y, 1), lo - pad_m],
                max_m: [edge(x1, 0), edge(y1, 1), hi + pad_m],
            });
        }
    }
    Ok(boxes)
}

/// A field that tiles: blended with itself shifted by half its size (wrapped), weighted by a window
/// that is 0 at the edges and 1 inside a band of `blend` × half the size — the edges take the
/// shifted copy, whose own seam lies in the middle where the window hides it (Gaea's Seamless,
/// World Machine's tiling). The far edge then continues into the near one. `blend` in (0, 1].
pub fn seamless(h: &Heightfield, blend: f32) -> JdResult<Heightfield> {
    if !(blend > 0.0 && blend <= 1.0) {
        return Err(JdError::invalid("blend", "must be within (0, 1]"));
    }
    let (w, ht) = (h.width(), h.height());
    // Window: smoothstep of the distance to the nearer edge over the band, 0 at the edge sample.
    let window = |i: u32, n: u32| {
        // Capped at the middle so the window is exactly 1 there and hides the copy's seam.
        let band = (blend * n as f32 / 2.0).clamp(1.0, ((n - 1) / 2).max(1) as f32);
        let t = (i.min(n - 1 - i) as f32 / band).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let at = |x: u32, y: u32| h.get(x % w, y % ht);
    let mut out = h.clone();
    out.fill_with(|x, y| {
        let (wx, wy) = (window(x, w), window(y, ht));
        let (sx, sy) = (x + w / 2, y + ht / 2);
        wx * wy * at(x, y)
            + (1.0 - wx) * wy * at(sx, y)
            + wx * (1.0 - wy) * at(x, sy)
            + (1.0 - wx) * (1.0 - wy) * at(sx, sy)
    });
    Ok(out)
}

/// Sunlight over part of a year, relative to flat open ground at the same latitude (1 = as much,
/// above 1 on slopes facing the sun, 0 in permanent shadow) — Gaea's Sunlight, for snow-melt and
/// vegetation masks. The sun is sampled every `step_days` from `day_start` for `days` days and
/// every 15° of hour angle; its position from the latitude (Cooper's declination, 1969); each
/// cell's horizon in 16 directions within `reach_m` shades it. `north_deg`: the map's north as a
/// clockwise angle from +v (0 = up is north).
#[allow(clippy::too_many_arguments)]
pub fn insolation(
    h: &Heightfield,
    spacing_m: [f32; 2],
    latitude_deg: f32,
    north_deg: f32,
    day_start: u32,
    days: u32,
    reach_m: f32,
) -> JdResult<Heightfield> {
    check_spacing(spacing_m)?;
    if !(-90.0..=90.0).contains(&latitude_deg) || !north_deg.is_finite() {
        return Err(JdError::invalid(
            "latitude_deg",
            "within -90..=90, north_deg finite",
        ));
    }
    if !(1..=365).contains(&days) || day_start == 0 || day_start > 365 {
        return Err(JdError::invalid("days", "1..=365 days from day 1..=365"));
    }
    if !(reach_m >= spacing_m[0].max(spacing_m[1]) && reach_m.is_finite()) {
        return Err(JdError::invalid(
            "reach_m",
            "must reach at least one neighbouring cell",
        ));
    }
    use std::f32::consts::TAU;
    const DIRS: usize = 16;
    let (w, ht) = (h.width() as i64, h.height() as i64);
    // Horizon elevation per direction (k = 0 east, counter-clockwise in map space), by steps that
    // grow 25 % each — a few dozen samples reach kilometres.
    let horizon: Vec<[f32; DIRS]> = (0..w * ht)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let z0 = h.get(x as u32, y as u32);
            let mut hz = [0.0f32; DIRS];
            for (k, hzk) in hz.iter_mut().enumerate() {
                let a = k as f32 * TAU / DIRS as f32;
                let (dx, dy) = (a.cos(), a.sin());
                let mut d = spacing_m[0].min(spacing_m[1]);
                while d <= reach_m {
                    let (px, py) = (
                        x as f32 + dx * d / spacing_m[0],
                        y as f32 + dy * d / spacing_m[1],
                    );
                    if px < 0.0 || py < 0.0 || px > (w - 1) as f32 || py > (ht - 1) as f32 {
                        break;
                    }
                    let rise = h.get(px.round() as u32, py.round() as u32) - z0;
                    *hzk = hzk.max((rise / d).atan());
                    d *= 1.25;
                }
            }
            hz
        })
        .collect();
    // Sun directions (map east, map north, up) with their weight 1 each.
    let phi = latitude_deg.to_radians();
    let rot = north_deg.to_radians();
    let mut suns: Vec<[f32; 3]> = Vec::new();
    let step = (days / 24).max(1);
    let mut day = 0;
    while day < days {
        let n = ((day_start - 1 + day) % 365 + 1) as f32;
        let decl = 23.44f32.to_radians() * (TAU * (284.0 + n) / 365.0).sin();
        for hour in 0..24 {
            let omega = (hour as f32 * 15.0 - 180.0 + 7.5).to_radians();
            let sin_alt = phi.sin() * decl.sin() + phi.cos() * decl.cos() * omega.cos();
            if sin_alt <= 0.0 {
                continue;
            }
            let alt = sin_alt.asin();
            // Azimuth from true north, clockwise.
            let cos_az = ((decl.sin() - sin_alt * phi.sin()) / (alt.cos() * phi.cos()).max(1e-6))
                .clamp(-1.0, 1.0);
            let az = if omega < 0.0 {
                cos_az.acos()
            } else {
                TAU - cos_az.acos()
            };
            // Into map axes: the map's north is `rot` clockwise from true north.
            let a = az - rot;
            suns.push([alt.cos() * a.sin(), alt.cos() * a.cos(), sin_alt]);
        }
        day += step;
    }
    let flat: f32 = suns.iter().map(|s| s[2]).sum();
    if flat <= 0.0 {
        // Polar night over the whole period: no sun anywhere.
        let mut out = h.clone();
        out.fill_with(|_, _| 0.0);
        return Ok(out);
    }
    let mut out = h.clone();
    out.fill_with(|x, y| {
        let (xi, yi) = (x as i64, y as i64);
        let g = |dx: i64, dy: i64, sp: f32| {
            let (a, b) = ((xi - dx).max(0).min(w - 1), (xi + dx).max(0).min(w - 1));
            let (c, d) = ((yi - dy).max(0).min(ht - 1), (yi + dy).max(0).min(ht - 1));
            let span = ((b - a) + (d - c)).max(1) as f32 * sp;
            (h.get(b as u32, d as u32) - h.get(a as u32, c as u32)) / span
        };
        let (gx, gy) = (g(1, 0, spacing_m[0]), g(0, 1, spacing_m[1]));
        let len = (gx * gx + gy * gy + 1.0).sqrt();
        let n = [-gx / len, -gy / len, 1.0 / len];
        let hz = &horizon[(yi * w + xi) as usize];
        let mut sum = 0.0;
        for s in &suns {
            // The sun's map direction as a horizon index (0 = east, counter-clockwise).
            let ang = s[1].atan2(s[0]).rem_euclid(TAU);
            let k = ((ang / TAU * DIRS as f32).round() as usize) % DIRS;
            if s[2].asin() <= hz[k] {
                continue;
            }
            sum += (n[0] * s[0] + n[1] * s[1] + n[2] * s[2]).max(0.0);
        }
        sum / flat
    });
    Ok(out)
}

/// How [`match_reference`] maps heights onto the reference's.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Default,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum MatchMode {
    /// Quantile mapping: each height takes the reference height at the same rank, so the result
    /// has the reference's whole distribution (its hypsometry) and keeps its own shapes' order.
    #[default]
    Histogram,
    /// Linear: the field's range stretched onto the reference's.
    Range,
}

/// `h` remapped onto `reference`'s heights (Gaea's Match, World Machine's Mimic "Match
/// Elevations") — a generated insert that has to sit in a real DEM, a noise field given a real
/// landscape's hypsometry. Sizes may differ; only the reference's values matter.
pub fn match_reference(
    h: &Heightfield,
    reference: &Heightfield,
    mode: MatchMode,
) -> JdResult<Heightfield> {
    let mut theirs: Vec<f32> = reference
        .to_vec()
        .into_iter()
        .filter(|v| v.is_finite())
        .collect();
    if theirs.is_empty() {
        return Err(JdError::invalid("reference", "has no finite heights"));
    }
    theirs.sort_by(f32::total_cmp);
    let mut out = h.clone();
    match mode {
        MatchMode::Range => {
            let s = h.stats();
            let (lo, hi) = (theirs[0], theirs[theirs.len() - 1]);
            let span = (s.max - s.min).max(f32::EPSILON);
            out.fill_with(|x, y| lo + (h.get(x, y) - s.min) / span * (hi - lo));
        }
        MatchMode::Histogram => {
            // Rank every cell, then read the reference at that quantile.
            let mine = h.to_vec();
            let mut order: Vec<usize> = (0..mine.len()).collect();
            order.sort_by(|&a, &b| mine[a].total_cmp(&mine[b]));
            let mut v = vec![0.0f32; mine.len()];
            let n = mine.len().max(2) - 1;
            let at_rank = |rank: f64| {
                let q = rank / n as f64 * (theirs.len() - 1) as f64;
                let (k, f) = (q.floor() as usize, (q - q.floor()) as f32);
                let next = theirs[(k + 1).min(theirs.len() - 1)];
                theirs[k] + (next - theirs[k]) * f
            };
            // A run of equal heights takes one value — the reference at the run's middle rank —
            // so a flat plateau stays flat.
            let mut start = 0;
            while start < order.len() {
                let mut end = start + 1;
                while end < order.len() && mine[order[end]] == mine[order[start]] {
                    end += 1;
                }
                let z = at_rank((start + end - 1) as f64 / 2.0);
                for &i in &order[start..end] {
                    v[i] = z;
                }
                start = end;
            }
            let w = h.width() as usize;
            out.fill_with(|x, y| v[y as usize * w + x as usize]);
        }
    }
    Ok(out)
}

/// Undo the terraces of 8-bit (or any coarsely quantised) heights: smooth, then hold every sample
/// inside its own quantisation bin (± `step_m` / 2 of the stored value), and repeat — the result is
/// as smooth as the data allows yet never contradicts it (Gaea's Heal). `step_m` 0 = detect it: the
/// smallest gap between distinct heights.
pub fn heal(h: &Heightfield, step_m: f32, iterations: u32) -> JdResult<Heightfield> {
    if !(step_m >= 0.0 && step_m.is_finite()) || !(1..=500).contains(&iterations) {
        return Err(JdError::invalid("step_m", "step_m ≥ 0, iterations 1..=500"));
    }
    let step = if step_m > 0.0 {
        step_m
    } else {
        // The levels the data was stored at are the heights many samples share; values a
        // resampling put between them are rare. Keep the distinct heights held by at least a
        // quarter as many samples as a typical level, and take the smallest gap between those.
        let mut v: Vec<f32> = h.to_vec().into_iter().filter(|x| x.is_finite()).collect();
        v.sort_by(f32::total_cmp);
        let mut levels: Vec<(f32, usize)> = Vec::new();
        for x in v {
            match levels.last_mut() {
                Some((l, n)) if *l == x => *n += 1,
                _ => levels.push((x, 1)),
            }
        }
        // The typical stored level: the one holding the median sample when levels are ranked
        // by how many samples they hold (one-off in-between values cannot reach it).
        let total: usize = levels.iter().map(|(_, n)| *n).sum();
        let mut counts: Vec<usize> = levels.iter().map(|(_, n)| *n).collect();
        counts.sort_unstable_by(|a, b| b.cmp(a));
        let mut seen = 0;
        let typical = counts
            .iter()
            .find(|&&c| {
                seen += c;
                seen * 2 >= total
            })
            .copied()
            .unwrap_or(1);
        let kept: Vec<f32> = levels
            .iter()
            .filter(|(_, n)| *n * 4 >= typical)
            .map(|(l, _)| *l)
            .collect();
        kept.windows(2)
            .map(|w| w[1] - w[0])
            .filter(|d| *d > 0.0)
            .fold(f32::INFINITY, f32::min)
    };
    if !step.is_finite() {
        return Ok(h.clone()); // flat: nothing to heal
    }
    let (w, ht) = (h.width(), h.height());
    let mut cur = h.clone();
    for _ in 0..iterations {
        let prev = cur.clone();
        cur.fill_with(|x, y| {
            let (x0, x1) = (x.saturating_sub(1), (x + 1).min(w - 1));
            let (y0, y1) = (y.saturating_sub(1), (y + 1).min(ht - 1));
            let v = h.get(x, y);
            if !v.is_finite() {
                return v; // nodata stays as it is
            }
            // Non-finite neighbours count as this sample.
            let at = |xx, yy| {
                Some(prev.get(xx, yy))
                    .filter(|z| z.is_finite())
                    .unwrap_or(prev.get(x, y))
            };
            let mean = (at(x0, y) + at(x1, y) + at(x, y0) + at(x, y1) + 4.0 * prev.get(x, y)) / 8.0;
            mean.clamp(v - step / 2.0, v + step / 2.0)
        });
    }
    Ok(cur)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_gives_the_reference_distribution_and_heal_undoes_terraces() {
        // A ramp 0..63 matched onto a reference whose heights run 100..400 with most of them low.
        let mut h = Heightfield::new(64, 8, 64, 0).expect("hf");
        h.fill_with(|x, _| x as f32);
        let mut r = Heightfield::new(32, 32, 64, 0).expect("ref");
        r.fill_with(|x, y| 100.0 + 300.0 * ((x * 32 + y) as f32 / 1023.0).powi(3));
        let m = match_reference(&h, &r, MatchMode::Histogram).expect("hist");
        let s = m.stats();
        // Runs of equal input (each column of the ramp is 8 cells) take their run's middle rank,
        // so the extremes sit just inside the reference's.
        assert!(
            (s.min - 100.0).abs() < 1e-2 && s.max > 390.0 && s.max <= 400.0,
            "{s:?}"
        );
        assert!(
            m.get(32, 0) < 160.0,
            "the reference's mostly-low hypsometry: {}",
            m.get(32, 0)
        );
        assert!(
            (1..64).all(|x| m.get(x, 0) >= m.get(x - 1, 0)),
            "order kept"
        );
        let lin = match_reference(&h, &r, MatchMode::Range).expect("range");
        assert!((lin.get(32, 0) - (100.0 + 300.0 * 32.0 / 63.0)).abs() < 1e-3);
        // Heal: gentle ground (a fraction of a metre per sample) stored at 8 bits over 0..255 m —
        // 1 m terraces many samples wide, the banding heal is for — comes back closer.
        let mut truth = Heightfield::new(128, 128, 64, 0).expect("t");
        truth.fill_with(|x, y| 127.5 + 12.0 * ((x as f32 * 0.03).sin() * (y as f32 * 0.025).cos()));
        let mut stored = truth.clone();
        stored.fill_with(|x, y| truth.get(x, y).round());
        let healed = heal(&stored, 0.0, 60).expect("heal");
        let err = |f: &Heightfield| {
            let mut e = 0.0f64;
            for y in 4..124 {
                for x in 4..124 {
                    e += f64::from((f.get(x, y) - truth.get(x, y)).abs());
                }
            }
            e / (120.0 * 120.0)
        };
        assert!(
            err(&healed) < err(&stored) * 0.6,
            "{} vs {}",
            err(&healed),
            err(&stored)
        );
        assert!(
            (0..128).all(
                |y| (0..128).all(|x| (healed.get(x, y) - stored.get(x, y)).abs() <= 0.5 + 1e-4)
            ),
            "inside its bin"
        );
        assert!(heal(&stored, -1.0, 10).is_err());
        // A flat plateau matched by histogram stays flat.
        let mut plateau = h.clone();
        plateau.fill_with(|x, _| if x < 32 { 0.0 } else { x as f32 });
        let pm = match_reference(&plateau, &r, MatchMode::Histogram).expect("plateau");
        assert!(
            (0..32).all(|x| pm.get(x, 0) == pm.get(0, 7)),
            "flat stays flat"
        );
        // Resampled 8-bit data (in-between values at the terraces' edges): the step is still
        // found and heal still smooths; nodata passes through.
        let mut resampled = Heightfield::new(128, 128, 64, 0).expect("r");
        resampled.fill_with(|x, y| {
            let u = x as f32 * 0.73;
            let (a, b) = (
                stored.get(u as u32, y),
                stored.get((u as u32 + 1).min(127), y),
            );
            a + (b - a) * u.fract()
        });
        let healed2 = heal(&resampled, 0.0, 60).expect("auto step");
        assert!(
            healed2
                .to_vec()
                .iter()
                .zip(resampled.to_vec())
                .any(|(a, b)| (a - b).abs() > 0.1),
            "it smoothed"
        );
        let mut holes = stored.clone();
        holes.set(10, 10, f32::NAN);
        assert!(heal(&holes, 1.0, 5).expect("nan").get(10, 10).is_nan());
    }

    #[test]
    fn seamless_fields_continue_across_their_edges_and_keep_their_middle() {
        let mut h = Heightfield::new(64, 32, 64, 0).expect("hf");
        h.fill_with(|x, y| x as f32 * 2.0 + y as f32); // a ramp: the edges are far apart
        let s = seamless(&h, 0.5).expect("seamless");
        for y in 0..32 {
            let jump = (s.get(63, y) - s.get(0, y)).abs();
            let step = (s.get(1, y) - s.get(0, y)).abs();
            assert!(
                jump <= step + 2.5,
                "row {y}: wrap jump {jump} vs a step {step}"
            );
        }
        assert_eq!(s.get(32, 16), h.get(32, 16), "the middle is untouched");
        assert!(seamless(&h, 0.0).is_err());
    }

    #[test]
    fn sunlight_favours_slopes_facing_the_sun_and_shadow_takes_it_away() {
        // Northern hemisphere (45° N), a whole year: a ridge running east–west; its south face
        // gets more sun than flat ground, its north face less.
        let mut h = Heightfield::new(48, 48, 64, 0).expect("hf");
        h.fill_with(|_, y| 200.0 - (y as f32 - 24.0).abs() * 8.0);
        let sun = insolation(&h, [10.0, 10.0], 45.0, 0.0, 1, 365, 300.0).expect("sun");
        let (south, north) = (sun.get(24, 12), sun.get(24, 36));
        assert!(
            south > 1.05 && north < 0.95,
            "south face {south}, north face {north}"
        );
        // Flat open ground is 1 by construction.
        let mut flat = h.clone();
        flat.fill_with(|_, _| 0.0);
        let f = insolation(&flat, [10.0, 10.0], 45.0, 0.0, 1, 365, 300.0).expect("flat");
        assert!((f.get(10, 10) - 1.0).abs() < 1e-4, "{}", f.get(10, 10));
        // The map turned half round (north down): the faces swap.
        let turned = insolation(&h, [10.0, 10.0], 45.0, 180.0, 1, 365, 300.0).expect("turned");
        assert!(turned.get(24, 36) > turned.get(24, 12));
        assert!(insolation(&h, [10.0, 10.0], 95.0, 0.0, 1, 365, 300.0).is_err());
    }

    #[test]
    fn walkable_ground_and_the_boxes_that_block_the_rest() {
        // 1 m cells: a 2 m-deep pond (x 2..5, y 2..4), a 60° bank at x ≥ 8, a painted block at
        // (0, 7); shallow water (0.3 m) at x = 6 can be waded.
        let mut h = Heightfield::new(12, 8, 64, 0).expect("hf");
        h.fill_with(|x, _| {
            if x >= 8 {
                (x as f32 - 7.0) * 1.732
            } else {
                0.0
            }
        });
        let mut water = h.clone();
        water.fill_with(|x, y| match (x, y) {
            (2..=4, 2..=3) => 2.0,
            (6, _) => 0.3,
            _ => 0.0,
        });
        let mut block = h.clone();
        block.fill_with(|x, y| f32::from(u8::from((x, y) == (0, 7))));
        let (walk, blocked) =
            walkable(&h, [1.0, 1.0], 44.0, 0.5, Some(&water), None, Some(&block)).expect("walk");
        assert_eq!(walk.get(1, 1), 1.0, "dry flat ground");
        assert_eq!(walk.get(6, 1), 1.0, "wading depth");
        assert_eq!((walk.get(3, 2), blocked.get(3, 2)), (0.0, 1.0), "the pond");
        assert_eq!(
            (walk.get(10, 4), blocked.get(10, 4)),
            (0.0, 0.0),
            "too steep: the engine's own call"
        );
        assert_eq!(blocked.get(0, 7), 1.0, "painted off-limits");
        // 12 × 8 samples over 11 × 7 m: 1 m apart, the first and last on the world's edges.
        let boxes = blocked_boxes(&blocked, &h, [11.0, 7.0], 1.0).expect("boxes");
        assert_eq!(
            boxes,
            vec![
                NavBox {
                    min_m: [1.5, 1.5, -1.0],
                    max_m: [4.5, 3.5, 1.0]
                },
                NavBox {
                    min_m: [0.0, 6.5, -1.0],
                    max_m: [0.5, 7.0, 1.0]
                },
            ],
            "the pond as one box, the corner sample as another, half a spacing each side"
        );
        assert!(walkable(&h, [1.0, 1.0], 0.0, 0.5, None, None, None).is_err());
    }

    #[test]
    fn a_rule_weights_cells_by_height_and_slope_bands_with_soft_edges() {
        // A ramp rising 1 m per 1 m cell eastwards (45°) to x = 20, then flat at 20 m.
        let mut h = Heightfield::new(40, 4, 64, 0).expect("hf");
        h.fill_with(|x, _| (x as f32).min(20.0));
        let steep = Rule {
            height_m: None,
            slope_deg: Some([35.0, 90.0]),
            height_fade_m: 10.0,
            slope_fade_deg: 5.0,
        };
        let m = rule_mask(&h, [1.0, 1.0], &steep).expect("rule");
        assert_eq!(m.get(10, 1), 1.0, "45° is inside 35..90");
        assert_eq!(m.get(30, 1), 0.0, "flat is not");
        // A band from 0° covers flat ground fully (no fade below the domain).
        let gentle = Rule {
            slope_deg: Some([0.0, 30.0]),
            ..steep
        };
        assert_eq!(
            rule_mask(&h, [1.0, 1.0], &gentle)
                .expect("gentle")
                .get(30, 1),
            1.0
        );
        let low = Rule {
            height_m: Some([0.0, 10.0]),
            slope_deg: None,
            height_fade_m: 4.0,
            slope_fade_deg: 5.0,
        };
        let m = rule_mask(&h, [1.0, 1.0], &low).expect("rule");
        assert_eq!(m.get(5, 1), 1.0);
        assert!(
            (m.get(10, 1) - 0.5).abs() < 1e-6,
            "half way across the top edge"
        );
        assert_eq!(m.get(13, 1), 0.0);
        let hard = Rule {
            height_fade_m: 0.0,
            ..low
        };
        assert_eq!(
            rule_mask(&h, [1.0, 1.0], &hard).expect("hard").get(10, 1),
            0.0
        );
        assert!(
            rule_mask(
                &h,
                [1.0, 1.0],
                &Rule {
                    height_m: Some([5.0, 1.0]),
                    ..low
                }
            )
            .is_err()
        );
    }

    #[test]
    fn ground_is_wet_beside_water_and_dry_far_away_or_high_above_it() {
        // A river along x = 0 (1 m deep, surface at 1 m), flat ground east of it at 0.5 m, a
        // 4 m bank from x = 8 (1 m cells).
        let (mut h, mut water) = (
            Heightfield::new(16, 4, 16, 0).expect("hf"),
            Heightfield::new(16, 4, 16, 0).expect("hf"),
        );
        h.fill_with(|x, _| {
            if x >= 8 {
                4.0
            } else if x == 0 {
                0.0
            } else {
                0.5
            }
        });
        water.fill_with(|x, _| if x == 0 { 1.0 } else { 0.0 });
        let wet = wet_ground(&h, &water, [1.0, 1.0], 6.0, 1.0).expect("wet");
        assert_eq!(wet.get(0, 1), 1.0, "under the water");
        assert!(wet.get(1, 1) > 0.9, "the edge: {}", wet.get(1, 1));
        assert!(
            wet.get(3, 1) > 0.3 && wet.get(3, 1) < wet.get(1, 1),
            "fading: {}",
            wet.get(3, 1)
        );
        assert_eq!(wet.get(6, 1), 0.0, "beyond reach_m");
        // Ground 3 m above the water's surface stays dry even right beside it.
        h.fill_with(|x, _| if x == 0 { 0.0 } else { 4.0 });
        let high = wet_ground(&h, &water, [1.0, 1.0], 6.0, 1.0).expect("wet");
        assert_eq!(high.get(1, 1), 0.0, "3 m above the water");
        assert!(wet_ground(&h, &water, [1.0, 1.0], 0.0, 1.0).is_err());
    }

    #[test]
    fn actions_flip_turn_and_flatten_with_row_zero_south() {
        let mut h = Heightfield::new(4, 4, 4, 0).expect("hf");
        h.fill_with(|x, y| (x + 10 * y) as f32); // east grows by 1, north by 10
        let fx = terrain_action(&h, TerrainAction::FlipX, None).expect("fx");
        assert_eq!(fx.get(0, 0), 3.0);
        let fy = terrain_action(&h, TerrainAction::FlipY, None).expect("fy");
        assert_eq!(fy.get(0, 0), 30.0);
        // Left: the south-east corner (3, 0) = 3 ends up north-east (3, 3).
        let l = terrain_action(&h, TerrainAction::RotateLeft, None).expect("left");
        assert_eq!(l.get(3, 3), 3.0);
        assert_eq!(
            l.get(0, 0),
            30.0,
            "the north-west corner comes to the south-west"
        );
        // Right undoes left.
        let back = terrain_action(&l, TerrainAction::RotateRight, None).expect("right");
        assert_eq!(back.to_vec(), h.to_vec());
        let flat = terrain_action(&h, TerrainAction::Flatten, None).expect("flat");
        assert!(
            flat.to_vec().iter().all(|v| (*v - 16.5).abs() < 1e-5),
            "flatten to the mean"
        );
        assert_eq!(
            terrain_action(&h, TerrainAction::Flatten, Some(7.0))
                .expect("flat7")
                .get(2, 2),
            7.0
        );
        let wide = Heightfield::new(8, 4, 4, 0).expect("hf");
        assert!(terrain_action(&wide, TerrainAction::RotateLeft, None).is_err());
    }

    #[test]
    fn aspect_lights_the_slopes_that_face_the_sun_and_leaves_flat_ground_half() {
        // A ridge along north–south: the west face rises eastwards, the east face falls.
        let mut h = Heightfield::new(64, 64, 64, 0).expect("hf");
        h.fill_with(|x, _| 100.0 - (x as f32 - 32.0).abs() * 10.0);
        let east_sun = aspect_mask(&h, [10.0, 10.0], 90.0, 1.0).expect("aspect");
        assert!(
            east_sun.get(40, 32) > 0.9,
            "the east face faces an eastern sun: {}",
            east_sun.get(40, 32)
        );
        assert!(
            east_sun.get(24, 32) < 0.1,
            "the west face is in its shadow: {}",
            east_sun.get(24, 32)
        );
        let mut flat = Heightfield::new(16, 16, 16, 0).expect("flat");
        flat.fill_with(|_, _| 5.0);
        assert_eq!(
            aspect_mask(&flat, [10.0, 10.0], 180.0, 0.5)
                .expect("flat")
                .get(8, 8),
            0.5
        );
        assert!(aspect_mask(&h, [10.0, 10.0], 90.0, 1.5).is_err());
    }

    #[test]
    fn patterns_repeat_in_world_metres_and_refuse_a_width_past_the_period() {
        let mut h = Heightfield::new(64, 64, 64, 0).expect("hf");
        h.fill_with(|_, _| 0.0);
        let dots =
            pattern_mask(&h, [10.0, 10.0], Pattern::Dots, 160.0, 40.0, 0.0, 0.0).expect("dots");
        // Dot centres at (80, 80) + k·160 m → cells (7..8, 7..8); a corner cell is empty.
        assert_eq!(dots.get(7, 7), 1.0);
        assert_eq!(dots.get(0, 0), 0.0);
        let on: usize = (0..64)
            .flat_map(|y| (0..64).map(move |x| (x, y)))
            .filter(|&(x, y)| dots.get(x, y) > 0.5)
            .count();
        assert!(
            on > 600 && on < 1000,
            "16 dots of ~π·4² ≈ 50 cells each: {on}"
        );
        let stripes = pattern_mask(&h, [10.0, 10.0], Pattern::Stripes, 160.0, 40.0, 0.0, 0.0)
            .expect("stripes");
        assert_eq!(stripes.get(7, 3), stripes.get(7, 60), "stripes run along y");
        let checker = pattern_mask(&h, [10.0, 10.0], Pattern::Checker, 320.0, 320.0, 0.0, 0.0)
            .expect("checker");
        assert_eq!(checker.get(5, 5), 1.0);
        assert_eq!(checker.get(40, 5), 0.0);
        assert!(pattern_mask(&h, [10.0, 10.0], Pattern::Grid, 100.0, 120.0, 0.0, 0.0).is_err());
    }

    #[test]
    fn occlusion_is_zero_on_a_plain_and_high_in_a_pit_and_the_edge_fades_to_its_level() {
        let mut plain = Heightfield::new(32, 32, 32, 0).expect("plain");
        plain.fill_with(|_, _| 50.0);
        assert_eq!(
            occlusion_mask(&plain, [10.0, 10.0], 100.0)
                .expect("occ")
                .get(16, 16),
            0.0
        );
        let mut pit = Heightfield::new(32, 32, 32, 0).expect("pit");
        pit.fill_with(|x, y| {
            if (x as i32 - 16).abs() <= 2 && (y as i32 - 16).abs() <= 2 {
                0.0
            } else {
                100.0
            }
        });
        let occ = occlusion_mask(&pit, [10.0, 10.0], 100.0).expect("occ");
        assert!(
            occ.get(16, 16) > 0.6,
            "the pit floor sees little sky: {}",
            occ.get(16, 16)
        );
        assert!(occ.get(4, 4) < 0.05, "the rim is open");
        assert!(occlusion_mask(&pit, [10.0, 10.0], 5.0).is_err());
        let faded = edge_fade(&plain, [10.0, 10.0], 60.0, 0.0).expect("fade");
        assert_eq!(
            faded.get(0, 16),
            0.0 + 50.0 * {
                let t = 5.0f32 / 60.0;
                t * t * (3.0 - 2.0 * t)
            },
            "half a cell in: almost the edge level"
        );
        assert_eq!(faded.get(16, 16), 50.0, "the middle keeps its height");
        assert!(
            faded.get(3, 16) > faded.get(1, 16) && faded.get(3, 16) < 50.0,
            "a smooth ramp inside the width"
        );
        assert!(edge_fade(&plain, [10.0, 10.0], 0.0, 0.0).is_err());
    }
}

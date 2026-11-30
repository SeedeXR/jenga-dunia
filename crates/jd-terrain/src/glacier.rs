//! Glaciers: valley glaciers grown from snow above an equilibrium line, flowing by the shallow-ice
//! approximation, and the U-shaped valleys their sliding carves (Gaea's Glacier; World Creator and
//! World Machine have none that flows).
//!
//! Ice flux q = −D ∇s with D = 2A/(n+2) · (ρg)ⁿ · Hⁿ⁺² · |∇s|ⁿ⁻¹ (Glen's law, n = 3; A for temperate
//! ice 2.4 × 10⁻²⁴ Pa⁻³ s⁻¹ = 75 MPa⁻³ a⁻¹, Cuffey & Paterson 2010), thickness H changing by the
//! surface mass balance b = γ (s − ELA) (capped at `max_accumulation`) minus the flux's divergence.
//! The explicit step needs dt ≲ dx² / D, so the ice runs on a coarse copy of the terrain (at most
//! 128 cells a side and cells of at least 50 m) and its thickness and erosion are brought back to
//! the full grid; past [`MAX_STEPS`] steps the fastest flow is limited (an approximation, noted in
//! the result). Erosion is Hallet's (1979) ė = K · u for the ice's mean speed u = |q| / H (K ≈ 10⁻⁴,
//! INFERRED: the usual value in landscape models), applied for `erosion_years` of a steady glacier
//! — the many glacial cycles a U-valley takes, compressed — under the ice only and never deeper than
//! the ice is thick.

use std::sync::atomic::AtomicBool;

use jd_types::{JdError, JdResult};
use serde::{Deserialize, Serialize};

use crate::Heightfield;

/// Most flow steps a run takes; past it the fastest flow is limited so the run still ends.
pub const MAX_STEPS: u32 = 50_000;

/// Glacier settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GlacierParams {
    /// Equilibrium-line altitude, metres: snow outlasts the summer above it, ice melts below.
    /// Unset: the 70th percentile of the terrain's heights, so the top 30 % gathers ice (a
    /// starting point that fits any world's scale, INFERRED; set it for a real climate).
    #[serde(default)]
    pub ela_m: Option<f32>,
    /// Mass-balance gradient, metres of ice a year per metre above the ELA (≈ 0.007, INFERRED:
    /// mid-latitude valley glaciers run 0.005–0.01).
    #[serde(default = "d_gradient")]
    pub gradient: f32,
    /// Most ice a year can add, metres (accumulation does not grow without bound with height).
    #[serde(default = "d_max_acc")]
    pub max_accumulation_m: f32,
    /// Years of flow, (0, 20 000] (the ice approaches its steady shape in a few hundred).
    #[serde(default = "d_years")]
    pub years: f32,
    /// Years of the steady glacier's erosion applied to the bed (0 = none).
    #[serde(default = "d_erosion_years")]
    pub erosion_years: f32,
    /// Erosion per metre of sliding (Hallet's K).
    #[serde(default = "d_k")]
    pub erosion_k: f32,
}
fn d_gradient() -> f32 {
    0.007
}
fn d_max_acc() -> f32 {
    2.0
}
fn d_years() -> f32 {
    600.0
}
fn d_erosion_years() -> f32 {
    20_000.0
}
fn d_k() -> f32 {
    1.0e-4
}

impl GlacierParams {
    /// Finite ELA; non-negative rates; years in (0, 20 000].
    pub fn validate(&self) -> JdResult<()> {
        let ok = |v: f32| v.is_finite() && v >= 0.0;
        if !self.ela_m.is_none_or(f32::is_finite)
            || !ok(self.gradient)
            || !ok(self.max_accumulation_m)
            || !(self.years > 0.0 && self.years <= 20_000.0)
            || !ok(self.erosion_years)
            || !ok(self.erosion_k)
        {
            return Err(JdError::invalid(
                "glacier",
                "finite ela_m; gradient, max_accumulation_m, erosion_years, erosion_k ≥ 0; years in (0, 20 000]",
            ));
        }
        Ok(())
    }
}

/// What a glacier run returns, all on the input's grid.
#[derive(Debug, Clone)]
pub struct Glaciation {
    /// The bed after erosion.
    pub bed: Heightfield,
    /// Ice thickness over the carved bed, metres (bed + ice = the simulated ice surface).
    pub ice: Heightfield,
    /// 0..1: where ice lies (fading over its first 2 m).
    pub mask: Heightfield,
    /// The flow was limited to stay within [`MAX_STEPS`] (an approximation).
    pub limited: bool,
}

/// Grow and flow glaciers over `h` (cells `spacing_m` apart) and carve their valleys.
pub fn glaciate(
    h: &Heightfield,
    spacing_m: [f32; 2],
    p: &GlacierParams,
    cancel: Option<&AtomicBool>,
) -> JdResult<Glaciation> {
    p.validate()?;
    // The 70th percentile from at most ~1 M strided samples (a 16k² world is 268 M), selected,
    // not sorted.
    let ela = p.ela_m.unwrap_or_else(|| {
        let n = f64::from(h.width()) * f64::from(h.height());
        let stride = (n / 1e6).sqrt().ceil().max(1.0) as usize;
        let mut v: Vec<f32> = (0..h.height())
            .step_by(stride)
            .flat_map(|y| (0..h.width()).step_by(stride).map(move |x| (x, y)))
            .map(|(x, y)| h.get(x, y))
            .collect();
        let k = (v.len() - 1) * 7 / 10;
        *v.select_nth_unstable_by(k, f32::total_cmp).1
    });
    if !spacing_m.iter().all(|s| *s > 0.0 && s.is_finite()) {
        return Err(JdError::invalid(
            "spacing_m",
            "sample spacing must be positive",
        ));
    }
    h.validate_finite()?;
    // The coarse grid: at most 128 cells a side, cells of at least 50 m, whole input cells per
    // coarse cell — the last ones padded with the edge's samples so every cell is f wide.
    let (w, ht) = (h.width(), h.height());
    let f = w
        .max(ht)
        .div_ceil(128)
        .max((50.0 / spacing_m[0].min(spacing_m[1])).ceil() as u32)
        .max(1);
    let (cw, ch) = (w.div_ceil(f).max(2), ht.div_ceil(f).max(2));
    let (cwi, chi) = (cw as usize, ch as usize);
    let idx = |x: usize, y: usize| y * cwi + x;
    let mut bed = vec![0.0f64; cwi * chi];
    for cy in 0..ch {
        for cx in 0..cw {
            let mut s = 0.0f64;
            for y in cy * f..(cy + 1) * f {
                for x in cx * f..(cx + 1) * f {
                    s += f64::from(h.get(x.min(w - 1), y.min(ht - 1)));
                }
            }
            bed[idx(cx as usize, cy as usize)] = s / f64::from(f * f);
        }
    }
    let (dx, dy) = (
        f64::from(spacing_m[0] * f as f32),
        f64::from(spacing_m[1] * f as f32),
    );
    // Ice flow in years: A = 2.4e-24 Pa⁻³ s⁻¹ × 31 556 926 s a⁻¹; ρ 910 kg m⁻³, g 9.81.
    let a_yr = 2.4e-24f64 * 31_556_926.0;
    let rho_g = 910.0f64 * 9.81;
    let c = 2.0 * a_yr / 5.0 * rho_g.powi(3); // 2A/(n+2) (ρg)ⁿ, n = 3
    let years = f64::from(p.years);
    // The flow limit that keeps the run within MAX_STEPS: D ≤ 0.2 dx² / dt_min.
    let dt_min = years / f64::from(MAX_STEPS);
    let d_cap = 0.2 * dx.min(dy).powi(2) / dt_min;
    let (mut ice, mut speed) = (vec![0.0f64; cwi * chi], vec![0.0f64; cwi * chi]);
    let (mut surf, mut qx, mut qy) = (
        vec![0.0f64; cwi * chi],
        vec![0.0f64; cwi * chi],
        vec![0.0f64; cwi * chi],
    );
    let (mut t, mut limited) = (0.0f64, false);
    while t < years {
        crate::sim::check_cancel(cancel)?;
        for i in 0..cwi * chi {
            surf[i] = bed[i] + ice[i];
        }
        // The surface gradient at a cell (one-sided at the world's edge).
        let grad = |x: usize, y: usize| {
            let (x0, x1, y0, y1) = (
                x.saturating_sub(1),
                (x + 1).min(cwi - 1),
                y.saturating_sub(1),
                (y + 1).min(chi - 1),
            );
            (
                (surf[idx(x1, y)] - surf[idx(x0, y)]) / ((x1 - x0) as f64 * dx),
                (surf[idx(x, y1)] - surf[idx(x, y0)]) / ((y1 - y0) as f64 * dy),
            )
        };
        let mut dmax = 0.0f64;
        for y in 0..chi {
            for x in 0..cwi {
                let i = idx(x, y);
                // Face diffusivity: the mean thickness, the slope across the face and the mean of
                // the two cells' slopes along it.
                let mut face = |j: usize, along: f64, across: f64| {
                    let hh = (ice[i] + ice[j]) / 2.0;
                    if hh <= 0.0 {
                        return 0.0;
                    }
                    let d = (c * hh.powi(5) * (along * along + across * across)).min(d_cap);
                    if d >= d_cap {
                        limited = true;
                    }
                    dmax = dmax.max(d);
                    d
                };
                qx[i] = if x + 1 < cwi {
                    let j = idx(x + 1, y);
                    let s = (surf[j] - surf[i]) / dx;
                    let across = (grad(x, y).1 + grad(x + 1, y).1) / 2.0;
                    -face(j, s, across) * s
                } else {
                    0.0
                };
                qy[i] = if y + 1 < chi {
                    let j = idx(x, y + 1);
                    let s = (surf[j] - surf[i]) / dy;
                    let across = (grad(x, y).0 + grad(x, y + 1).0) / 2.0;
                    -face(j, s, across) * s
                } else {
                    0.0
                };
            }
        }
        // Stable explicit step (dx² / 4D with a margin), at most a year.
        let dt = if dmax > 0.0 {
            (0.2 * dx.min(dy).powi(2) / dmax).min(1.0)
        } else {
            1.0
        }
        .min(years - t);
        for y in 0..chi {
            for x in 0..cwi {
                let i = idx(x, y);
                let (east, north) = (qx[i], qy[i]);
                let west = if x > 0 { qx[idx(x - 1, y)] } else { 0.0 };
                let south = if y > 0 { qy[idx(x, y - 1)] } else { 0.0 };
                let div = (east - west) / dx + (north - south) / dy;
                let b = (f64::from(p.gradient) * (surf[i] - f64::from(ela)))
                    .min(f64::from(p.max_accumulation_m));
                ice[i] = (ice[i] + dt * (b - div)).max(0.0);
                // Mean speed: the flux through the cell over its thickness.
                speed[i] = if ice[i] > 1.0 {
                    ((east + west) / 2.0).hypot((north + south) / 2.0) / ice[i]
                } else {
                    0.0
                };
            }
        }
        t += dt;
    }
    // Back to the full grid (bilinear about the coarse cells' centres).
    let sample = |v: &[f64], x: u32, y: u32| {
        let u = ((x as f32 + 0.5) / f as f32 - 0.5).clamp(0.0, (cw - 1) as f32);
        let w2 = ((y as f32 + 0.5) / f as f32 - 0.5).clamp(0.0, (ch - 1) as f32);
        let (x0, y0) = (u.floor() as usize, w2.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(cwi - 1), (y0 + 1).min(chi - 1));
        let (fx, fy) = (f64::from(u.fract()), f64::from(w2.fract()));
        let row = |yy| v[idx(x0, yy)] + (v[idx(x1, yy)] - v[idx(x0, yy)]) * fx;
        (row(y0) + (row(y1) - row(y0)) * fy) as f32
    };
    let k = f64::from(p.erosion_k) * f64::from(p.erosion_years);
    // The cut: ė = K u over the erosion years, never deeper than the ice above it.
    let cut: Vec<f64> = speed
        .iter()
        .zip(&ice)
        .map(|(u, hh)| (k * u).min(*hh))
        .collect();
    let (mut bed_f, mut ice_f, mut mask) = (h.clone(), h.clone(), h.clone());
    bed_f.fill_with(|x, y| {
        // Only where the full-resolution ice is real (no ramp onto bare ground beyond the edge).
        let thick = sample(&ice, x, y);
        let c = if thick > 1.0 { sample(&cut, x, y) } else { 0.0 };
        h.get(x, y) - c
    });
    // Ice over the carved bed: the simulated surface kept.
    ice_f.fill_with(|x, y| {
        let thick = sample(&ice, x, y);
        if thick > 0.0 {
            thick + (h.get(x, y) - bed_f.get(x, y))
        } else {
            0.0
        }
    });
    mask.fill_with(|x, y| (ice_f.get(x, y) / 2.0).clamp(0.0, 1.0));
    Ok(Glaciation {
        bed: bed_f,
        ice: ice_f,
        mask,
        limited,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ice_grows_above_the_ela_flows_down_and_carves_its_bed() {
        // A cone 1 600 m high on a 6 km world (64², ~94 m cells), the ELA at 1 000 m.
        let mut h = Heightfield::new(64, 64, 64, 0).expect("hf");
        h.fill_with(|x, y| {
            let d = ((x as f32 - 31.5).hypot(y as f32 - 31.5)) / 32.0;
            (1600.0 * (1.0 - d)).max(0.0)
        });
        let p = GlacierParams {
            ela_m: Some(1000.0),
            gradient: 0.007,
            max_accumulation_m: 2.0,
            years: 400.0,
            erosion_years: 20_000.0,
            erosion_k: 1.0e-4,
        };
        let g = glaciate(&h, [94.0, 94.0], &p, None).expect("glacier");
        let summit = g.ice.get(31, 31);
        assert!(summit > 20.0, "ice caps the summit: {summit} m");
        // It flows: ice lies below the ELA too, but not far out on the plain.
        let below = (0..64)
            .map(|x| (x, 31))
            .filter(|&(x, y)| h.get(x, y) < 950.0 && g.ice.get(x, y) > 5.0)
            .count();
        assert!(below > 0, "ice reaches below the ELA");
        assert_eq!(g.ice.get(2, 2), 0.0, "the plain stays bare");
        // The bed is lowered under moving ice only, never deeper than the ice; bed + ice is the
        // simulated surface.
        assert!(
            (0..64).any(|x| g.bed.get(x, 31) < h.get(x, 31) - 1.0),
            "carved"
        );
        for x in 0..64 {
            let cut = h.get(x, 31) - g.bed.get(x, 31);
            assert!(
                cut >= 0.0 && (cut == 0.0 || g.ice.get(x, 31) > 1.0),
                "cut {cut} outside the ice at {x}"
            );
            assert!(
                cut <= g.ice.get(x, 31) + 1e-3,
                "no deeper than the ice at {x}"
            );
        }
        assert_eq!(g.bed.get(2, 2), h.get(2, 2));
        assert!(g.mask.get(31, 31) == 1.0 && g.mask.get(2, 2) == 0.0);
        // No snow line within reach: no ice.
        let none = glaciate(
            &h,
            [94.0, 94.0],
            &GlacierParams {
                ela_m: Some(5000.0),
                ..p.clone()
            },
            None,
        )
        .expect("none");
        assert!(none.ice.to_vec().iter().all(|v| *v == 0.0));
        assert!(
            glaciate(
                &h,
                [94.0, 94.0],
                &GlacierParams {
                    years: 0.0,
                    ..p.clone()
                },
                None
            )
            .is_err()
        );
        // A cancelled run stops; nodata is refused (fill it first).
        let stop = AtomicBool::new(true);
        assert!(glaciate(&h, [94.0, 94.0], &p, Some(&stop)).is_err());
        let mut holes = h.clone();
        holes.set(5, 5, f32::NAN);
        assert!(glaciate(&holes, [94.0, 94.0], &p, None).is_err());
    }

    #[test]
    fn with_no_ela_the_top_thirty_percent_gathers_ice() {
        // Added from a menu with no params (the desktop's Add), the node still evaluates.
        let p: GlacierParams = serde_json::from_value(serde_json::json!({})).expect("defaults");
        assert_eq!(p.ela_m, None);
        let bomber: crate::BomberParams =
            serde_json::from_value(serde_json::json!({})).expect("bomber defaults");
        assert!(bomber.count > 0 && bomber.size_m[0] < bomber.size_m[1]);
        // A ramp 0..630 m west to east: the snow line falls at the 70th percentile (~441 m), so
        // ice gathers in the east and none in the lowest columns.
        let mut h = Heightfield::new(64, 64, 64, 0).expect("hf");
        h.fill_with(|x, _| x as f32 * 10.0);
        let g = glaciate(&h, [50.0, 50.0], &GlacierParams { years: 200.0, ..p }, None)
            .expect("glacier");
        assert!(g.ice.get(60, 32) > 0.0, "ice high up");
        assert_eq!(g.ice.get(5, 32), 0.0, "none at the bottom");
    }

    #[test]
    fn a_fine_steep_world_ends_in_bounded_steps() {
        // 1 m cells on a steep 4 000 m cone (the review's stall case): the cells are coarsened to
        // ≥ 50 m and the steps capped, so it returns promptly.
        let mut h = Heightfield::new(256, 256, 256, 0).expect("hf");
        h.fill_with(|x, y| (4000.0 - ((x as f32 - 128.0).hypot(y as f32 - 128.0)) * 30.0).max(0.0));
        let p = GlacierParams {
            ela_m: Some(1000.0),
            gradient: 0.01,
            max_accumulation_m: 3.0,
            years: 600.0,
            erosion_years: 0.0,
            erosion_k: 1.0e-4,
        };
        let t = std::time::Instant::now();
        glaciate(&h, [1.0, 1.0], &p, None).expect("glacier");
        assert!(t.elapsed().as_secs() < 20, "{:?}", t.elapsed());
    }
}

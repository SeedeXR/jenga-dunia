//! Cliff meshes with overhangs. A heightfield (an engine Landscape or Terrain) cannot lean past
//! vertical, so World Machine splits a vector-displaced surface into a base heightfield plus
//! separate cliff meshes. We have no vector displacement, so the steep faces are meshed apart,
//! subdivided, and pushed out over their foot: the cap juts out and the face beneath recedes, an
//! undercut a heightfield cannot hold. The mesh meets the landscape exactly where the push fades
//! to nothing (the lip, the foot, the ends of a face); under the pushed part the base heightfield
//! drops to the face's foot, so the landscape stays inside the rock and never shows through.

use std::collections::VecDeque;

use jd_types::{JdError, JdResult};
use serde::{Deserialize, Serialize};

use crate::Heightfield;
use crate::mesh::{GridMesh, min_filter};

/// Cliff mesh settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CliffParams {
    /// Faces at least this steep become cliff meshes, degrees (0, 90).
    #[serde(default = "d_slope")]
    pub min_slope_deg: f32,
    /// How far a face's cap juts out over its foot at most, metres (never more than half the face's
    /// height); 0 meshes the faces without overhangs.
    #[serde(default = "d_overhang")]
    pub overhang_m: f32,
}

fn d_slope() -> f32 {
    60.0
}
fn d_overhang() -> f32 {
    4.0
}

impl Default for CliffParams {
    fn default() -> Self {
        Self {
            min_slope_deg: d_slope(),
            overhang_m: d_overhang(),
        }
    }
}

impl CliffParams {
    /// Refuse settings outside their ranges.
    pub fn validate(&self) -> JdResult<()> {
        if !(self.min_slope_deg > 0.0 && self.min_slope_deg < 90.0)
            || !(self.overhang_m >= 0.0 && self.overhang_m.is_finite())
        {
            return Err(JdError::invalid(
                "cliffs",
                "min_slope_deg within (0, 90), overhang_m ≥ 0",
            ));
        }
        Ok(())
    }
}

/// Cells around a vertex that set its face's local foot and top.
const REACH: u32 = 8;
/// Cells over which the push grows from a pinned sample to full (the bulge itself is 0 at the lip
/// and foot; this closes the ends of a face).
const FADE: f32 = 1.0;
/// Most cliff-mesh vertices before the subdivision coarsens (4 → 2 → 1 per cell side).
const BUDGET: usize = 2_000_000;

/// Cliff meshes and the landscape to lay them on.
pub struct Cliffs {
    /// The faces, one mesh in the terrain export's frame (x = u − extent/2 east, y = height,
    /// z = extent/2 − v south). UVs are the terrain's, so its baked albedo maps on; a tri-planar
    /// rock material suits better.
    pub mesh: GridMesh,
    /// The heightfield to export in place of the terrain: under every pushed vertex it is the
    /// face's local foot (World Machine's "Base Heightfield").
    pub base: Heightfield,
    /// Samples lowered in `base`.
    pub lowered: usize,
    /// Subdivisions per cell side.
    pub subdivide: u32,
}

/// The cliff faces of `h` (`extent_m` wide, samples laid as the engine profiles lay them: the first
/// and last on the world's edges); `None` when nothing is that steep.
pub fn cliff_mesh(
    h: &Heightfield,
    extent_m: [f64; 2],
    p: &CliffParams,
) -> JdResult<Option<Cliffs>> {
    p.validate()?;
    let (w, ht) = (h.width() as usize, h.height() as usize);
    if w < 3 || ht < 3 {
        return Ok(None);
    }
    let (ex, ey) = (extent_m[0] as f32, extent_m[1] as f32);
    let sp = [ex / (w - 1) as f32, ey / (ht - 1) as f32];
    let at = |x: usize, y: usize| h.get(x as u32, y as u32);
    // Uphill gradient per sample (central differences, one-sided on the edges).
    let grad: Vec<[f32; 2]> = (0..w * ht)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let (x0, x1, y0, y1) = (
                x.saturating_sub(1),
                (x + 1).min(w - 1),
                y.saturating_sub(1),
                (y + 1).min(ht - 1),
            );
            [
                (at(x1, y) - at(x0, y)) / ((x1 - x0) as f32 * sp[0]),
                (at(x, y1) - at(x, y0)) / ((y1 - y0) as f32 * sp[1]),
            ]
        })
        .collect();
    let tan_min = p.min_slope_deg.to_radians().tan();
    // Cells from the nearest non-cliff sample (the world's border counts as one): 0 = pinned.
    let mut dist = vec![u32::MAX; w * ht];
    let mut queue = VecDeque::new();
    for (i, g) in grad.iter().enumerate() {
        let (x, y) = (i % w, i / w);
        if x == 0 || y == 0 || x == w - 1 || y == ht - 1 || g[0].hypot(g[1]) < tan_min {
            dist[i] = 0;
            queue.push_back(i);
        }
    }
    if queue.len() == w * ht {
        return Ok(None);
    }
    while let Some(i) = queue.pop_front() {
        let (x, y) = (i % w, i / w);
        for (nx, ny) in [
            (x.wrapping_sub(1), y),
            (x + 1, y),
            (x, y.wrapping_sub(1)),
            (x, y + 1),
        ] {
            if nx < w && ny < ht && dist[ny * w + nx] == u32::MAX {
                dist[ny * w + nx] = dist[i] + 1;
                queue.push_back(ny * w + nx);
            }
        }
    }
    // The face's local foot and top, for where on it a point sits (0 foot .. 1 top).
    let lo = min_filter(h, REACH)?;
    let mut neg = h.clone();
    neg.fill_with(|x, y| -h.get(x, y));
    let hi = min_filter(&neg, REACH)?;
    // The quads with a pushed corner; a quad whose corners are all pinned is the landscape's own.
    let quads: Vec<(usize, usize)> = (0..ht - 1)
        .flat_map(|y| (0..w - 1).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)]
                .iter()
                .any(|&(a, b)| dist[b * w + a] > 0)
        })
        .collect();
    let s = [4usize, 2, 1]
        .into_iter()
        .find(|s| quads.len() * s * s <= BUDGET)
        .unwrap_or(1);
    // A field read bilinearly between samples, at fine coordinates (sample × s).
    let lerp = |f: &dyn Fn(usize) -> f32, fx: usize, fy: usize| {
        let (x0, y0) = ((fx / s).min(w - 1), (fy / s).min(ht - 1));
        let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(ht - 1));
        let (tx, ty) = (
            (fx - x0 * s) as f32 / s as f32,
            (fy - y0 * s) as f32 / s as f32,
        );
        let row = |y: usize| f(y * w + x0) * (1.0 - tx) + f(y * w + x1) * tx;
        row(y0) * (1.0 - ty) + row(y1) * ty
    };
    let lov = |i: usize| lo.get((i % w) as u32, (i / w) as u32);
    let hiv = |i: usize| -hi.get((i % w) as u32, (i / w) as u32);
    let dv = |i: usize| dist[i] as f32;
    let gx = |i: usize| grad[i][0];
    let gy = |i: usize| grad[i][1];
    // A caprock bulge: 0 at foot and top, full at 0.8 of the height, receding below it (the undercut).
    let bulge =
        |t: f32| t.clamp(0.0, 1.0).powi(4) * (1.0 - t.clamp(0.0, 1.0)) / (0.8f32.powi(4) * 0.2);
    let mut base = h.clone();
    let lowered = dist.iter().filter(|&&d| d > 0).count();
    base.fill_with(|x, y| {
        if dist[y as usize * w + x as usize] > 0 {
            lo.get(x, y)
        } else {
            h.get(x, y)
        }
    });
    let mut index = std::collections::HashMap::new();
    let mut m = GridMesh {
        height_range: [f32::MAX, f32::MIN],
        ..Default::default()
    };
    let mut vertex = |m: &mut GridMesh, fx: usize, fy: usize| -> u32 {
        *index.entry((fx, fy)).or_insert_with(|| {
            // On top of the landscape whichever diagonal it splits a cell on (the base only lowers it).
            let z = crate::roads::top_of(h, fx as f32 / s as f32, fy as f32 / s as f32);
            let d = lerp(&dv, fx, fy);
            let (foot, top) = (lerp(&lov, fx, fy), lerp(&hiv, fx, fy));
            let push = if d <= 0.0 || top <= foot {
                0.0
            } else {
                p.overhang_m.min(0.5 * (top - foot))
                    * bulge((z - foot) / (top - foot))
                    * (d / FADE).min(1.0)
            };
            let g = [lerp(&gx, fx, fy), lerp(&gy, fx, fy)];
            let gl = g[0].hypot(g[1]).max(1e-6);
            let (u, v) = (
                fx as f32 / s as f32 * sp[0] - g[0] / gl * push,
                fy as f32 / s as f32 * sp[1] - g[1] / gl * push,
            );
            // Never off the world (a face a cell from its edge would be pushed past it).
            let (u, v) = (u.clamp(0.0, ex), v.clamp(0.0, ey));
            // Pushed over a curve of the face it may overhang higher ground: never below the base there.
            let z = if push > 0.0 {
                z.max(crate::roads::top_of(&base, u / sp[0], v / sp[1]))
            } else {
                z
            };
            m.positions
                .extend_from_slice(&[u - ex / 2.0, z, ey / 2.0 - v]);
            m.uvs.extend_from_slice(&[
                fx as f32 / (s * (w - 1)) as f32,
                fy as f32 / (s * (ht - 1)) as f32,
            ]);
            m.height_range = [m.height_range[0].min(z), m.height_range[1].max(z)];
            (m.positions.len() / 3 - 1) as u32
        })
    };
    for &(x, y) in &quads {
        for j in 0..s {
            for i in 0..s {
                let (fx, fy) = (x * s + i, y * s + j);
                let (a, b, c, d) = (
                    vertex(&mut m, fx, fy),
                    vertex(&mut m, fx + 1, fy),
                    vertex(&mut m, fx, fy + 1),
                    vertex(&mut m, fx + 1, fy + 1),
                );
                // Counter-clockwise from +Y as the terrain mesh, so the faces look out of the rock.
                m.indices.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }
    }
    crate::roads::area_normals(&mut m, false); // down-facing = the undercut, by design
    Ok(Some(Cliffs {
        mesh: m,
        base,
        lowered,
        subdivide: s as u32,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_escarpment_becomes_an_overhanging_mesh_over_a_lowered_base() {
        // A 40 m escarpment facing south (high in the north) over 2 cells of 1 m: ~87°.
        let mut h = Heightfield::new(65, 65, 128, 0).expect("hf");
        h.fill_with(|_, y| {
            if y >= 33 {
                40.0
            } else if y <= 31 {
                0.0
            } else {
                20.0
            }
        });
        let c = cliff_mesh(&h, [64.0, 64.0], &CliffParams::default())
            .expect("cliffs")
            .expect("a face");
        assert_eq!(c.subdivide, 4);
        let (lo, hi) = c.mesh.bounds();
        // Rows 31–33 are steep: pinned are the foot row 30 (z = 2 in the frame) and the lip row 34
        // (z = −2). Pushed south (the downhill way, +z) by up to the 4 m overhang, never north of
        // the lip nor off the world east–west.
        assert!(hi[2] > 2.0 + 1.0 && hi[2] <= 2.0 + 4.0, "{hi:?}");
        assert!(
            lo[2] >= -2.0 - 1e-4 && lo[0] >= -32.0 && hi[0] <= 32.0,
            "{lo:?} {hi:?}"
        );
        // An undercut: some faces look down (a heightfield never does).
        assert!(
            c.mesh
                .normals
                .as_chunks::<3>()
                .0
                .iter()
                .any(|n| n[1] < -0.1)
        );
        // The foot and lip rows stay on the landscape; the pushed rows between drop to the foot.
        assert_eq!(
            (
                c.base.get(10, 30),
                c.base.get(10, 32),
                c.base.get(10, 33),
                c.base.get(10, 34)
            ),
            (0.0, 0.0, 0.0, 40.0)
        );
        assert_eq!(c.lowered, 3 * 63); // rows 31–33 inside the world's pinned border
        // Every mesh vertex at or above the base beneath it (the landscape stays inside the rock):
        // the base is 0 south of the lip row, 40 from it north.
        for v in c.mesh.positions.as_chunks::<3>().0 {
            let ground = if 32.0 - v[2] >= 34.0 { 40.0 } else { 0.0 };
            assert!(v[1] >= ground - 1e-3, "{v:?} under {ground}");
        }
        // Flat ground has no cliffs; bad settings are refused.
        let flat = Heightfield::new(65, 65, 128, 0).expect("hf");
        assert!(
            cliff_mesh(&flat, [64.0, 64.0], &CliffParams::default())
                .expect("ok")
                .is_none()
        );
        assert!(
            cliff_mesh(
                &h,
                [64.0, 64.0],
                &CliffParams {
                    min_slope_deg: 90.0,
                    overhang_m: 1.0
                }
            )
            .is_err()
        );
    }
}

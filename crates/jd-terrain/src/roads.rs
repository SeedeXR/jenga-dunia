//! Road meshes: a placed spline's road surface as a ribbon draped on the terrain, for engines that
//! want road geometry (a decal-able strip, a collision surface, a spline mesh to replace) rather
//! than only the carved corridor (World Machine's path extruder / path mesh).

use jd_types::{JdError, JdResult};

use crate::Heightfield;
use crate::mesh::GridMesh;

/// A ribbon `width_m` wide along `points` (layer metres, `[u east, v north]`), draped on `h` (the
/// final terrain, `extent_m` wide) `lift_m` above it so it never sinks into the ground it lies on.
/// Stations every sample spacing along the line, five vertices across (so it follows a crowned or
/// banked corridor); heights are read as the exported terrain mesh lays its vertices (the first
/// and last samples on the world's edges), so the ribbon sits on that mesh. Frame as every terrain
/// export: x = u − extent/2 (east), y = height, z = extent/2 − v (south). UVs: u across (0..1),
/// v along in road widths (a road texture tiles square). Heights are read as the engine profiles
/// lay their samples (Unreal at extent ÷ (size − 1), Unity at a 2ⁿ+1 size): the landscape the
/// ribbon is placed on, not the cell-centred GLB terrain mesh. Also returns how many triangles
/// fold over (a turn tighter than half the width), which the normals hide by facing them up.
pub fn road_ribbon(
    h: &Heightfield,
    extent_m: [f64; 2],
    points: &[[f32; 2]],
    width_m: f32,
    lift_m: f32,
) -> JdResult<(GridMesh, usize)> {
    if points.len() < 2 || points.iter().flatten().any(|c| !c.is_finite()) {
        return Err(JdError::invalid(
            "points",
            "a road needs two or more finite points",
        ));
    }
    if !(width_m > 0.0 && width_m.is_finite() && lift_m.is_finite()) {
        return Err(JdError::invalid(
            "width_m",
            "width must be positive and lift finite",
        ));
    }
    let (ex, ey) = (extent_m[0] as f32, extent_m[1] as f32);
    let (w, ht) = (h.width(), h.height());
    let height = |u: f32, v: f32| top_of(h, u / ex * (w - 1) as f32, v / ey * (ht - 1) as f32);
    // Stations along the polyline, about a sample apart.
    let step = (ex / (w - 1).max(1) as f32)
        .min(ey / (ht - 1).max(1) as f32)
        .max(0.01);
    let mut stations: Vec<([f32; 2], f32)> = Vec::new(); // (point, distance along)
    let mut run = 0.0f32;
    for seg in points.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let n = (len / step).ceil().max(1.0) as u32;
        for k in 0..n {
            let t = k as f32 / n as f32;
            stations.push((
                [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t],
                run + len * t,
            ));
        }
        run += len;
    }
    stations.push((points[points.len() - 1], run));
    stations.dedup_by(|a, b| (a.0[0] - b.0[0]).hypot(a.0[1] - b.0[1]) < 1e-4);
    if stations.len() < 2 {
        return Err(JdError::invalid("points", "the road has no length"));
    }
    const ACROSS: usize = 5;
    let mut m = GridMesh {
        grid: [ACROSS as u32, stations.len() as u32],
        height_range: [f32::MAX, f32::MIN],
        ..Default::default()
    };
    for (i, (p, along)) in stations.iter().enumerate() {
        // Tangent from the neighbouring stations; the left normal is it turned 90°.
        let (prev, next) = (
            stations[i.saturating_sub(1)].0,
            stations[(i + 1).min(stations.len() - 1)].0,
        );
        let (tx, ty) = (next[0] - prev[0], next[1] - prev[1]);
        let tl = tx.hypot(ty).max(1e-6);
        let (lx, ly) = (-ty / tl, tx / tl);
        for k in 0..ACROSS {
            let s = (k as f32 / (ACROSS - 1) as f32 - 0.5) * width_m;
            let (u, v) = (
                (p[0] + lx * s).clamp(0.0, ex),
                (p[1] + ly * s).clamp(0.0, ey),
            );
            let z = height(u, v) + lift_m;
            m.positions
                .extend_from_slice(&[u - ex / 2.0, z, ey / 2.0 - v]);
            m.uvs
                .extend_from_slice(&[k as f32 / (ACROSS - 1) as f32, along / width_m]);
            m.height_range = [m.height_range[0].min(z), m.height_range[1].max(z)];
        }
    }
    // Two triangles per quad, counter-clockwise seen from above (+Y).
    for i in 0..stations.len() as u32 - 1 {
        for k in 0..ACROSS as u32 - 1 {
            let (a, b) = (i * ACROSS as u32 + k, i * ACROSS as u32 + k + 1);
            let (c, d) = (a + ACROSS as u32, b + ACROSS as u32);
            m.indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    let folded = area_normals(&mut m, true);
    Ok((m, folded))
}

/// Height at fractional sample `(x, y)` (clamped to the field) as a landscape draws it: each cell
/// two triangles split on a diagonal the engine picks, so the higher of the two splits — a mesh laid
/// at it stays on top whichever the engine uses (bilinear sinks up to ~0.1 m on rough 4 m cells,
/// measured in Unity).
pub(crate) fn top_of(h: &Heightfield, x: f32, y: f32) -> f32 {
    let (a, b) = splits(h, x, y);
    a.max(b)
}

/// The heights at fractional sample `(x, y)` (clamped) on the cell's two triangulations: split
/// south-west–north-east and south-east–north-west.
pub fn splits(h: &Heightfield, x: f32, y: f32) -> (f32, f32) {
    let (w, ht) = (h.width(), h.height());
    let (x, y) = (x.clamp(0.0, (w - 1) as f32), y.clamp(0.0, (ht - 1) as f32));
    let (x0, y0) = (
        (x.floor() as u32).min(w - 1),
        (y.floor() as u32).min(ht - 1),
    );
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(ht - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let (a, b, c, d) = (h.get(x0, y0), h.get(x1, y0), h.get(x0, y1), h.get(x1, y1));
    let sw_ne = if fx >= fy {
        a + (b - a) * fx + (d - b) * fy
    } else {
        a + (c - a) * fy + (d - c) * fx
    };
    let se_nw = if fx + fy <= 1.0 {
        a + (b - a) * fx + (c - a) * fy
    } else {
        d + (c - d) * (1.0 - fx) + (b - d) * (1.0 - fy)
    };
    (sw_ne, se_nw)
}

/// Area-weighted vertex normals for `m`'s triangles (replacing any), each triangle turned to face
/// up first when `face_up` (a ribbon whose winding may face down on a sharp turn). Returns how many
/// triangles faced down.
pub(crate) fn area_normals(m: &mut GridMesh, face_up: bool) -> usize {
    let mut n = vec![[0.0f32; 3]; m.positions.len() / 3];
    let mut down = 0;
    for t in m.indices.as_chunks::<3>().0 {
        let p = |i: u32| {
            [
                m.positions[i as usize * 3],
                m.positions[i as usize * 3 + 1],
                m.positions[i as usize * 3 + 2],
            ]
        };
        let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
        let (e1, e2) = (
            [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
            [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
        );
        let mut f = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        if f[1] < 0.0 {
            down += 1;
            if face_up {
                f = f.map(|v| -v);
            }
        }
        for &i in t {
            for j in 0..3 {
                n[i as usize][j] += f[j];
            }
        }
    }
    m.normals.clear();
    for v in n {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-12);
        m.normals.extend_from_slice(&[v[0] / l, v[1] / l, v[2] / l]);
    }
    down
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_road_ribbon_lies_on_the_ground_along_its_line() {
        // A slope rising 0.1 m per metre east; a road west to east across the middle, 8 m wide.
        let mut h = Heightfield::new(101, 101, 128, 0).expect("hf");
        h.fill_with(|x, _| x as f32 * 0.1); // 1 m samples: 0.1 m per metre
        let (m, folded) = road_ribbon(&h, [100.0, 100.0], &[[10.0, 50.0], [90.0, 50.0]], 8.0, 0.05)
            .expect("road");
        assert_eq!(folded, 0);
        // A hairpin 2 m across for an 8 m road folds; it is counted, not hidden.
        let (_, hairpin) = road_ribbon(
            &h,
            [100.0, 100.0],
            &[[10.0, 50.0], [60.0, 50.0], [60.0, 52.0], [10.0, 52.0]],
            8.0,
            0.05,
        )
        .expect("hairpin");
        assert!(hairpin > 0);
        assert_eq!(m.grid[0], 5);
        assert_eq!(m.indices.len() / 3, (m.grid[1] as usize - 1) * 4 * 2);
        // Every vertex 5 cm above the ground beneath it (the ground is linear, so bilinear is exact).
        for v in m.positions.as_chunks::<3>().0 {
            let u = v[0] + 50.0;
            assert!((v[1] - (u * 0.1 + 0.05)).abs() < 1e-3, "{v:?}");
        }
        // Across: the first and last of a station are 8 m apart north–south (the road runs east).
        let (a, e) = (&m.positions[0..3], &m.positions[12..15]);
        assert!(((a[2] - e[2]).abs() - 8.0).abs() < 1e-3);
        // Normals point up and lean west (the ground rises east).
        assert!(
            m.normals
                .as_chunks::<3>()
                .0
                .iter()
                .all(|n| n[1] > 0.9 && n[0] < 0.0)
        );
        // UV v runs along in road widths: 80 m long / 8 m = 10.
        assert!((m.uvs[m.uvs.len() - 1] - 10.0).abs() < 1e-3);
        assert!(road_ribbon(&h, [100.0, 100.0], &[[10.0, 50.0]], 8.0, 0.05).is_err());
    }
}

//! Point scatter for vegetation / rocks / instances: a stratified jittered grid thinned by a
//! 0..1 density mask (`02-subsystems.md` §7). Deterministic from `seed` — the same mask and
//! settings give the same points on every machine, so instance exports are reproducible.
//!
//! ponytail: one candidate per grid cell (stratified jitter, no blue-noise relaxation) and a
//! single density mask; clustering, slope/height limits and per-species rules come with the
//! biome/material graph.

use crate::Heightfield;
use jd_types::{JdError, JdResult};
use serde::{Deserialize, Serialize};

/// Scatter settings.
#[derive(Debug, Clone, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScatterParams {
    /// Target spacing between points in metres (grid cell size); must be ≥ one sample spacing.
    pub spacing_m: f32,
    /// Random offset inside the cell, 0 (regular grid) .. 1 (anywhere in the cell).
    #[serde(default = "one")]
    pub jitter: f32,
    /// Seed for the jitter and the density test.
    #[serde(default)]
    pub seed: u64,
    /// Timeline position 0..1: the population grows over the timeline — every instance has a
    /// birth time spread across it and matures over the following half; unborn instances are
    /// not placed, young ones carry `age` < 1 (writers scale by it). Omit for the full-grown population.
    #[serde(default)]
    pub time: Option<f32>,
    /// Only where the ground's slope lies in `[from, to]` degrees (needs the height layer): trees
    /// off cliffs, boulders on them.
    #[serde(default)]
    pub slope_deg: Option<[f32; 2]>,
    /// 0..1: tilt each instance towards the ground's normal (0 = upright trees, 1 = rocks lying on
    /// the slope; needs the height layer).
    #[serde(default)]
    pub align: f32,
}
fn one() -> f32 {
    1.0
}

/// A scattered instance in world metres (`u` east, `v` north from the south edge, `z` height).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ScatterPoint {
    /// Easting from the west edge, metres.
    pub u: f32,
    /// Northing from the south edge, metres.
    pub v: f32,
    /// Terrain height at the point (0 when no height layer is given).
    pub z: f32,
    /// Deterministic 0..1 value per point for the caller's own variation (scale, rotation).
    pub r: f32,
    /// Growth 0..1 at the scatter's `time` (1 = mature; always 1 without a timeline). Writers scale by it.
    #[serde(default = "one")]
    pub age: f32,
    /// The instance's up axis `[east, north, up]`, unit length: straight up unless the scatter's
    /// `align` tilts it towards the ground's normal.
    #[serde(default = "up")]
    pub n: [f32; 3],
}
fn up() -> [f32; 3] {
    [0.0, 0.0, 1.0]
}
/// cos 0.1°: an up axis whose vertical component is below this counts as tilted.
pub const TILTED_UP: f32 = 0.999_998_5;

impl ScatterPoint {
    /// Tilted off the vertical by more than 0.1° (the threshold every writer and importer uses).
    pub fn tilted(&self) -> bool {
        self.n[2] < TILTED_UP
    }
}

/// splitmix64 — small, fast, deterministic.
pub fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}
/// A hash as a 0..1 value (its top 24 bits).
pub fn unit(h: u64) -> f32 {
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// Bilinear sample of a field at world metres (`u` east, `v` north; row 0 = south), clamped.
pub fn sample(f: &Heightfield, extent_m: [f64; 2], u: f32, v: f32) -> f32 {
    let (w, h) = (f.width() as f32, f.height() as f32);
    let x = (u as f64 / extent_m[0] * w as f64) as f32 - 0.5;
    let y = (v as f64 / extent_m[1] * h as f64) as f32 - 0.5;
    let x0 = x.floor().clamp(0.0, w - 1.0);
    let y0 = y.floor().clamp(0.0, h - 1.0);
    let x1 = (x0 + 1.0).min(w - 1.0);
    let y1 = (y0 + 1.0).min(h - 1.0);
    let (tx, ty) = ((x - x0).clamp(0.0, 1.0), (y - y0).clamp(0.0, 1.0));
    let g = |xx: f32, yy: f32| f.get(xx as u32, yy as u32);
    let a = g(x0, y0) + (g(x1, y0) - g(x0, y0)) * tx;
    let b = g(x0, y1) + (g(x1, y1) - g(x0, y1)) * tx;
    a + (b - a) * ty
}

/// Scatter points over the world: one jittered candidate per `spacing_m` cell, kept with
/// probability equal to the mask value (0..1) sampled at the candidate.
pub fn scatter_points(
    mask: &Heightfield,
    height: Option<&Heightfield>,
    extent_m: [f64; 2],
    p: &ScatterParams,
) -> JdResult<Vec<ScatterPoint>> {
    if !(extent_m[0] > 0.0 && extent_m[1] > 0.0) {
        return Err(JdError::invalid("extent_m", "must be positive"));
    }
    let cell = (extent_m[0] / mask.width() as f64).min(extent_m[1] / mask.height() as f64) as f32;
    if !(p.spacing_m.is_finite() && p.spacing_m >= cell) {
        return Err(JdError::invalid(
            "spacing_m",
            format!("must be finite and ≥ the sample spacing ({cell} m)"),
        ));
    }
    if !(0.0..=1.0).contains(&p.jitter) {
        return Err(JdError::invalid("jitter", "must be within 0..=1"));
    }
    if let Some(t) = p.time
        && !(0.0..=1.0).contains(&t)
    {
        return Err(JdError::invalid("time", "must be within 0..=1"));
    }
    if let Some(h) = height
        && (h.width(), h.height()) != (mask.width(), mask.height())
    {
        return Err(JdError::invalid("height", "height and mask sizes differ"));
    }
    if let Some([a, b]) = p.slope_deg {
        if !(a.is_finite() && b.is_finite() && a <= b) {
            return Err(JdError::invalid(
                "slope_deg",
                "a band is [from, to] with from ≤ to",
            ));
        }
        if height.is_none() {
            return Err(JdError::invalid("slope_deg", "needs the height layer"));
        }
    }
    if !(0.0..=1.0).contains(&p.align) {
        return Err(JdError::invalid("align", "must be within 0..=1"));
    }
    if p.align > 0.0 && height.is_none() {
        return Err(JdError::invalid("align", "needs the height layer"));
    }
    let nx = (extent_m[0] / p.spacing_m as f64).ceil() as u64;
    let ny = (extent_m[1] / p.spacing_m as f64).ceil() as u64;
    if nx * ny > 50_000_000 {
        return Err(JdError::invalid(
            "spacing_m",
            "would place more than 50 M candidates; use a larger spacing",
        ));
    }
    let mut out = Vec::new();
    for j in 0..ny {
        for i in 0..nx {
            let h = mix(p.seed ^ mix(i ^ (j << 32)));
            let (ju, jv, keep, r) = (
                unit(h),
                unit(mix(h ^ 1)),
                unit(mix(h ^ 2)),
                unit(mix(h ^ 3)),
            );
            let u = ((i as f32 + 0.5 + (ju - 0.5) * p.jitter) * p.spacing_m)
                .min(extent_m[0] as f32 - 1e-3);
            let v = ((j as f32 + 0.5 + (jv - 0.5) * p.jitter) * p.spacing_m)
                .min(extent_m[1] as f32 - 1e-3);
            if u < 0.0 || v < 0.0 {
                continue;
            }
            let density = sample(mask, extent_m, u, v).clamp(0.0, 1.0);
            if keep < density {
                // Born at `birth` along the timeline, mature half a timeline later.
                let age = match p.time {
                    Some(t) => ((t - unit(mix(h ^ 4))) / 0.5).clamp(0.0, 1.0),
                    None => 1.0,
                };
                if age <= 0.0 {
                    continue;
                }
                let z = height.map_or(0.0, |hf| sample(hf, extent_m, u, v));
                let mut normal = up();
                if let Some(hf) = height.filter(|_| p.slope_deg.is_some() || p.align > 0.0) {
                    // Central differences one cell apart, held inside the world at its edges.
                    let at = |du: f32, dv: f32| {
                        let (a, b) = (
                            (u + du).clamp(0.0, extent_m[0] as f32),
                            (v + dv).clamp(0.0, extent_m[1] as f32),
                        );
                        (sample(hf, extent_m, a, b), a, b)
                    };
                    let ((e, ea, _), (w, wa, _)) = (at(cell, 0.0), at(-cell, 0.0));
                    let ((n, _, nb), (s, _, sb)) = (at(0.0, cell), at(0.0, -cell));
                    let (gx, gy) = ((e - w) / (ea - wa).max(1e-6), (n - s) / (nb - sb).max(1e-6));
                    if let Some([lo, hi]) = p.slope_deg
                        && !(lo..=hi).contains(&gx.hypot(gy).atan().to_degrees())
                    {
                        continue;
                    }
                    if p.align > 0.0 {
                        // The ground's normal (−gx, −gy, 1), blended from straight up by `align`.
                        let len = (gx * gx + gy * gy + 1.0).sqrt();
                        let t = [
                            -gx / len * p.align,
                            -gy / len * p.align,
                            1.0 + (1.0 / len - 1.0) * p.align,
                        ];
                        let l = (t[0] * t[0] + t[1] * t[1] + t[2] * t[2]).sqrt();
                        normal = t.map(|c| c / l);
                    }
                }
                out.push(ScatterPoint {
                    u,
                    v,
                    z,
                    r,
                    age,
                    n: normal,
                });
            }
        }
    }
    Ok(out)
}

/// Write instances in an engine's own conventions. Unreal: a DataTable-style CSV in centimetres
/// (`Name,X,Y,Z,Yaw,Scale`; X east, Y south — image row 0 is north for the Landscape importer —
/// Z up, absolute like the exported heightmap). Unity: JSON in metres in the Terrain's local
/// frame (x east, y up, z north, plus `nx`/`nz` normalised 0..1 for `TreeInstance.position`).
/// `yaw_deg` = r × 360 and `scale` = 0.8 + 0.4 r give each instance its deterministic variation.
pub fn write_points_engine(
    path: &std::path::Path,
    points: &[ScatterPoint],
    extent_m: [f64; 2],
    engine: crate::EngineProfile,
) -> JdResult<u64> {
    let bytes = match engine {
        crate::EngineProfile::Unreal => {
            // Tilted instances carry their up axis in Unreal's frame (X east, Y south, Z up).
            let tilt = points.iter().any(ScatterPoint::tilted);
            let mut s = String::from(if tilt {
                "Name,X,Y,Z,Yaw,Scale,NX,NY,NZ\n"
            } else {
                "Name,X,Y,Z,Yaw,Scale\n"
            });
            for (i, p) in points.iter().enumerate() {
                let y_cm = (extent_m[1] as f32 - p.v) * 100.0;
                s.push_str(&format!(
                    "inst_{i},{:.1},{:.1},{:.1},{:.2},{:.3}",
                    p.u * 100.0,
                    y_cm,
                    p.z * 100.0,
                    p.r * 360.0,
                    (0.8 + 0.4 * p.r) * p.age
                ));
                if tilt {
                    s.push_str(&format!(",{:.4},{:.4},{:.4}", p.n[0], -p.n[1], p.n[2]));
                }
                s.push('\n');
            }
            s.into_bytes()
        }
        crate::EngineProfile::Unity => {
            let instances: Vec<serde_json::Value> = points
                .iter()
                .map(|p| {
                    serde_json::json!({
                        "x": p.u, "y": p.z, "z": p.v,
                        "nx": p.u / extent_m[0] as f32, "nz": p.v / extent_m[1] as f32,
                        "yaw_deg": p.r * 360.0, "scale": (0.8 + 0.4 * p.r) * p.age, "age": p.age,
                        // Unity's terrain trees stand upright; the tilt is listed for other uses.
                        "up": [p.n[0], p.n[2], p.n[1]],
                    })
                })
                .collect();
            serde_json::to_vec(&serde_json::json!({
                "engine": "unity", "units": "m", "frame": "Terrain local: x east, y up, z north; nx/nz = position / extent for TreeInstance",
                "extent_m": extent_m, "count": points.len(), "instances": instances,
            }))?
        }
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, &bytes)?;
    Ok(bytes.len() as u64)
}

/// Drop every point within `radius_m` of any of `others` — ecosystem layers that exclude each
/// other (trees keep clear of the rocks placed before them). Hash grid of `radius_m` cells, so a
/// point checks nine buckets. Returns the survivors in their original order.
pub fn exclude_near(
    points: Vec<ScatterPoint>,
    others: &[[f32; 2]],
    radius_m: f32,
) -> JdResult<Vec<ScatterPoint>> {
    if !(radius_m > 0.0 && radius_m.is_finite()) {
        return Err(JdError::invalid("radius_m", "must be positive"));
    }
    if others.is_empty() {
        return Ok(points);
    }
    let cell = |x: f32| (x / radius_m).floor() as i64;
    let mut grid: std::collections::HashMap<(i64, i64), Vec<[f32; 2]>> =
        std::collections::HashMap::new();
    for q in others {
        grid.entry((cell(q[0]), cell(q[1]))).or_default().push(*q);
    }
    let r2 = radius_m * radius_m;
    Ok(points
        .into_iter()
        .filter(|p| {
            let (cx, cy) = (cell(p.u), cell(p.v));
            !(-1..=1).any(|dx| {
                (-1..=1).any(|dy| {
                    grid.get(&(cx + dx, cy + dy)).is_some_and(|b| {
                        b.iter()
                            .any(|q| (q[0] - p.u).powi(2) + (q[1] - p.v).powi(2) < r2)
                    })
                })
            })
        })
        .collect())
}

/// Read the `u,v` columns of a scatter CSV (`u,v,z,r` header) back as positions.
pub fn read_points_csv(path: &std::path::Path) -> JdResult<Vec<[f32; 2]>> {
    parse_points_csv(&std::fs::read_to_string(path)?)
        .map_err(|e| e.detail("path", path.display().to_string()))
}

/// Parse the `u,v` columns of scatter CSV text (`u,v,z,r` header).
pub fn parse_points_csv(text: &str) -> JdResult<Vec<[f32; 2]>> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate().skip(1) {
        let mut cols = line.split(',');
        let (u, v) = (
            cols.next().and_then(|c| c.trim().parse::<f32>().ok()),
            cols.next().and_then(|c| c.trim().parse::<f32>().ok()),
        );
        match (u, v) {
            (Some(u), Some(v)) if u.is_finite() && v.is_finite() => out.push([u, v]),
            _ => {
                return Err(JdError::new(
                    jd_types::ErrorCode::E_FORMAT_CORRUPT,
                    format!("line {} is not `u,v,…`", n + 1),
                ));
            }
        }
    }
    Ok(out)
}

/// Write points as CSV (`u,v,z,r` header), JSON (array of objects) or GLB (one proxy mesh
/// instanced with `EXT_mesh_gpu_instancing`), by extension. `extent_m` places GLB instances in
/// the terrain mesh frame (+X east, +Y up, +Z south, world-centred).
/// [`write_points_with`] using the 1 m cone proxy for `.glb`.
pub fn write_points(
    path: &std::path::Path,
    points: &[ScatterPoint],
    extent_m: [f64; 2],
) -> JdResult<u64> {
    write_points_with(path, points, extent_m, None)
}

/// Write scatter points as `.csv`, `.json` or `.glb`; a `.glb` instances `proxy` (a generated
/// rock, any mesh) or, without one, the 1 m cone.
pub fn write_points_with(
    path: &std::path::Path,
    points: &[ScatterPoint],
    extent_m: [f64; 2],
    proxy: Option<&crate::mesh::GridMesh>,
) -> JdResult<u64> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    let bytes = match ext.as_deref() {
        Some("csv") => {
            // Tilted instances (`align`) add their up axis: east, north, up.
            let tilt = points.iter().any(ScatterPoint::tilted);
            let mut s = String::from(if tilt {
                "u,v,z,r,age,nx,ny,nz\n"
            } else {
                "u,v,z,r,age\n"
            });
            for p in points {
                s.push_str(&format!("{},{},{},{},{}", p.u, p.v, p.z, p.r, p.age));
                if tilt {
                    s.push_str(&format!(",{},{},{}", p.n[0], p.n[1], p.n[2]));
                }
                s.push('\n');
            }
            s.into_bytes()
        }
        Some("json") => serde_json::to_vec(points)?,
        Some("glb") => return write_instances_glb(path, points, extent_m, proxy),
        _ => {
            return Err(JdError::new(
                jd_types::ErrorCode::E_FORMAT_UNSUPPORTED,
                "unsupported scatter format",
            )
            .next("Use .csv, .json or .glb."));
        }
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, &bytes)?;
    Ok(bytes.len() as u64)
}

/// Hamilton product of quaternions `[x, y, z, w]`.
fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

/// GLB with one 1 m proxy pyramid and an `EXT_mesh_gpu_instancing` node: per instance a
/// translation in the terrain mesh frame, a yaw from `r` and a 0.75..1.25 uniform scale.
/// Engines swap the proxy for the real asset and keep the transforms.
fn write_instances_glb(
    path: &std::path::Path,
    points: &[ScatterPoint],
    extent_m: [f64; 2],
    proxy: Option<&crate::mesh::GridMesh>,
) -> JdResult<u64> {
    if points.is_empty() {
        return Err(JdError::invalid("mask", "no points to export"));
    }
    let f32s = |bin: &mut Vec<u8>, vals: &[f32]| {
        for v in vals {
            bin.extend_from_slice(&v.to_le_bytes());
        }
    };
    let mut bin = Vec::with_capacity(points.len() * 40 + 128);
    // The instanced mesh: a rock (or any mesh) when given, else the 1 m cone proxy — apex up,
    // 0.6 m square base; 4 sides + 2 base triangles, counter-clockwise outside.
    let cone_verts: [f32; 15] = [
        0.0, 1.0, 0.0, -0.3, 0.0, 0.3, 0.3, 0.0, 0.3, 0.3, 0.0, -0.3, -0.3, 0.0, -0.3,
    ];
    let cone_idx: [u32; 18] = [0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 1, 1, 4, 3, 1, 3, 2];
    let (verts, nrms, idx): (&[f32], Option<&[f32]>, &[u32]) = match proxy {
        Some(m) => (&m.positions, Some(&m.normals), &m.indices),
        None => (&cone_verts, None, &cone_idx),
    };
    f32s(&mut bin, verts);
    let nrm_off = bin.len();
    if let Some(n) = nrms {
        f32s(&mut bin, n);
    }
    let idx_off = bin.len();
    for i in idx {
        bin.extend_from_slice(&i.to_le_bytes());
    }
    let (mut vmin, mut vmax) = ([f32::MAX; 3], [f32::MIN; 3]);
    for v in verts.as_chunks::<3>().0 {
        for k in 0..3 {
            vmin[k] = vmin[k].min(v[k]);
            vmax[k] = vmax[k].max(v[k]);
        }
    }
    let n_verts = verts.len() / 3;
    let tr_off = bin.len();
    let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in points {
        let t = [
            (p.u as f64 - extent_m[0] / 2.0) as f32,
            p.z,
            (extent_m[1] / 2.0 - p.v as f64) as f32,
        ];
        for k in 0..3 {
            min[k] = min[k].min(t[k]);
            max[k] = max[k].max(t[k]);
        }
        f32s(&mut bin, &t);
    }
    let rot_off = bin.len();
    for p in points {
        // Yaw 2π·r about +Y, then the tilt that takes +Y onto the instance's up axis (in the
        // mesh frame: x east, y up, z south): q = q_tilt · q_yaw.
        let half = std::f32::consts::PI * p.r;
        let yaw = [0.0, half.sin(), 0.0, half.cos()];
        let n = [p.n[0], p.n[2], -p.n[1]];
        let tilt = {
            // Axis +Y × n = (n.z, 0, −n.x), angle acos(n.y).
            let s = (n[2] * n[2] + n[0] * n[0]).sqrt();
            let th = n[1].clamp(-1.0, 1.0).acos() / 2.0;
            if s < 1e-6 {
                [0.0, 0.0, 0.0, 1.0]
            } else {
                [n[2] / s * th.sin(), 0.0, -n[0] / s * th.sin(), th.cos()]
            }
        };
        f32s(&mut bin, &quat_mul(tilt, yaw));
    }
    let sc_off = bin.len();
    for p in points {
        let s = (0.75 + 0.5 * (p.r * 7.31).fract()) * p.age; // young instances are small
        f32s(&mut bin, &[s, s, s]);
    }
    let n = points.len();
    // Buffer views and accessors: the NORMAL pair exists only when the proxy brings normals
    // (an empty view or a zero-count accessor is invalid glTF).
    let mut views = vec![
        serde_json::json!({ "buffer": 0, "byteOffset": 0, "byteLength": nrm_off, "target": 34962 }),
    ];
    let mut accessors = vec![
        serde_json::json!({ "bufferView": 0, "componentType": 5126, "count": n_verts, "type": "VEC3", "min": vmin, "max": vmax }),
    ];
    let mut attributes = serde_json::json!({ "POSITION": 0 });
    if nrms.is_some() {
        views.push(serde_json::json!({ "buffer": 0, "byteOffset": nrm_off, "byteLength": idx_off - nrm_off, "target": 34962 }));
        accessors.push(serde_json::json!({ "bufferView": 1, "componentType": 5126, "count": n_verts, "type": "VEC3" }));
        attributes["NORMAL"] = serde_json::json!(1);
    }
    let base = views.len();
    views.push(serde_json::json!({ "buffer": 0, "byteOffset": idx_off, "byteLength": tr_off - idx_off, "target": 34963 }));
    views.push(
        serde_json::json!({ "buffer": 0, "byteOffset": tr_off, "byteLength": rot_off - tr_off }),
    );
    views.push(
        serde_json::json!({ "buffer": 0, "byteOffset": rot_off, "byteLength": sc_off - rot_off }),
    );
    views.push(
        serde_json::json!({ "buffer": 0, "byteOffset": sc_off, "byteLength": bin.len() - sc_off }),
    );
    accessors.push(serde_json::json!({ "bufferView": base, "componentType": 5125, "count": idx.len(), "type": "SCALAR" }));
    accessors.push(serde_json::json!({ "bufferView": base + 1, "componentType": 5126, "count": n, "type": "VEC3", "min": min, "max": max }));
    accessors.push(serde_json::json!({ "bufferView": base + 2, "componentType": 5126, "count": n, "type": "VEC4" }));
    accessors.push(serde_json::json!({ "bufferView": base + 3, "componentType": 5126, "count": n, "type": "VEC3" }));
    let (idx_acc, tr_acc, rot_acc, sc_acc) = (base, base + 1, base + 2, base + 3);
    let json = serde_json::json!({
        "asset": { "version": "2.0", "generator": format!("jenga-dunia {}", env!("CARGO_PKG_VERSION")) },
        "extensionsUsed": ["EXT_mesh_gpu_instancing"],
        "extensionsRequired": ["EXT_mesh_gpu_instancing"],
        "buffers": [{ "byteLength": bin.len() }],
        "bufferViews": views,
        "accessors": accessors,
        "materials": [{ "name": "proxy", "pbrMetallicRoughness": { "baseColorFactor": if proxy.is_some() { [0.45, 0.42, 0.38, 1.0] } else { [0.2, 0.5, 0.2, 1.0] }, "metallicFactor": 0.0, "roughnessFactor": 0.9 } }],
        "meshes": [{ "name": if proxy.is_some() { "rock" } else { "proxy" }, "primitives": [{ "attributes": attributes, "indices": idx_acc, "material": 0, "mode": 4 }] }],
        "nodes": [{ "mesh": 0, "name": "instances", "extensions": { "EXT_mesh_gpu_instancing": { "attributes": { "TRANSLATION": tr_acc, "ROTATION": rot_acc, "SCALE": sc_acc } } } }],
        "scenes": [{ "nodes": [0] }],
        "scene": 0
    });
    crate::mesh::write_glb(path, &json, &bin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_population_grows_over_the_timeline() {
        let mut mask = Heightfield::new(32, 32, 64, 0).expect("mask");
        mask.fill_with(|_, _| 1.0);
        let at = |time: Option<f32>| {
            scatter_points(
                &mask,
                None,
                [320.0, 320.0],
                &ScatterParams {
                    spacing_m: 20.0,
                    jitter: 1.0,
                    seed: 3,
                    time,
                    slope_deg: None,
                    align: 0.0,
                },
            )
            .expect("scatter")
        };
        let (full, t0, t_half, t1) = (at(None), at(Some(0.0)), at(Some(0.5)), at(Some(1.0)));
        assert_eq!(full.len(), 256);
        assert!(full.iter().all(|p| p.age == 1.0));
        assert!(t0.len() < 4, "almost nobody is born at t = 0: {}", t0.len());
        assert!(
            t_half.len() > t0.len() && t_half.len() < t1.len(),
            "{} {} {}",
            t0.len(),
            t_half.len(),
            t1.len()
        );
        assert_eq!(t1.len(), full.len(), "everyone is born by t = 1");
        assert!(
            t1.iter().any(|p| p.age < 1.0) && t1.iter().any(|p| p.age == 1.0),
            "young and mature at t = 1"
        );
        assert!(t1.iter().all(|p| p.age > 0.0 && p.age <= 1.0));
        // Same positions as the full population, just filtered: growth never moves an instance.
        assert!(
            t1.iter()
                .zip(&full)
                .all(|(a, b)| (a.u, a.v, a.r) == (b.u, b.v, b.r))
        );
        assert!(
            scatter_points(
                &mask,
                None,
                [320.0, 320.0],
                &ScatterParams {
                    spacing_m: 20.0,
                    jitter: 1.0,
                    seed: 3,
                    time: Some(1.5),
                    slope_deg: None,
                    align: 0.0,
                }
            )
            .is_err()
        );
    }

    #[test]
    fn engine_formats_follow_the_profiles_conventions() {
        let pts = [ScatterPoint {
            u: 10.0,
            v: 30.0,
            z: 5.0,
            r: 0.25,
            age: 1.0,
            n: [0.0, 0.0, 1.0],
        }];
        let dir = tempfile::tempdir().expect("tmp");
        let ue = dir.path().join("ue.csv");
        write_points_engine(&ue, &pts, [100.0, 100.0], crate::EngineProfile::Unreal).expect("ue");
        let csv = std::fs::read_to_string(&ue).expect("read");
        // X east in cm; Y = (extent − v) in cm because Landscape row 0 is north; Z in cm; yaw 90°; scale 0.9.
        assert_eq!(
            csv,
            "Name,X,Y,Z,Yaw,Scale\ninst_0,1000.0,7000.0,500.0,90.00,0.900\n"
        );
        let un = dir.path().join("unity.json");
        write_points_engine(&un, &pts, [100.0, 100.0], crate::EngineProfile::Unity).expect("unity");
        let v: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&un).expect("read")).expect("json");
        assert_eq!(v["count"], 1);
        let i = &v["instances"][0];
        assert_eq!(
            (i["x"].as_f64(), i["y"].as_f64(), i["z"].as_f64()),
            (Some(10.0), Some(5.0), Some(30.0))
        );
        assert!(
            (i["nx"].as_f64().expect("nx") - 0.1).abs() < 1e-6
                && (i["nz"].as_f64().expect("nz") - 0.3).abs() < 1e-6
        );
    }

    #[test]
    fn exclusion_matches_brute_force_and_csv_round_trips() {
        let pt = |u: f32, v: f32| ScatterPoint {
            u,
            v,
            z: 0.0,
            r: 0.5,
            age: 1.0,
            n: [0.0, 0.0, 1.0],
        };
        let mut h = 7u64;
        let mut rnd = || {
            h = mix(h);
            unit(h) * 1000.0
        };
        let points: Vec<ScatterPoint> = (0..2000).map(|_| pt(rnd(), rnd())).collect();
        let others: Vec<[f32; 2]> = (0..300).map(|_| [rnd(), rnd()]).collect();
        let kept = exclude_near(points.clone(), &others, 25.0).expect("exclude");
        let brute: Vec<ScatterPoint> = points
            .iter()
            .copied()
            .filter(|p| {
                others
                    .iter()
                    .all(|q| (q[0] - p.u).powi(2) + (q[1] - p.v).powi(2) >= 625.0)
            })
            .collect();
        assert_eq!(kept, brute);
        assert!(
            kept.len() < points.len() && !kept.is_empty(),
            "{} of {}",
            kept.len(),
            points.len()
        );
        assert_eq!(
            exclude_near(points.clone(), &[], 25.0).expect("none").len(),
            points.len()
        );
        assert!(exclude_near(points.clone(), &others, 0.0).is_err());
        let dir = tempfile::tempdir().expect("tmp");
        let csv = dir.path().join("o.csv");
        let as_points: Vec<ScatterPoint> = others.iter().map(|q| pt(q[0], q[1])).collect();
        write_points_with(&csv, &as_points, [1000.0, 1000.0], None).expect("csv");
        assert_eq!(read_points_csv(&csv).expect("read"), others);
        std::fs::write(&csv, "u,v,z,r\n1,x,0,0\n").expect("write");
        assert!(read_points_csv(&csv).is_err());
    }

    #[test]
    fn align_tilts_instances_to_the_ground_and_the_glb_rotation_carries_it() {
        // A 45° ramp rising east (10 m per 10 m cell): the ground's normal is (−1, 0, 1)/√2.
        let mut full = Heightfield::new(64, 64, 64, 0).expect("hf");
        full.fill_with(|_, _| 1.0);
        let mut h = full.clone();
        h.fill_with(|x, _| 10.0 * x as f32);
        let p = |align| ScatterParams {
            spacing_m: 40.0,
            jitter: 0.0,
            seed: 1,
            time: None,
            slope_deg: None,
            align,
        };
        let flat = scatter_points(&full, Some(&h), [640.0, 640.0], &p(0.0)).expect("upright");
        assert!(flat.iter().all(|q| !q.tilted()));
        let lying = scatter_points(&full, Some(&h), [640.0, 640.0], &p(1.0)).expect("lying");
        let q = lying[5];
        let s = std::f32::consts::FRAC_1_SQRT_2;
        assert!(
            (q.n[0] + s).abs() < 1e-3 && q.n[1].abs() < 1e-3 && (q.n[2] - s).abs() < 1e-3,
            "{:?}",
            q.n
        );
        let half = scatter_points(&full, Some(&h), [640.0, 640.0], &p(0.5)).expect("half")[5];
        assert!(
            half.n[0] < 0.0 && half.n[0] > q.n[0],
            "half the tilt: {:?}",
            half.n
        );
        // The GLB instance rotation takes the proxy's +Y onto the up axis (mesh frame: x east,
        // y up, z south).
        let half_yaw = std::f32::consts::PI * q.r;
        let tilt_then_yaw = {
            let n = [q.n[0], q.n[2], -q.n[1]];
            let s = (n[2] * n[2] + n[0] * n[0]).sqrt();
            let th = n[1].acos() / 2.0;
            quat_mul(
                [n[2] / s * th.sin(), 0.0, -n[0] / s * th.sin(), th.cos()],
                [0.0, half_yaw.sin(), 0.0, half_yaw.cos()],
            )
        };
        let rotate = |q: [f32; 4], v: [f32; 3]| {
            let p = quat_mul(
                quat_mul(q, [v[0], v[1], v[2], 0.0]),
                [-q[0], -q[1], -q[2], q[3]],
            );
            [p[0], p[1], p[2]]
        };
        let up = rotate(tilt_then_yaw, [0.0, 1.0, 0.0]);
        assert!(
            (up[0] + s).abs() < 1e-3 && (up[1] - s).abs() < 1e-3 && up[2].abs() < 1e-3,
            "{up:?}"
        );
        assert!(
            scatter_points(&full, None, [640.0, 640.0], &p(1.0)).is_err(),
            "needs the height"
        );
        // Unreal gets the up axis as NX, NY (south), NZ columns.
        let dir = tempfile::tempdir().expect("tmp");
        let csv = dir.path().join("t.csv");
        write_points_engine(&csv, &lying, [640.0, 640.0], crate::EngineProfile::Unreal)
            .expect("csv");
        let text = std::fs::read_to_string(&csv).expect("read");
        assert!(
            text.starts_with("Name,X,Y,Z,Yaw,Scale,NX,NY,NZ\n"),
            "{}",
            &text[..60]
        );
        // So does the plain CSV.
        let plain = dir.path().join("p.csv");
        write_points_with(&plain, &lying, [640.0, 640.0], None).expect("csv");
        assert!(
            std::fs::read_to_string(&plain)
                .expect("read")
                .starts_with("u,v,z,r,age,nx,ny,nz\n")
        );
    }

    #[test]
    fn a_slope_band_keeps_points_on_the_slopes_it_names() {
        // 10 m cells: a 45° ramp over the west half (10 m up per cell), flat to the east.
        let mut full = Heightfield::new(64, 64, 64, 0).expect("hf");
        full.fill_with(|_, _| 1.0);
        let mut h = full.clone();
        h.fill_with(|x, _| 10.0 * (x.min(32) as f32));
        let p = |slope_deg| ScatterParams {
            spacing_m: 20.0,
            jitter: 0.0,
            seed: 1,
            time: None,
            slope_deg,
            align: 0.0,
        };
        let steep =
            scatter_points(&full, Some(&h), [640.0, 640.0], &p(Some([30.0, 60.0]))).expect("steep");
        let flat =
            scatter_points(&full, Some(&h), [640.0, 640.0], &p(Some([0.0, 10.0]))).expect("flat");
        assert!(
            !steep.is_empty() && steep.iter().all(|q| q.u < 330.0),
            "ramp only"
        );
        assert!(
            !flat.is_empty() && flat.iter().all(|q| q.u > 310.0),
            "flat only"
        );
        assert!(scatter_points(&full, None, [640.0, 640.0], &p(Some([0.0, 10.0]))).is_err());
        assert!(scatter_points(&full, Some(&h), [640.0, 640.0], &p(Some([20.0, 10.0]))).is_err());
    }

    #[test]
    fn density_controls_count_points_stay_inside_and_results_are_deterministic() {
        let mut full = Heightfield::new(64, 64, 64, 0).expect("hf");
        full.fill_with(|_, _| 1.0);
        let p = ScatterParams {
            spacing_m: 10.0,
            jitter: 1.0,
            seed: 7,
            time: None,
            slope_deg: None,
            align: 0.0,
        };
        let pts = scatter_points(&full, None, [640.0, 640.0], &p).expect("scatter");
        assert_eq!(pts.len(), 64 * 64, "density 1 keeps every candidate");
        assert!(
            pts.iter()
                .all(|q| (0.0..640.0).contains(&q.u) && (0.0..640.0).contains(&q.v))
        );
        let mut half = full.clone();
        half.fill_with(|x, _| if x < 32 { 0.5 } else { 0.0 });
        let hp = scatter_points(&half, None, [640.0, 640.0], &p).expect("scatter");
        let n = hp.len() as f32;
        assert!(
            (n - 1024.0).abs() < 120.0,
            "half density on half the area ≈ 1024, got {n}"
        );
        assert!(
            hp.iter().all(|q| q.u < 320.0 + 10.0),
            "nothing where the mask is 0"
        );
        // Heights come from the height layer; regular grid when jitter = 0.
        let mut hgt = full.clone();
        hgt.fill_with(|x, _| x as f32);
        let g = scatter_points(
            &full,
            Some(&hgt),
            [640.0, 640.0],
            &ScatterParams {
                jitter: 0.0,
                ..p.clone()
            },
        )
        .expect("scatter");
        assert!((g[0].u - 5.0).abs() < 1e-4 && (g[0].v - 5.0).abs() < 1e-4);
        assert!(g[0].z >= 0.0 && g[63].z > g[0].z);
        let again = scatter_points(&half, None, [640.0, 640.0], &p).expect("scatter");
        assert_eq!(hp, again);
        assert!(
            scatter_points(
                &full,
                None,
                [640.0, 640.0],
                &ScatterParams {
                    spacing_m: 1.0,
                    ..p.clone()
                }
            )
            .is_err(),
            "finer than a sample"
        );
        let dir = tempfile::tempdir().expect("tmp");
        let ext = [640.0, 640.0];
        let n = write_points(&dir.path().join("p.csv"), &g[..3], ext).expect("csv");
        let txt = std::fs::read_to_string(dir.path().join("p.csv")).expect("read");
        assert!(txt.starts_with("u,v,z,r,age\n5,5,") && n as usize == txt.len());
        write_points(&dir.path().join("p.json"), &g[..3], ext).expect("json");
        assert!(write_points(&dir.path().join("p.txt"), &g[..3], ext).is_err());
        // GLB instances: valid container, one instancing node, translations in the mesh frame.
        let glb = dir.path().join("p.glb");
        let bytes = write_points(&glb, &g, ext).expect("glb");
        let raw = std::fs::read(&glb).expect("read");
        assert_eq!(bytes as usize, raw.len());
        assert_eq!(&raw[..4], b"glTF");
        let json_len = u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]) as usize;
        let doc: serde_json::Value = serde_json::from_slice(&raw[20..20 + json_len]).expect("json");
        let attrs = &doc["nodes"][0]["extensions"]["EXT_mesh_gpu_instancing"]["attributes"];
        let tr = attrs["TRANSLATION"].as_u64().expect("tr") as usize;
        assert_eq!(doc["accessors"][tr]["count"], g.len());
        let bin_off = 20 + json_len + 8;
        let view =
            &doc["bufferViews"][doc["accessors"][tr]["bufferView"].as_u64().expect("v") as usize];
        let o = bin_off + view["byteOffset"].as_u64().expect("o") as usize;
        let t0: Vec<f32> = (0..3)
            .map(|k| f32::from_le_bytes(raw[o + 4 * k..o + 4 * k + 4].try_into().expect("f32")))
            .collect();
        // First point (u 5, v 5, z = height at x≈0): x = 5 − 320, y = z, z = 320 − 5.
        assert!(
            (t0[0] + 315.0).abs() < 1e-3
                && (t0[1] - g[0].z).abs() < 1e-6
                && (t0[2] - 315.0).abs() < 1e-3,
            "{t0:?}"
        );
        assert!(
            write_points(&dir.path().join("e.glb"), &[], ext).is_err(),
            "no points"
        );
    }
}

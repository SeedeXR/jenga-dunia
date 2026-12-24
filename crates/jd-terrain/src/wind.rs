//! Wind over the terrain: MicroMet's (Liston & Elder 2006, J. Hydrometeorology 7:217) as MeteoIO
//! implements it (`Interpol2D::ListonWind`): Ωs = β·cos(θ − ξ) (slope β, aspect ξ, the wind blowing
//! from θ), Ωc the curvature over η, the speed factor Ww = 1 + 0.58·Ωs + 0.42·Ωc and the turn
//! θd = −0.5·Ωs·sin(2(ξ − θ)) (Ryan 1977). Shared by the effects (`fx`: dust, sand) and the
//! plugins that place things in the wind.

use crate::Heightfield;
use jd_types::{JdError, JdResult};

/// MicroMet's slope and curvature weights (γs + γc = 1).
const GAMMA_S: f32 = 0.58;
const GAMMA_C: f32 = 0.42;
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

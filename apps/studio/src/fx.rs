//! The viewport's effects ([`jd_terrain::fx::Effects`]): their uniforms, the WGSL the terrain, water,
//! sky and particle shaders share, and the particles' geometry. With every amount at 0 the shaders
//! take the paths they took before the effects existed, so an untouched project draws the same image.
//!
//! - **Soft shadows**: one orthographic sun map over the whole world and percentage-closer soft
//!   shadows (Fernando 2005) — search for blockers, estimate the penumbra, filter by it. For a sun of
//!   angular width α the penumbra at distance d below its caster is 2·tan(α/2)·d wide.
//! - **Light in the air**: twelve steps from the eye through haze that thins with height, each lit by
//!   the shadow map and a Henyey–Greenstein lobe.
//! - **Displacement**: parallax occlusion through the detail tiles' own height, and fine noise relief
//!   on the terrain's vertices with matching normals.
//! - **Particles**: no simulation state. A particle under gravity, drag and wind has a closed-form
//!   path, so the vertex shader places it from the clock alone: a flythrough renders the same frames
//!   every time.
//!
//! ponytail: one shadow map (2 048²) for the world, no cascades — a texel is 1 m on a 2 km world and
//! 8 m on a 16 km one; cascades are the upgrade for close views of big worlds. Particles are not
//! sorted by depth: their opacity is low enough that the order hardly shows.

use jd_terrain::fx::{Effects, Emitter, EmitterKind};

/// Shadow map side, texels.
pub const SHADOW_PX: u32 = 2048;
/// Most particles drawn at once.
const MAX_PARTICLES: usize = 24_000;

/// What the shaders read of the effects, in the order [`WGSL`]'s constants name them.
pub type FxUniforms = [[f32; 4]; 16];

/// What the world brings to the uniforms.
pub struct World {
    /// Extent, metres.
    pub extent_m: [f32; 2],
    /// Lowest and highest ground.
    pub range_m: [f32; 2],
    /// Metres per shadow texel and the light's depth range.
    pub shadow: [f32; 2],
    /// The mirror plane's height, when there is one.
    pub mirror_y: Option<f32>,
    /// This pass draws the mirrored scene.
    pub mirror_pass: bool,
    /// The effect maps are loaded.
    pub maps: bool,
    /// The flow maps' top speeds: rivers, lava (m/s).
    pub speeds: [f32; 2],
    /// The melt's colours.
    pub lava: [[f32; 3]; 4],
}

/// Pack the effects for the shaders.
pub fn uniforms(fx: &Effects, w: &World) -> FxUniforms {
    let f = |v: f64| v as f32;
    let on = |b: bool| f32::from(u8::from(b));
    let rgb = |c: [f64; 3], a: f32| [f(c[0]), f(c[1]), f(c[2]), a];
    let size = w.extent_m[0].max(w.extent_m[1]);
    let haze = jd_terrain::fx::haze_extinction(f(fx.light.volumetric), size);
    let lava = |k: usize| [w.lava[k][0], w.lava[k][1], w.lava[k][2], 0.0];
    [
        [
            f(fx.light.shadows),
            2.0 * (f(fx.light.sun_angle_deg).to_radians() / 2.0).tan(),
            if w.maps { f(fx.light.ao) } else { 0.0 },
            w.shadow[0],
        ],
        [w.shadow[1], SHADOW_PX as f32, 0.0, 0.0],
        [
            haze,
            1.0 / f(fx.light.volumetric_height_m).max(1.0),
            f(fx.light.volumetric_anisotropy),
            w.range_m[0],
        ],
        [
            jd_terrain::fx::storm_extinction(f(fx.dust.storm)),
            f(fx.tints.dust[0]),
            f(fx.tints.dust[1]),
            f(fx.tints.dust[2]),
        ],
        [
            f(fx.surface.parallax_m),
            f(fx.surface.noise_m),
            1.0 / f(fx.surface.noise_size_m).max(0.1),
            f(fx.surface.subsurface),
        ],
        rgb(fx.tints.subsurface, 0.0),
        [
            f(fx.water.reflection),
            f(fx.water.ripple),
            f(fx.water.flow),
            f(fx.water.breakup),
        ],
        [
            w.mirror_y.unwrap_or(0.0),
            on(w.mirror_pass),
            on(w.mirror_y.is_some()),
            w.speeds[0],
        ],
        [
            f(fx.lava.flow) * w.speeds[1],
            f(fx.lava.boil),
            1.0 / f(fx.lava.bubble_m).max(0.1),
            f(fx.lava.crust),
        ],
        [
            f(fx.lava.glow),
            on(w.maps && (fx.lava.flow > 0.0 || fx.lava.boil > 0.0)),
            0.0,
            0.0,
        ],
        lava(0),
        lava(1),
        lava(2),
        lava(3),
        rgb(fx.tints.dust, if w.maps { f(fx.dust.settle) } else { 0.0 }),
        [w.extent_m[0], w.extent_m[1], on(w.maps), size],
    ]
}

/// Does anything move on its own (the viewport then redraws every frame)?
pub fn animates(fx: &Effects, particles: usize) -> bool {
    particles > 0 || fx.water.flow > 0.0 || fx.lava.flow > 0.0 || fx.lava.boil > 0.0
}

/// One particle, as the vertex shader reads it (an instance of a two-triangle sprite).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Particle {
    /// Birthplace (viewport frame) and when in each cycle it is born (0..1).
    pub at: [f32; 4],
    /// Launch velocity (m/s) and seconds it lives.
    pub vel: [f32; 4],
    /// Wind x, wind z (m/s), drag (1/s), gravity (share of g).
    pub air: [f32; 4],
    /// Radius at birth and death, opacity, burst period (0: steady).
    pub look: [f32; 4],
    /// Colour, and a random number.
    pub color: [f32; 4],
}

/// splitmix64 → 0..1.
fn unit(seed: u64) -> f32 {
    jd_terrain::scatter::unit(jd_terrain::scatter::mix(seed))
}

/// The emitters' particles in the viewport's frame (x east, y up, z south, world-centred): as many
/// of each as are alive at once (rate × life), thinned evenly when all together would pass the cap.
pub fn particles(emitters: &[Emitter], extent_m: [f32; 2]) -> Vec<Particle> {
    let alive = |e: &Emitter| f64::from(e.rate_per_s * e.life_s.max(e.burst_s));
    let total: f64 = emitters.iter().map(alive).sum();
    let thin = (MAX_PARTICLES as f64 / total.max(1.0)).min(1.0);
    let mut out = Vec::new();
    for (k, e) in emitters.iter().enumerate() {
        let n = ((alive(e) * thin).round() as u64).max(1);
        let (sin, cos) = e.heading_deg.to_radians().sin_cos();
        // Waves reach each stretch of shore in their own time; a burst throws all it has in the
        // first eighth of its period.
        let wave = unit(k as u64 ^ 0x5eaf);
        for i in 0..n {
            let r = |c: u64| unit((k as u64) << 40 | i << 8 | c);
            // In the box: across the heading, along it, up.
            let (a, b) = ((r(0) - 0.5) * e.box_m[0], (r(1) - 0.5) * e.box_m[1]);
            let (east, north) = (a * cos + b * sin, -a * sin + b * cos);
            // In the launch cone about (heading, elevation).
            let spread = e.spread_deg.to_radians();
            let elev =
                (e.elevation_deg.to_radians() + (r(2) - 0.5) * 2.0 * spread).clamp(-1.5, 1.57);
            let turn = (r(3) - 0.5) * 2.0 * spread;
            let speed = e.speed_mps[0] + (e.speed_mps[1] - e.speed_mps[0]) * r(4);
            let (ts, tc) = (e.heading_deg.to_radians() + turn).sin_cos();
            let flat = speed * elev.cos();
            out.push(Particle {
                at: [
                    e.at[0] + east - extent_m[0] / 2.0,
                    e.at[2] + r(5) * e.box_m[2],
                    extent_m[1] / 2.0 - e.at[1] - north,
                    if e.burst_s > 0.0 {
                        (wave + 0.125 * (i as f32 + r(6)) / n as f32).fract()
                    } else {
                        (i as f32 + r(6)) / n as f32
                    },
                ],
                // A life below 0 marks smoke, which blows on past the world's edge.
                vel: [
                    flat * ts,
                    speed * elev.sin(),
                    -flat * tc,
                    if e.kind == EmitterKind::Smoke {
                        -e.life_s
                    } else {
                        e.life_s
                    },
                ],
                air: [e.wind_mps[0], -e.wind_mps[1], e.drag_per_s, e.gravity],
                look: [e.radius_m[0], e.radius_m[1], e.opacity, e.burst_s],
                color: [e.color[0], e.color[1], e.color[2], r(7)],
            });
        }
    }
    out
}

/// The sun's view of the world: an orthographic projection whose square covers the box
/// `extent_m` × `range_m` from any side. Returns it (depth 0 nearest the sun), the metres a texel
/// covers and the depth range in metres.
pub fn sun_view(sun: [f32; 3], extent_m: [f32; 2], range_m: [f32; 2]) -> ([[f32; 4]; 4], [f32; 2]) {
    let c = [0.0, (range_m[0] + range_m[1]) / 2.0, 0.0];
    let half = [
        extent_m[0] / 2.0,
        ((range_m[1] - range_m[0]) / 2.0).max(1.0),
        extent_m[1] / 2.0,
    ];
    // Looking down the light: right and up across it, any up not along it.
    let f = sun.map(|v| -v);
    let up0 = if sun[1].abs() > 0.99 {
        [0.0, 0.0, -1.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let cross = |a: [f32; 3], b: [f32; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let r = cross(f, up0);
    let l = dot(r, r).sqrt();
    let r = r.map(|v| v / l);
    let u = cross(r, f);
    // The box's reach along each axis of the light's frame.
    let reach = |a: [f32; 3]| (0..3).map(|i| a[i].abs() * half[i]).sum::<f32>();
    let (w, h, d) = (reach(r) * 1.01, reach(u) * 1.01, reach(f) * 1.02);
    let s = w.max(h);
    let row = |a: [f32; 3], k: f32, o: f32| [a[0] * k, a[1] * k, a[2] * k, o - dot(a, c) * k];
    let (x, y, z) = (
        row(r, 1.0 / s, 0.0),
        row(u, 1.0 / s, 0.0),
        row(f, 0.5 / d, 0.5),
    );
    (
        [0, 1, 2, 3].map(|i| [x[i], y[i], z[i], if i == 3 { 1.0 } else { 0.0 }]),
        [2.0 * s / SHADOW_PX as f32, 2.0 * d],
    )
}

/// The view-projection of the scene mirrored in the plane y = `level`: `m · R`, R the reflection.
pub fn mirrored(m: [[f32; 4]; 4], level: f32) -> [[f32; 4]; 4] {
    let mut o = m;
    for r in 0..4 {
        o[1][r] = -m[1][r];
        o[3][r] = m[3][r] + 2.0 * level * m[1][r];
    }
    o
}

/// Shared by every pipeline's shader, after the uniforms and bindings are declared.
pub const WGSL: &str = r"
// Interleaved gradient noise (Jimenez 2014): a per-pixel angle that filters away as grain.
fn ign(p: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}
fn hash3(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.zyx + 31.32);
    return fract((q.x + q.y) * q.z);
}
fn noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let s = f * f * (3.0 - 2.0 * f);
    let x0 = mix(mix(hash3(i), hash3(i + vec3<f32>(1.0, 0.0, 0.0)), s.x), mix(hash3(i + vec3<f32>(0.0, 1.0, 0.0)), hash3(i + vec3<f32>(1.0, 1.0, 0.0)), s.x), s.y);
    let x1 = mix(mix(hash3(i + vec3<f32>(0.0, 0.0, 1.0)), hash3(i + vec3<f32>(1.0, 0.0, 1.0)), s.x), mix(hash3(i + vec3<f32>(0.0, 1.0, 1.0)), hash3(i + vec3<f32>(1.0, 1.0, 1.0)), s.x), s.y);
    return mix(x0, x1, s.z);
}
fn fbm3(p: vec3<f32>) -> f32 {
    return (noise3(p) * 0.5 + noise3(p * 2.03 + 11.7) * 0.25 + noise3(p * 4.01 + 5.3) * 0.125 + noise3(p * 8.05 + 3.1) * 0.0625) / 0.9375;
}

// Fine relief added to the terrain (metres, mean 0): full on steep ground, a tenth on the flat.
fn relief_m(p: vec3<f32>, n: vec3<f32>) -> f32 {
    let steep = mix(0.1, 1.0, smoothstep(0.05, 0.6, 1.0 - n.y));
    // Summed noise bunches around its middle: spread it over the whole height.
    return u.fx[4].y * steep * clamp((fbm3(p * u.fx[4].z) - 0.5) * 3.5, -1.0, 1.0);
}
// The normal of the terrain with that relief on it.
fn relief_normal(p: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let e = 0.12 / u.fx[4].z;
    let t = normalize(vec3<f32>(1.0, 0.0, 0.0) - n * n.x);
    let b = cross(n, t);
    let h = relief_m(p, n);
    let dt = (relief_m(p + t * e, n) - h) / e;
    let db = (relief_m(p + b * e, n) - h) / e;
    return normalize(n - t * dt - b * db);
}

// The sun's share reaching `world`, 1 lit .. 0 shaded (percentage-closer soft shadows).
fn sunlit(world: vec3<f32>, n: vec3<f32>, frag: vec2<f32>) -> f32 {
    let strength = u.fx[0].x;
    if (strength <= 0.0) {
        return 1.0;
    }
    let texel = u.fx[0].w;
    let range = u.fx[1].x;
    let px = u.fx[1].y;
    // Lift the point off its own triangle: along its normal, more when the sun grazes it.
    let graze = 1.0 - abs(dot(n, normalize(u.sun_dir.xyz)));
    let c = u.light_vp * vec4<f32>(world + n * texel * (0.8 + 1.7 * graze), 1.0);
    let uv = vec2<f32>(c.x * 0.5 + 0.5, 0.5 - c.y * 0.5) * px;
    if (uv.x < 1.0 || uv.y < 1.0 || uv.x > px - 2.0 || uv.y > px - 2.0 || c.z <= 0.0 || c.z >= 1.0) {
        return 1.0;
    }
    let z = c.z - 0.3 * texel / range;
    let turn = ign(frag) * 6.2831853;
    // Blockers within the widest penumbra this point could sit in.
    let widest = clamp(u.fx[0].y * z * range / texel * 0.5, 2.0, 48.0);
    var sum = 0.0;
    var hits = 0.0;
    for (var i = 0; i < 12; i++) {
        let r = sqrt((f32(i) + 0.5) / 12.0) * widest;
        let a = f32(i) * 2.3999632 + turn;
        let q = clamp(uv + r * vec2<f32>(cos(a), sin(a)), vec2<f32>(0.0), vec2<f32>(px - 1.0));
        let d = textureLoad(shadow_map, vec2<i32>(q), 0);
        if (d < z) {
            sum += d;
            hits += 1.0;
        }
    }
    if (hits < 0.5) {
        return 1.0;
    }
    let apart = (z - sum / hits) * range;
    let soft = clamp(u.fx[0].y * apart / texel * 0.5, 1.2, 48.0);
    var lit = 0.0;
    for (var i = 0; i < 24; i++) {
        let r = sqrt((f32(i) + 0.5) / 24.0) * soft;
        let a = f32(i) * 2.3999632 + turn;
        let q = clamp(uv + r * vec2<f32>(cos(a), sin(a)), vec2<f32>(0.0), vec2<f32>(px - 1.0));
        lit += select(0.0, 1.0, textureLoad(shadow_map, vec2<i32>(q), 0) >= z);
    }
    return mix(1.0, lit / 24.0, strength);
}

// One hard lookup, for the air and the particles.
fn sunlit_hard(world: vec3<f32>) -> f32 {
    if (u.fx[0].x <= 0.0) {
        return 1.0;
    }
    let px = u.fx[1].y;
    let c = u.light_vp * vec4<f32>(world, 1.0);
    let uv = vec2<f32>(c.x * 0.5 + 0.5, 0.5 - c.y * 0.5) * px;
    if (uv.x < 0.0 || uv.y < 0.0 || uv.x > px - 1.0 || uv.y > px - 1.0 || c.z <= 0.0 || c.z >= 1.0) {
        return 1.0;
    }
    return mix(1.0, select(0.0, 1.0, textureLoad(shadow_map, vec2<i32>(uv), 0) >= c.z), u.fx[0].x);
}

fn phase_hg(cos_a: f32, g: f32) -> f32 {
    return (1.0 - g * g) / (4.0 * 3.14159265 * pow(max(1.0 + g * g - 2.0 * g * cos_a, 1e-4), 1.5));
}

// The air between the eye and `world`: the distance fog as ever, then haze and storm dust, lit by
// the sun through the shadow map.
fn air(c_in: vec3<f32>, world: vec3<f32>, frag: vec2<f32>) -> vec3<f32> {
    let c = fogged(c_in, world);
    return haze(c, world, frag);
}
fn haze(c: vec3<f32>, world: vec3<f32>, frag: vec2<f32>) -> vec3<f32> {
    let clean = u.fx[2].x;
    let dust = u.fx[3].x;
    if (clean + dust <= 0.0) {
        return c;
    }
    let to = world - u.eye.xyz;
    let far = length(to);
    let ray = to / max(far, 1e-3);
    let cos_a = dot(ray, normalize(u.sun_dir.xyz));
    // Haze is nearly white; dust keeps its own colour and scatters forwards less.
    let sun = clean * 0.95 * phase_hg(cos_a, u.fx[2].z) * vec3<f32>(1.0) + dust * u.fx[3].yzw * phase_hg(cos_a, 0.5);
    // Lit from all round by the sky at the horizon, so deep haze fades into it; a little less for
    // dust, which soaks some up.
    let around = sky_color(normalize(vec3<f32>(ray.x, 0.06, ray.z)));
    let sky = (clean * 0.85 * vec3<f32>(1.0) + dust * 0.75 * u.fx[3].yzw) * around;
    var through = 1.0;
    var glow = vec3<f32>(0.0);
    let steps = 12.0;
    let jitter = ign(frag + 17.0);
    for (var i = 0.0; i < steps; i += 1.0) {
        // Steps grow with distance: most of what shows is near.
        let a = i / steps;
        let b = (i + 1.0) / steps;
        let t0 = far * a * a;
        let t1 = far * b * b;
        let p = u.eye.xyz + ray * mix(t0, t1, jitter);
        let d = exp(-max(p.y - u.fx[2].w, 0.0) * u.fx[2].y);
        let tau = (clean + dust) * d * (t1 - t0);
        let gone = through * (1.0 - exp(-tau));
        glow += gone / (clean + dust) * (sun * u.sun_light.rgb * sunlit_hard(p) + sky);
        through *= exp(-tau);
    }
    return c * through + glow;
}

// The effect maps at a ground point (layer 0: occlusion, settled dust; 1: lava flow; 2: river flow).
fn fx_uv(world: vec3<f32>) -> vec2<f32> {
    return vec2<f32>(world.x / u.fx[15].x + 0.5, 0.5 - world.z / u.fx[15].y);
}
fn fx_at(uv: vec2<f32>, layer: i32) -> vec4<f32> {
    return textureSampleLevel(fx_map, samp, clamp(uv, vec2<f32>(0.0005), vec2<f32>(0.9995)), layer, 0.0);
}

// Light through the ground: the sun's edge softened by how far each colour travels, and a glow
// through thin crests against the light. Dark ground absorbs instead of scattering.
fn subsurface(albedo: vec3<f32>, n: vec3<f32>, world: vec3<f32>, sun: f32) -> vec3<f32> {
    let s = u.fx[4].w * smoothstep(0.1, 0.5, dot(albedo, vec3<f32>(0.2126, 0.7152, 0.0722)));
    if (s <= 0.0) {
        return vec3<f32>(0.0);
    }
    let l = normalize(u.sun_dir.xyz);
    let v = normalize(u.eye.xyz - world);
    let nl = dot(n, l);
    let w = 0.5 * s * u.fx[5].rgb;
    // Wrapped diffuse that gives back the light it spreads (÷ (1 + w)²), less what Lambert drew.
    let wrap = clamp((vec3<f32>(nl) + w) / ((1.0 + w) * (1.0 + w)), vec3<f32>(0.0), vec3<f32>(1.0)) - vec3<f32>(clamp(nl, 0.0, 1.0));
    let through = pow(clamp(dot(v, -normalize(l + n * 0.4)), 0.0, 1.0), 4.0) * 0.5 * s * u.fx[5].rgb;
    return albedo * u.sun_light.rgb * 0.31830989 * (wrap * sun + through);
}

// Molten lava: crust and melt carried down the flow map (two copies half a cycle apart, so the
// pattern never stretches far), bubbles swelling and bursting where it is hottest, its glow the
// colour of a body at its temperature.
struct Melt { albedo: vec3<f32>, roughness: f32, glow: vec3<f32>, tilt: vec3<f32>, on: f32 };
fn melt_color(heat: f32) -> vec3<f32> {
    let t = clamp(heat, 0.0, 1.0) * 3.0;
    let i = min(i32(t), 2);
    return mix(u.fx[10 + i].rgb, u.fx[11 + i].rgb, t - f32(i));
}
fn melt(world: vec3<f32>, uv: vec2<f32>) -> Melt {
    var m: Melt;
    if (u.fx[9].y < 0.5) {
        return m;
    }
    let f = fx_at(uv, 1);
    m.on = smoothstep(0.3, 0.7, f.a);
    if (m.on <= 0.0) {
        return m;
    }
    let heat = f.b;
    var vel = (f.rg * 2.0 - 1.0) * u.fx[8].x * vec2<f32>(1.0, -1.0);
    let time = u.time.x;
    let cycle = 8.0;
    // No copy travels further than two plates in its life: beyond that neighbouring speeds shear
    // the pattern into threads.
    vel *= min(1.0, 6.0 / (u.fx[8].z * cycle * max(length(vel), 1e-4)));
    let a = fract(time / cycle);
    let b = fract(time / cycle + 0.5);
    let scale = 0.35 * u.fx[8].z;
    let pa = (world.xz - vel * a * cycle) * scale;
    let pb = (world.xz - vel * b * cycle) * scale + 19.7;
    let na = fbm3(vec3<f32>(pa.x, 0.05 * time, pa.y));
    let nb = fbm3(vec3<f32>(pb.x, 0.05 * time, pb.y));
    let k = mix(na, nb, abs(1.0 - 2.0 * a));
    // Plates of crust with bright seams between; more of it as the melt cools.
    let cover = clamp(u.fx[8].w * (1.6 - heat), 0.0, 1.0);
    let plate = (k - 0.5) * 2.4 + 0.5;
    let crust = smoothstep(plate - 0.07, plate + 0.07, cover) * step(0.001, cover);
    var hot = heat * mix(1.0, 0.12, crust);
    // Bubbles: one to a cell, each on its own clock; the dome swells, bursts, leaves a bright ring.
    if (u.fx[8].y > 0.0 && heat > 0.4) {
        let q = world.xz * u.fx[8].z;
        let cell = floor(q);
        let r0 = hash3(vec3<f32>(cell, 1.0));
        let r1 = hash3(vec3<f32>(cell, 2.0));
        let r2 = hash3(vec3<f32>(cell, 3.0));
        let life = fract(time * (0.25 + 0.35 * r0) + r1);
        let at = q - cell - vec2<f32>(0.3 + 0.4 * r1, 0.3 + 0.4 * r2);
        let live = step(r2, u.fx[8].y) * smoothstep(0.4, 0.7, heat);
        let size = 0.28 * smoothstep(0.0, 0.75, life);
        let d = length(at);
        let dome = live * (1.0 - step(0.78, life)) * smoothstep(size, size * 0.6, d);
        let ring = live * step(0.78, life) * smoothstep(0.07, 0.0, abs(d - 0.28 - 0.5 * (life - 0.78))) * (1.0 - (life - 0.78) / 0.22);
        m.tilt = vec3<f32>(at.x, 0.0, at.y) / max(d, 1e-3) * dome * smoothstep(0.0, size + 1e-3, d) * 0.9;
        hot = mix(hot, heat, max(dome * 0.5, ring));
        hot += ring * 0.25;
    }
    m.glow = melt_color(hot) * u.fx[9].x * smoothstep(0.02, 0.25, hot);
    m.albedo = mix(vec3<f32>(0.05, 0.045, 0.04), vec3<f32>(0.02), hot);
    m.roughness = mix(0.9, 0.35, smoothstep(0.3, 0.9, hot));
    return m;
}

// --- Particles -----------------------------------------------------------------------------------
struct Puff {
    @builtin(position) clip: vec4<f32>,
    @location(0) at: vec2<f32>,
    @location(1) world: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) seed: vec2<f32>,
    // The sun reaching the puff, and the air in front of it (what it lets through, what it adds):
    // both change slowly across something this soft, and a storm is dozens of puffs deep.
    @location(4) @interpolate(flat) sun: f32,
    @location(5) @interpolate(flat) through: vec3<f32>,
    @location(6) @interpolate(flat) veil: vec3<f32>,
};
@vertex
fn puff_vs(@builtin(vertex_index) k: u32, @location(0) at: vec4<f32>, @location(1) vel: vec4<f32>, @location(2) wind: vec4<f32>, @location(3) look: vec4<f32>, @location(4) color: vec4<f32>) -> Puff {
    let life = abs(vel.w);
    let period = max(life, look.w);
    let clock = u.time.x / period - at.w;
    let turn = floor(clock);
    let age = (clock - turn) * period;
    let t = age / life;
    // A little different each time round.
    let j = vec3<f32>(hash3(vec3<f32>(color.w * 97.0, turn, 1.0)), hash3(vec3<f32>(color.w * 97.0, turn, 2.0)), hash3(vec3<f32>(color.w * 97.0, turn, 3.0))) - 0.5;
    let v0 = vel.xyz * (1.0 + 0.4 * j.x) + vec3<f32>(j.y, 0.0, j.z) * length(vel.xyz) * 0.3;
    // dv/dt = drag·(wind − v) + gravity, solved: towards a drift velocity, exponentially.
    let drag = max(wind.z, 0.01);
    let drift = vec3<f32>(wind.x, -9.81 * wind.w / drag, wind.y);
    let e = 1.0 - exp(-drag * age);
    var p = at.xyz + drift * age + (v0 - drift) * e / drag;
    let r = mix(look.x, look.y, sqrt(clamp(t, 0.0, 1.0)));
    let q = array<vec2<f32>, 6>(vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0))[k];
    var o: Puff;
    let right = normalize(u.right.xyz);
    let up = normalize(u.up.xyz);
    o.world = p + (right * q.x + up * q.y) * r;
    o.at = q;
    // In over the first tenth, out over the last half; nothing between bursts, nothing in your eye.
    let near = smoothstep(0.5 * r, 3.0 * r, distance(p, u.eye.xyz));
    // What drifts low ends at the world's edge, not in front of its cut side; smoke (life below 0)
    // blows on.
    let beyond = max(abs(p.x) - 0.5 * u.fx[15].x, abs(p.z) - 0.5 * u.fx[15].y);
    let inside = select(1.0 - smoothstep(0.0, 2.0 * r, beyond), 1.0, vel.w < 0.0);
    let fade = smoothstep(0.0, 0.1, t) * (1.0 - smoothstep(0.5, 1.0, t)) * step(t, 1.0) * near * inside;
    o.color = vec4<f32>(color.rgb, look.z * fade);
    o.seed = vec2<f32>(color.w * 57.0 + turn, t);
    o.clip = u.view_proj * vec4<f32>(o.world, 1.0);
    if (fade <= 0.0) {
        o.clip = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        return o;
    }
    o.sun = sunlit_hard(p);
    let grain = vec2<f32>(color.w * 997.0, turn);
    o.veil = air(vec3<f32>(0.0), p, grain);
    o.through = air(vec3<f32>(1.0), p, grain) - o.veil;
    return o;
}
@fragment
fn puff_fs(i: Puff) -> @location(0) vec4<f32> {
    let d2 = dot(i.at, i.at);
    if (d2 >= 1.0) {
        discard;
    }
    // The sprite's alpha map: a soft ball worn away by noise that churns as it ages.
    let wear = fbm3(vec3<f32>(i.at * 1.7 + i.seed.x, i.seed.x + i.seed.y * 1.5));
    let a = i.color.a * (1.0 - d2) * smoothstep(0.42, 0.72, wear + 0.3 * (1.0 - d2) - 0.08);
    // Lit as a ball: the sun on its side, its forward glow, and the sky.
    let n = normalize(u.right.xyz) * i.at.x + normalize(u.up.xyz) * i.at.y - u.forward.xyz * sqrt(1.0 - d2);
    let l = normalize(u.sun_dir.xyz);
    let sun = i.sun * (0.45 * clamp(dot(n, l) * 0.5 + 0.5, 0.0, 1.0) + 1.6 * phase_hg(dot(normalize(i.world - u.eye.xyz), l), 0.5));
    let c = i.color.rgb * (u.sun_light.rgb * 0.31830989 * 1.6 * sun + u.hemi_sky.rgb * 0.31830989);
    return vec4<f32>(c * i.through + i.veil, a);
}
";

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(m: [[f32; 4]; 4], p: [f32; 3]) -> [f32; 3] {
        let r = |k: usize| m[0][k] * p[0] + m[1][k] * p[1] + m[2][k] * p[2] + m[3][k];
        [r(0) / r(3), r(1) / r(3), r(2) / r(3)]
    }

    #[test]
    fn the_sun_sees_the_whole_world_nearest_first() {
        for sun in [[0.0, 1.0, 0.0], [0.6, 0.5, 0.62], [-0.99, 0.1, 0.05]] {
            let l = (sun.iter().map(|v: &f32| v * v).sum::<f32>()).sqrt();
            let sun = sun.map(|v| v / l);
            let (m, [texel, depth]) = sun_view(sun, [2000.0, 1000.0], [-50.0, 350.0]);
            for x in [-1000.0, 1000.0] {
                for y in [-50.0, 350.0] {
                    for z in [-500.0, 500.0] {
                        let p = apply(m, [x, y, z]);
                        assert!(
                            p[0].abs() <= 1.0 && p[1].abs() <= 1.0 && (0.0..=1.0).contains(&p[2]),
                            "{sun:?} {p:?}"
                        );
                    }
                }
            }
            // 100 m towards the sun is 100 m less deep; a texel across is a texel.
            let (a, b) = (apply(m, [0.0, 0.0, 0.0]), apply(m, sun.map(|v| v * 100.0)));
            assert!(
                ((a[2] - b[2]) * depth - 100.0).abs() < 0.1 && (0.3..1.5).contains(&texel),
                "{texel}"
            );
        }
    }

    #[test]
    fn the_mirror_swaps_above_and_below_its_plane() {
        let m = [
            [0.9, 0.1, 0.0, 0.0],
            [0.2, 1.1, 0.1, 0.3],
            [0.0, 0.4, 0.8, 1.0],
            [0.5, -2.0, 3.0, 40.0],
        ];
        let r = mirrored(m, 12.0);
        let (a, b) = (apply(r, [5.0, 20.0, -7.0]), apply(m, [5.0, 4.0, -7.0]));
        assert!((0..3).all(|i| (a[i] - b[i]).abs() < 1e-5), "{a:?} {b:?}");
    }

    #[test]
    fn particles_fill_their_emitters_and_stay_under_the_cap() {
        let e = Emitter {
            kind: EmitterKind::Mist,
            at: [300.0, 700.0, 25.0],
            box_m: [20.0, 4.0, 1.0],
            heading_deg: 90.0,
            elevation_deg: 45.0,
            spread_deg: 10.0,
            speed_mps: [2.0, 4.0],
            rate_per_s: 50.0,
            burst_s: 0.0,
            life_s: 4.0,
            radius_m: [1.0, 5.0],
            gravity: 0.0,
            drag_per_s: 0.5,
            wind_mps: [3.0, -1.0],
            color: [1.0; 3],
            opacity: 0.2,
        };
        let p = particles(std::slice::from_ref(&e), [1000.0, 1000.0]);
        assert_eq!(p.len(), 200);
        for q in &p {
            // u 300 is x −200; v 700 is z −200. Heading east: across is north–south.
            assert!(
                (q.at[0] + 200.0).abs() <= 2.01 && (q.at[2] + 200.0).abs() <= 10.01,
                "{:?}",
                q.at
            );
            assert!((25.0..=26.0).contains(&q.at[1]) && (0.0..1.0).contains(&q.at[3]));
            assert!(q.vel[0] > 0.0 && q.vel[1] > 0.0 && q.air[0] == 3.0 && q.air[1] == 1.0);
        }
        assert!(p.iter().all(|q| q.vel[3] == 4.0));
        let smoke = Emitter {
            kind: EmitterKind::Smoke,
            ..e.clone()
        };
        assert!(
            particles(&[smoke], [1000.0, 1000.0])
                .iter()
                .all(|q| q.vel[3] == -4.0)
        );
        let many = vec![
            Emitter {
                rate_per_s: 1000.0,
                ..e
            };
            60
        ];
        assert!(particles(&many, [1000.0, 1000.0]).len() <= MAX_PARTICLES + 60);
    }
}

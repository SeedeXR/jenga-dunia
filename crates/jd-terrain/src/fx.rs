//! Effects: the light, surface, water, lava, dust and smoke settings that make a world look real
//! ([`Effects`], saved with the project's look), and where they happen in it ([`plan`]): mist and
//! spray at the foot of every fall, surf where deep water meets land, sand and dust where the wind
//! passes the threshold that lifts them, smoke over the vents. Studio draws them; `effects.json`
//! carries them to Blender, Unity, Unreal and Maya, whose importers build their own editable
//! lights, materials and particle systems from the same numbers (SI units).
//!
//! Every amount is 0 by default: an untouched project renders and exports as it did before.
//!
//! **Wind-blown sand and dust.** Friction velocity from the log law, u* = κU/ln(z/z₀); grains move
//! above the fluid threshold u*t = A_N·√((ρp−ρa)/ρa·g·D + γ/(ρa·D)) with A_N = 0.111 and
//! γ = 2.9·10⁻⁴ N/m (Shao & Lu 2000, Kok & Renno 2006, as given by Kok et al. 2012, Rep. Prog. Phys.
//! 75:106901, eq. 2.8); the sand flux is Kawamura's (1951) with C_K = 2.61 (same review, table 2.1).
//! Local wind from [`crate::terrain_wind`]. Settling speed is Stokes'.
//!
//! **Smoke.** Column height H = 0.304·MER^0.241 km for an eruption rate in kg/s (Mastin et al. 2009,
//! as tabulated by Aubry et al. 2023); its radius grows with height by entrainment, b = 6/5·α·z with
//! α = 0.1 (Morton, Taylor & Turner 1956).
//!
//! **Surf.** Waves reach the shore at min(exposure·Hs, 0.78·depth), so a beach gets a wash and a
//! cliff with deep water at its foot the full wave; a fully reflected wave stands twice as high as
//! it came in (linear theory), the default splash height.
//!
//! **[E] estimates** (no measurement found): how many particles stand for a given flux, the mist's
//! rise as a share of the drop, spray leaving the pool at half the impact speed.
//!
//! ponytail: emitters are boxes on the ground, at most `dust.emitters` per kind, strongest first;
//! simulating the air around them (a real plume or a gust front) is the engines' job.

use crate::{FallSheet, Heightfield, WaveSpectrum};
use jd_types::{JdError, JdResult};
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;

const G: f32 = 9.81;
/// Air and quartz densities, kg/m³; air's dynamic viscosity, Pa·s.
const AIR: f32 = 1.225;
const QUARTZ: f32 = 2650.0;
const AIR_VISCOSITY: f32 = 1.81e-5;
/// Von Kármán's constant.
const KARMAN: f32 = 0.4;
/// How quickly smoke takes up the wind (1/s).
const PLUME_DRAG: f32 = 0.08;
/// How quickly still-air drag stops drifting mist (1/s).
const MIST_DRAG: f32 = 0.4;
/// Depth-limited breaking (H/d).
const BREAKING: f32 = 0.78;

/// One property of the effects: what validation, Studio's sliders and the engines' importers show.
#[derive(Debug, Clone, Copy, Serialize, schemars::JsonSchema)]
pub struct Field {
    /// `light`, `surface`, `water`, `lava`, `dust` or `smoke`.
    pub group: &'static str,
    /// The property's name in its group.
    pub key: &'static str,
    /// Its label.
    pub label: &'static str,
    /// Its unit (empty: a plain factor).
    pub unit: &'static str,
    /// Smallest value.
    pub min: f64,
    /// Largest value.
    pub max: f64,
    /// Slider step.
    pub step: f64,
    /// Default.
    pub default: f64,
    /// What it does.
    pub help: &'static str,
}

impl Field {
    /// The value is worked into the exported emitters and maps: an engine cannot change it afterwards
    /// without editing those (or exporting again).
    pub fn baked(&self) -> bool {
        matches!(
            self.key,
            "ao_reach_m"
                | "mist_rise"
                | "surf_height"
                | "temperature_k"
                | "gust"
                | "grain_um"
                | "dust_um"
                | "roughness_mm"
                | "emitters"
                | "ash_kg_s"
                | "rise_mps"
                | "darkness"
        )
    }
}

macro_rules! group {
    ($(#[$meta:meta])* $name:ident, $key:literal {
        $($field:ident: $label:literal, $unit:literal, $def:literal, $min:literal..$max:literal / $step:literal, $help:literal;)*
    }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
        #[serde(deny_unknown_fields, default)]
        pub struct $name { $(#[doc = $help] pub $field: f64,)* }
        impl Default for $name {
            fn default() -> Self { Self { $($field: $def,)* } }
        }
        impl $name {
            /// This group's properties, in order.
            pub const FIELDS: &'static [Field] = &[$(Field {
                group: $key, key: stringify!($field), label: $label, unit: $unit,
                min: $min, max: $max, step: $step, default: $def, help: $help,
            },)*];
            fn values(&self) -> Vec<f64> { vec![$(self.$field,)*] }
            fn slot(&mut self, key: &str) -> Option<&mut f64> {
                match key { $(stringify!($field) => Some(&mut self.$field),)* _ => None }
            }
        }
    };
}

group!(
    /// Shadows, ambient occlusion, light in the air, and the camera's response.
    LightFx, "light" {
    shadows: "Shadows", "", 0.0, 0.0..1.0 / 0.05, "Sun shadows: 0 off, 1 full. Soft by distance (PCSS): sharp where they touch, wider the further the edge that casts them";
    sun_angle_deg: "Sun size", "°", 0.53, 0.1..10.0 / 0.01, "The sun disc's width; the real sun is 0.53°. Larger softens every shadow, as haze does";
    ao: "Ambient occlusion", "", 0.0, 0.0..1.0 / 0.05, "Darken the sky's light where terrain hides the sky: gorges, hollows, the foot of cliffs";
    ao_reach_m: "Occlusion reach", "m", 200.0, 5.0..5000.0 / 5.0, "How far away terrain still hides the sky";
    volumetric: "Light in the air", "", 0.0, 0.0..1.0 / 0.05, "Sunlight scattered by haze on its way to the eye: shafts through valleys, the glow around the sun";
    volumetric_height_m: "Haze height", "m", 150.0, 5.0..5000.0 / 5.0, "The haze thins to about a third at this height above the lowest ground";
    volumetric_anisotropy: "Haze forward glow", "", 0.7, 0.0..0.95 / 0.05, "How strongly haze scatters forwards (Henyey–Greenstein g): 0 even, 0.7 haze, 0.9 fog";
    bloom: "Bloom", "", 0.0, 0.0..1.0 / 0.05, "Glow around the brightest parts: sun glints, molten lava";
    bloom_threshold: "Bloom threshold", "", 0.85, 0.0..10.0 / 0.05, "Brightness above which a pixel blooms";
    exposure: "Exposure", "", 1.0, 0.25..4.0 / 0.05, "Tone-mapping exposure";
    vignette: "Vignette", "", 0.0, 0.0..1.0 / 0.05, "Darken the frame's corners";
});
group!(
    /// Relief finer than the grid, and light inside the material.
    SurfaceFx, "surface" {
    parallax_m: "Displacement", "m", 0.0, 0.0..2.0 / 0.01, "Depth of the detail tiles' own relief, from their height maps (parallax occlusion in Studio, displacement in the engines)";
    noise_m: "Noise displacement", "m", 0.0, 0.0..5.0 / 0.05, "Height of the fine noise relief added between the terrain's samples; steep ground gets more, flat ground and shorelines less";
    noise_size_m: "Noise size", "m", 6.0, 0.5..200.0 / 0.5, "Width of the largest noise bumps";
    subsurface: "Subsurface scattering", "", 0.0, 0.0..1.0 / 0.05, "Light passing into the ground and out again: soft shading across the sun's edge and a glow through thin crests — snow, ice, dry sand";
});
group!(
    /// Reflections, moving water, and the water in the air.
    WaterFx, "water" {
    reflection: "Reflections", "", 0.0, 0.0..1.0 / 0.05, "Mirror the land and sky in the sea and lakes (planar reflection), stronger at grazing angles (Fresnel)";
    ripple: "Reflection ripple", "", 0.02, 0.0..0.2 / 0.005, "How far waves bend the reflection";
    flow: "Flow", "×", 0.0, 0.0..3.0 / 0.05, "Water running down the falls and along the rivers by their flow maps; 1 = real speed";
    breakup: "Falls breakup", "", 0.5, 0.0..1.0 / 0.05, "How ragged the falling sheet is: its alpha map opens holes that grow towards the foot";
    mist: "Mist", "×", 0.0, 0.0..3.0 / 0.05, "Mist hanging at the foot of the falls and drifting with the wind";
    mist_rise: "Mist rise", "× drop", 0.35, 0.0..2.0 / 0.05, "How high the mist climbs, as a share of the fall's height";
    spray: "Spray", "×", 0.0, 0.0..3.0 / 0.05, "Drops thrown out where the falls strike their pools";
    surf: "Surf", "×", 0.0, 0.0..3.0 / 0.05, "Waves bursting on rocks and cliffs: a burst each wave period where deep water meets land";
    surf_height: "Surf height", "× wave", 2.0, 0.5..8.0 / 0.1, "How high a burst goes, in wave heights; 2 is a wave thrown straight back by a wall";
});
group!(
    /// Moving, boiling, cooling lava.
    LavaFx, "lava" {
    flow: "Lava flow", "×", 0.0, 0.0..10.0 / 0.1, "Molten lava creeping down its flow map; 1 = the speed its thickness, slope and viscosity give";
    boil: "Boiling", "", 0.0, 0.0..1.0 / 0.05, "Bubbles swelling and bursting where the lava is hottest";
    bubble_m: "Bubble size", "m", 3.0, 0.2..50.0 / 0.1, "Width of the bubbles";
    crust: "Crust", "", 0.6, 0.0..1.0 / 0.05, "How much dark crust floats on the melt; it closes over as the lava cools";
    glow: "Glow", "×", 1.0, 0.0..20.0 / 0.1, "Brightness of the light the lava gives off";
    temperature_k: "Vent temperature", "K", 1400.0, 900.0..1700.0 / 10.0, "Temperature of the hottest melt: its colour is a glowing body's, redder and dimmer as it cools";
});
group!(
    /// Sand and dust in the wind, and the dust that settles.
    DustFx, "dust" {
    sand: "Blowing sand", "×", 0.0, 0.0..3.0 / 0.05, "Sand streaming low over dry ground wherever the wind is strong enough to move it";
    dust: "Dust", "×", 0.0, 0.0..3.0 / 0.05, "Fine dust lifted by the same wind and carried off";
    storm: "Storm", "", 0.0, 0.0..1.0 / 0.05, "A dust storm: fills the air with dust, dimming and colouring the light";
    gust: "Gusts", "× wind", 1.0, 0.2..6.0 / 0.1, "Wind for the sand and dust, as a multiple of the world's wind";
    settle: "Settled dust", "", 0.0, 0.0..1.0 / 0.05, "Dust left lying after the wind drops: thickest on flat, sheltered ground, none on steep or windswept faces";
    grain_um: "Sand grain", "µm", 200.0, 70.0..500.0 / 5.0, "Sand grain diameter: finer grains move in less wind (easiest near 90 µm)";
    dust_um: "Dust grain", "µm", 15.0, 1.0..70.0 / 1.0, "Dust grain diameter: under 20 µm stays up for hours, larger falls out sooner";
    roughness_mm: "Ground roughness", "mm", 1.0, 0.01..100.0 / 0.01, "Aerodynamic roughness of the ground: a smooth playa 0.1, sand 1, stony ground 10; rougher ground slows the wind at the surface";
    emitters: "Emitters", "", 48.0, 1.0..256.0 / 1.0, "At most this many emitters of each kind, the strongest places first";
});
group!(
    /// Smoke and steam over volcanic vents.
    SmokeFx, "smoke" {
    amount: "Smoke", "×", 0.0, 0.0..3.0 / 0.05, "Smoke rising from every lava vent";
    ash_kg_s: "Ash rate", "kg/s", 1000.0, 1.0..100000000.0 / 100.0, "Ash and gas erupted each second; it sets how high the column climbs (1 000 kg/s: 1.6 km)";
    rise_mps: "Rise speed", "m/s", 10.0, 0.5..200.0 / 0.5, "How fast the smoke climbs at the vent";
    darkness: "Darkness", "", 0.6, 0.0..1.0 / 0.05, "White steam (0) to dark ash (1)";
});

/// A look to start from: its name, what it is, and the properties it sets.
pub type Preset = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str, f64)],
);

/// Starting points for common worlds.
pub const PRESETS: &[Preset] = &[
    ("off", "No effects: the plain render", &[]),
    (
        "clear_day",
        "Soft sun shadows, darker hollows and a little haze",
        &[
            ("light", "shadows", 1.0),
            ("light", "ao", 0.7),
            ("light", "volumetric", 0.2),
        ],
    ),
    (
        "waterfall",
        "Running falls with mist and spray, mirrored pools",
        &[
            ("light", "shadows", 1.0),
            ("light", "ao", 0.7),
            ("light", "volumetric", 0.25),
            ("water", "reflection", 1.0),
            ("water", "flow", 1.0),
            ("water", "mist", 1.0),
            ("water", "spray", 1.0),
        ],
    ),
    (
        "stormy_coast",
        "Waves bursting on the rocks under a hazy sky",
        &[
            ("light", "shadows", 0.6),
            ("light", "sun_angle_deg", 4.0),
            ("light", "ao", 0.7),
            ("light", "volumetric", 0.4),
            ("water", "reflection", 1.0),
            ("water", "ripple", 0.06),
            ("water", "surf", 1.5),
            ("water", "surf_height", 3.0),
        ],
    ),
    (
        "desert_wind",
        "Sand streaming over the dunes, light glowing through their crests",
        &[
            ("light", "shadows", 1.0),
            ("light", "ao", 0.5),
            ("surface", "subsurface", 0.4),
            ("dust", "sand", 1.0),
            ("dust", "dust", 0.4),
            ("dust", "gust", 1.5),
        ],
    ),
    (
        "dust_storm",
        "The air full of dust, the sun a dim disc",
        &[
            ("light", "shadows", 0.6),
            ("light", "sun_angle_deg", 6.0),
            ("light", "ao", 0.5),
            ("dust", "sand", 1.5),
            ("dust", "dust", 1.5),
            ("dust", "storm", 0.6),
            ("dust", "gust", 2.0),
        ],
    ),
    (
        "after_the_storm",
        "Still air, and dust lying on everything flat or sheltered",
        &[
            ("light", "shadows", 1.0),
            ("light", "sun_angle_deg", 1.5),
            ("light", "ao", 0.7),
            ("light", "volumetric", 0.15),
            ("dust", "settle", 0.8),
        ],
    ),
    (
        "eruption",
        "Flowing, boiling lava that glows and crusts over, under a column of smoke",
        &[
            ("light", "shadows", 1.0),
            ("light", "ao", 0.7),
            ("light", "bloom", 0.3),
            ("lava", "flow", 1.0),
            ("lava", "boil", 0.7),
            ("lava", "glow", 1.5),
            ("smoke", "amount", 1.0),
        ],
    ),
];

/// The effects' colours, linear RGB 0..1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Tints {
    /// Blowing and settled dust, and the storm's air.
    pub dust: [f64; 3],
    /// Blowing sand.
    pub sand: [f64; 3],
    /// Light scattered inside the ground.
    pub subsurface: [f64; 3],
}

impl Default for Tints {
    fn default() -> Self {
        Self {
            dust: [0.55, 0.38, 0.22],
            sand: [0.62, 0.45, 0.27],
            subsurface: [1.0, 0.55, 0.35],
        }
    }
}

/// Every effect's settings. All amounts are 0 by default (nothing drawn, nothing exported).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Effects {
    /// Shadows, occlusion, haze, bloom, exposure.
    pub light: LightFx,
    /// Displacement and subsurface scattering.
    pub surface: SurfaceFx,
    /// Reflections, flow, mist, spray, surf.
    pub water: WaterFx,
    /// Lava.
    pub lava: LavaFx,
    /// Sand and dust.
    pub dust: DustFx,
    /// Smoke.
    pub smoke: SmokeFx,
    /// Colours.
    pub tints: Tints,
    /// A 0..1 layer saying where loose sand and dust lie (unset: all dry, gentle ground).
    pub sand_layer: Option<String>,
}

impl Effects {
    /// Every property, group by group.
    pub fn fields() -> impl Iterator<Item = &'static Field> {
        [
            LightFx::FIELDS,
            SurfaceFx::FIELDS,
            WaterFx::FIELDS,
            LavaFx::FIELDS,
            DustFx::FIELDS,
            SmokeFx::FIELDS,
        ]
        .into_iter()
        .flatten()
    }

    /// The value of property `key` of `group`, to read or change.
    pub fn slot(&mut self, group: &str, key: &str) -> Option<&mut f64> {
        match group {
            "light" => self.light.slot(key),
            "surface" => self.surface.slot(key),
            "water" => self.water.slot(key),
            "lava" => self.lava.slot(key),
            "dust" => self.dust.slot(key),
            "smoke" => self.smoke.slot(key),
            _ => None,
        }
    }

    /// The effects a preset sets (everything else at its default).
    pub fn preset(name: &str) -> Option<Self> {
        let (_, _, set) = PRESETS.iter().find(|p| p.0 == name)?;
        let mut fx = Self::default();
        for (group, key, v) in *set {
            *fx.slot(group, key)? = *v;
        }
        Some(fx)
    }

    /// Whether anything on needs [`plan`] or its maps (the rest is light alone).
    pub fn placed(&self) -> bool {
        let (w, d) = (&self.water, &self.dust);
        [
            self.light.ao,
            w.flow,
            w.mist,
            w.spray,
            w.surf,
            self.lava.flow,
            self.lava.boil,
            d.sand,
            d.dust,
            d.storm,
            d.settle,
            self.smoke.amount,
        ]
        .iter()
        .any(|v| *v > 0.0)
    }

    /// Reject values outside their ranges.
    pub fn validate(&self) -> Result<(), String> {
        let values = [
            self.light.values(),
            self.surface.values(),
            self.water.values(),
            self.lava.values(),
            self.dust.values(),
            self.smoke.values(),
        ]
        .concat();
        for (f, v) in Self::fields().zip(values) {
            if !(f.min..=f.max).contains(&v) {
                return Err(format!(
                    "effects.{}.{}: {v} is outside {}..{}",
                    f.group, f.key, f.min, f.max
                ));
            }
        }
        let t = &self.tints;
        if [t.dust, t.sand, t.subsurface]
            .iter()
            .flatten()
            .any(|c| !(0.0..=1.0).contains(c))
        {
            return Err("effects.tints: colours must be within 0..1".into());
        }
        Ok(())
    }
}

/// What an [`Emitter`] gives off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EmitterKind {
    /// Fine water hanging at a fall's foot.
    Mist,
    /// Drops thrown from a fall's pool.
    Spray,
    /// A wave bursting on rock.
    Surf,
    /// Sand hopping along the ground.
    Sand,
    /// Dust carried up and off.
    Dust,
    /// A vent's column.
    Smoke,
}

/// A particle emitter: a box on the ground giving off soft round sprites. The same fields drive
/// Studio's particles and each engine's own particle system.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Emitter {
    /// What it gives off.
    pub kind: EmitterKind,
    /// The box's centre: u east, v north from the south-west corner, z height (metres).
    pub at: [f32; 3],
    /// The box: across the heading, along it, and up (metres).
    pub box_m: [f32; 3],
    /// Where particles head, degrees clockwise from north.
    pub heading_deg: f32,
    /// Launch angle above the horizontal, degrees.
    pub elevation_deg: f32,
    /// Half-angle of the launch cone, degrees.
    pub spread_deg: f32,
    /// Launch speed, slowest and fastest (m/s).
    pub speed_mps: [f32; 2],
    /// Particles a second (averaged over the bursts).
    pub rate_per_s: f32,
    /// Seconds between bursts (0: steady).
    pub burst_s: f32,
    /// Seconds a particle lives.
    pub life_s: f32,
    /// Sprite radius at birth and death (metres).
    pub radius_m: [f32; 2],
    /// Share of gravity felt (1 a falling drop, 0 floats, below 0 rises).
    pub gravity: f32,
    /// How quickly the air takes the particle to the wind's velocity (1/s).
    pub drag_per_s: f32,
    /// The wind there: east and north (m/s).
    pub wind_mps: [f32; 2],
    /// Colour, linear RGB.
    pub color: [f32; 3],
    /// Opacity of one sprite at its densest.
    pub opacity: f32,
}

/// What [`plan`] reads of the world.
pub struct Scene<'a> {
    /// The finished terrain.
    pub height: &'a Heightfield,
    /// World size, metres.
    pub extent_m: [f64; 2],
    /// Direction the wind blows from (degrees clockwise from north) and its speed at 10 m (m/s).
    pub wind: [f32; 2],
    /// Sea depth (m, 0 on land), wave exposure and the sea's level (m), when the world has a sea.
    pub sea: Option<(&'a Heightfield, &'a Heightfield, f32)>,
    /// The wind sea.
    pub waves: Option<&'a WaveSpectrum>,
    /// Water standing on land: lakes and rivers (m).
    pub water: Option<&'a Heightfield>,
    /// The falls.
    pub falls: &'a [FallSheet],
    /// Vents: `[u, v]` metres and effusion rate (m³/s).
    pub vents: &'a [([f32; 2], f32)],
    /// Where sand and dust lie (0..1), when a layer says so.
    pub sand: Option<&'a Heightfield>,
}

/// Fluid threshold friction velocity (m/s) for loose, dry quartz grains of `d_m` metres.
pub fn threshold_friction_velocity(d_m: f32) -> f32 {
    let d = d_m.max(1e-7);
    0.111 * ((QUARTZ - AIR) / AIR * G * d + 2.9e-4 / (AIR * d)).sqrt()
}

/// Friction velocity (m/s) of a wind of `u10` m/s at 10 m over ground of roughness `z0_m`.
pub fn friction_velocity(u10: f32, z0_m: f32) -> f32 {
    KARMAN * u10.max(0.0) / (10.0 / z0_m.clamp(1e-6, 5.0)).ln()
}

/// Sand carried past a metre-wide line each second (kg/(m·s)), Kawamura's law; 0 below the threshold.
pub fn sand_flux(u_star: f32, threshold: f32) -> f32 {
    if u_star <= threshold {
        return 0.0;
    }
    let r = threshold / u_star;
    2.61 * AIR / G * u_star.powi(3) * (1.0 - r * r) * (1.0 + r)
}

/// Terminal fall speed (m/s) of a quartz grain of `d_m` metres in still air (Stokes; good to ~70 µm).
pub fn settling_speed(d_m: f32) -> f32 {
    QUARTZ * G * d_m * d_m / (18.0 * AIR_VISCOSITY)
}

/// Height (m) an eruption column of `kg_s` reaches.
pub fn plume_height_m(kg_s: f32) -> f32 {
    304.0 * kg_s.max(0.0).powf(0.241)
}

/// Colour of a body glowing at `kelvin`, linear sRGB with luminance 1 at 1 400 K, so a cooling melt
/// both reddens and dims. Planck's law through the CIE 1931 observer (Wyman, Sloan & Shirley 2013's
/// single-lobe fits); negative components (outside sRGB) are clipped.
pub fn blackbody(kelvin: f32) -> [f32; 3] {
    fn xyz(t: f64) -> [f64; 3] {
        let mut s = [0.0; 3];
        for i in 0..81 {
            let nm = 380.0 + 5.0 * f64::from(i);
            let m = nm * 1e-9;
            let b = 3.741_771_85e-16 / m.powi(5) / ((1.438_776_88e-2 / (m * t)).exp() - 1.0);
            let g = |c: f64, w: f64| (-0.5 * ((nm - c) / w).powi(2)).exp();
            let l = |c: f64, w: f64| (-0.5 * ((nm / c).ln() / w).powi(2)).exp();
            s[0] += b * (1.065 * g(595.8, 33.33) + 0.366 * g(446.8, 19.44));
            s[1] += b * 1.014 * l(556.3, 0.075);
            s[2] += b * 1.839 * l(449.8, 0.051);
        }
        s
    }
    let c = xyz(f64::from(kelvin.max(300.0)));
    let y = xyz(1400.0)[1];
    let m = [
        [3.2406, -1.5372, -0.4986],
        [-0.9689, 1.8758, 0.0415],
        [0.0557, -0.2040, 1.0570],
    ];
    m.map(|r| (((r[0] * c[0] + r[1] * c[1] + r[2] * c[2]) / y) as f32).max(0.0))
}

/// Where dust comes to rest, 0..1: up-facing ground × open air above it to fall from × shelter from
/// the wind (the terrain wind's factor), scaled so the most sheltered flat ground is 1.
pub fn dust_deposit(
    h: &Heightfield,
    spacing_m: [f32; 2],
    wind_azimuth_deg: f32,
    reach_m: f32,
) -> JdResult<Heightfield> {
    let (speed, _) = crate::terrain_wind(h, spacing_m, wind_azimuth_deg, 240.0)?;
    let hidden = crate::occlusion_mask(h, spacing_m, reach_m.max(spacing_m[0].max(spacing_m[1])))?;
    let mut out = h.clone();
    out.fill_with(|x, y| {
        let slope = slope_at(h, spacing_m, x, y);
        // Loose dust lies up to its angle of repose (~34°) and thins towards it.
        let lies = 1.0 - (slope / 34f32.to_radians().tan()).min(1.0);
        // The wind factor runs 0.5 (sheltered) .. 1.5 (windswept).
        let shelter = (1.5 - speed.get(x, y)).clamp(0.0, 1.0);
        lies * (1.0 - hidden.get(x, y)) * shelter
    });
    let top = out_max(&out);
    if top > 0.0 {
        let raw = out.clone();
        out.fill_with(|x, y| raw.get(x, y) / top);
    }
    Ok(out)
}

fn out_max(f: &Heightfield) -> f32 {
    let mut m = 0.0f32;
    for y in 0..f.height() {
        for x in 0..f.width() {
            m = m.max(f.get(x, y));
        }
    }
    m
}

/// Steepness (rise over run) by central differences.
fn slope_at(h: &Heightfield, s: [f32; 2], x: u32, y: u32) -> f32 {
    let (x0, x1) = (x.saturating_sub(1), (x + 1).min(h.width() - 1));
    let (y0, y1) = (y.saturating_sub(1), (y + 1).min(h.height() - 1));
    let dx = (h.get(x1, y) - h.get(x0, y)) / ((x1 - x0).max(1) as f32 * s[0]);
    let dy = (h.get(x, y1) - h.get(x, y0)) / ((y1 - y0).max(1) as f32 * s[1]);
    dx.hypot(dy)
}

/// The strongest cells, at most `n`, no two within `apart` cells: best first, each clearing its
/// neighbourhood. Ties break by position, so a plan never depends on the sort.
fn strongest(mut cells: Vec<(f32, u32, u32)>, n: usize, apart: u32) -> Vec<(f32, u32, u32)> {
    cells.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.2, a.1).cmp(&(b.2, b.1))));
    let mut taken = std::collections::HashSet::new();
    let mut out = Vec::new();
    let a = apart.max(1);
    for c in cells {
        if out.len() >= n {
            break;
        }
        let (bx, by) = ((c.1 / a) as i64, (c.2 / a) as i64);
        if (-1..=1).any(|j| (-1..=1).any(|i| taken.contains(&(bx + i, by + j)))) {
            continue;
        }
        taken.insert((bx, by));
        out.push(c);
    }
    out
}

/// Every emitter the effects put in the world (none while their amounts are 0).
pub fn plan(fx: &Effects, w: &Scene) -> JdResult<Vec<Emitter>> {
    fx.validate().map_err(|e| JdError::invalid("effects", e))?;
    let h = w.height;
    let same = |f: &Heightfield| (f.width(), f.height()) == (h.width(), h.height());
    if !w
        .sea
        .iter()
        .flat_map(|(a, b, _)| [*a, *b])
        .chain(w.water)
        .chain(w.sand)
        .all(same)
    {
        return Err(JdError::invalid(
            "effects",
            "the sea, water and sand layers must match the terrain's size",
        ));
    }
    let s = [
        (w.extent_m[0] / f64::from(h.width())) as f32,
        (w.extent_m[1] / f64::from(h.height())) as f32,
    ];
    let to = (w.wind[0] + 180.0).to_radians();
    let blow = [w.wind[1] * to.sin(), w.wind[1] * to.cos()];
    let mut out = Vec::new();
    falls(fx, w, blow, &mut out);
    surf(fx, w, s, blow, &mut out);
    blown(fx, w, s, &mut out)?;
    smoke(fx, w, s, blow, &mut out);
    Ok(out)
}

/// Mist and spray at every fall's foot.
fn falls(fx: &Effects, w: &Scene, wind: [f32; 2], out: &mut Vec<Emitter>) {
    let (mist, spray) = (fx.water.mist as f32, fx.water.spray as f32);
    for f in w.falls {
        let drop = f.lip[2] - f.base[2];
        if drop <= 0.0 || (mist <= 0.0 && spray <= 0.0) {
            continue;
        }
        let (dir, reach) = f.reach();
        let at = [
            f.lip[0] + dir[0] * reach,
            f.lip[1] + dir[1] * reach,
            f.base[2],
        ];
        let heading = dir[0].atan2(dir[1]).to_degrees().rem_euclid(360.0);
        let impact = (2.0 * G * drop).sqrt();
        // [E] sprites grow with the falling water's extent, not its power: they are drawn, not counted.
        let size = (f.width_m * drop).sqrt();
        if mist > 0.0 {
            let rise = fx.water.mist_rise as f32 * drop;
            // Drag stops a puff launched at v after v / drag metres: this one tops out at `rise`.
            let up = (rise * MIST_DRAG / 60f32.to_radians().sin()).max(0.3);
            out.push(Emitter {
                kind: EmitterKind::Mist,
                at,
                box_m: [f.width_m, f.width_m.min(drop) * 0.5, 0.5],
                heading_deg: heading,
                elevation_deg: 60.0,
                spread_deg: 40.0,
                speed_mps: [0.3 * up, up],
                rate_per_s: (mist * 6.0 * size.sqrt()).min(200.0),
                burst_s: 0.0,
                life_s: 10.0,
                radius_m: [0.12 * size, 0.45 * size],
                gravity: 0.0,
                drag_per_s: MIST_DRAG,
                wind_mps: wind,
                color: [0.9, 0.94, 0.97],
                opacity: 0.12,
            });
        }
        if spray > 0.0 {
            // [E] drops leave at half the impact speed; they land again under gravity.
            let v = 0.5 * impact;
            out.push(Emitter {
                kind: EmitterKind::Spray,
                at,
                box_m: [f.width_m, 0.3 * f.width_m, 0.2],
                heading_deg: heading,
                elevation_deg: 65.0,
                spread_deg: 45.0,
                speed_mps: [0.3 * v, v],
                rate_per_s: (spray * 25.0 * size.sqrt()).min(1500.0),
                burst_s: 0.0,
                life_s: (2.0 * v / G).clamp(0.3, 6.0),
                radius_m: [0.05 + 0.004 * size, 0.1 + 0.01 * size],
                gravity: 1.0,
                drag_per_s: 0.3,
                wind_mps: wind,
                color: [0.92, 0.95, 0.98],
                opacity: 0.55,
            });
        }
    }
}

/// Waves bursting where water deep enough to carry them meets land.
fn surf(fx: &Effects, w: &Scene, s: [f32; 2], wind: [f32; 2], out: &mut Vec<Emitter>) {
    let amount = fx.water.surf as f32;
    let (Some((depth, exposure, level)), Some(waves)) = (w.sea, w.waves) else {
        return;
    };
    if amount <= 0.0 || waves.significant_height_m <= 0.0 {
        return;
    }
    let (wd, ht) = (depth.width() as i64, depth.height() as i64);
    let mut cells = Vec::new();
    let mut normals = std::collections::HashMap::new();
    for y in 0..ht {
        for x in 0..wd {
            let d = depth.get(x as u32, y as u32);
            if d <= 0.0 {
                continue;
            }
            // The land beside this water cell, and which way the sea lies from it.
            let (mut land, mut nx, mut ny) = (0, 0.0f32, 0.0f32);
            for (i, j) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
                let (a, b) = (x + i, y + j);
                if a >= 0 && b >= 0 && a < wd && b < ht && depth.get(a as u32, b as u32) <= 0.0 {
                    land += 1;
                    nx -= i as f32;
                    ny -= j as f32;
                }
            }
            if land == 0 {
                continue;
            }
            let wave =
                (waves.significant_height_m * exposure.get(x as u32, y as u32)).min(BREAKING * d);
            if wave > 0.15 {
                cells.push((wave, x as u32, y as u32));
                normals.insert((x as u32, y as u32), (nx, ny));
            }
        }
    }
    let apart = ((3.0 * waves.significant_height_m).max(4.0) / s[0].min(s[1])).ceil() as u32;
    for (wave, x, y) in strongest(cells, fx.dust.emitters as usize, apart) {
        let (nx, ny) = normals[&(x, y)];
        let high = fx.water.surf_height as f32 * wave;
        let v = (2.0 * G * high).sqrt();
        let width = (apart as f32 * s[0].min(s[1])).max(2.0 * wave);
        out.push(Emitter {
            kind: EmitterKind::Surf,
            at: [
                (x as f32 + 0.5 - 0.5 * nx) * s[0],
                (y as f32 + 0.5 - 0.5 * ny) * s[1],
                level,
            ],
            box_m: [width, wave, 0.3 * wave],
            heading_deg: nx.atan2(ny).to_degrees().rem_euclid(360.0),
            elevation_deg: 78.0,
            spread_deg: 18.0,
            speed_mps: [0.4 * v, v],
            rate_per_s: (amount * 40.0 * wave.sqrt()).min(600.0),
            burst_s: waves.peak_period_s,
            life_s: (2.0 * v / G).clamp(0.4, 8.0),
            radius_m: [0.12 * wave + 0.05, 0.45 * wave + 0.1],
            gravity: 1.0,
            drag_per_s: 0.25,
            wind_mps: wind,
            color: [0.95, 0.97, 0.98],
            opacity: 0.5,
        });
    }
}

/// Sand and dust where the wind passes the threshold that moves them.
fn blown(fx: &Effects, w: &Scene, s: [f32; 2], out: &mut Vec<Emitter>) -> JdResult<()> {
    let (sand, dust) = (fx.dust.sand as f32, fx.dust.dust as f32);
    if sand <= 0.0 && dust <= 0.0 {
        return Ok(());
    }
    let h = w.height;
    let (factor, turn) = crate::terrain_wind(h, s, w.wind[0], 240.0)?;
    let u10 = w.wind[1] * fx.dust.gust as f32;
    let z0 = fx.dust.roughness_mm as f32 / 1000.0;
    let threshold = threshold_friction_velocity(fx.dust.grain_um as f32 * 1e-6);
    let repose = 34f32.to_radians().tan();
    let mut cells = Vec::new();
    for y in 0..h.height() {
        for x in 0..h.width() {
            let wet = w.water.is_some_and(|f| f.get(x, y) > 0.0)
                || w.sea.is_some_and(|(d, ..)| d.get(x, y) > 0.0);
            let loose = w.sand.map_or(1.0, |f| f.get(x, y).clamp(0.0, 1.0));
            if wet || loose <= 0.05 || slope_at(h, s, x, y) > repose {
                continue;
            }
            let q = loose * sand_flux(friction_velocity(u10 * factor.get(x, y), z0), threshold);
            if q > 0.0 {
                cells.push((q, x, y));
            }
        }
    }
    // Spread the emitters over the moving ground: a patch each, not a cluster on the windiest crest.
    let n = fx.dust.emitters as usize;
    let apart = ((cells.len() as f32 / n as f32).sqrt() * 0.5)
        .ceil()
        .max(1.0) as u32;
    let patch = apart as f32 * s[0].min(s[1]);
    for (q, x, y) in strongest(cells, n, apart) {
        let local = u10 * factor.get(x, y);
        let to = (w.wind[0] + 180.0).to_radians() + turn.get(x, y);
        let us = friction_velocity(local, z0);
        // The wind a hand's breadth up, by the log law: what a hopping grain rides.
        let near = us / KARMAN * (0.1 / z0.min(0.09)).ln();
        let at = [
            (x as f32 + 0.5) * s[0],
            (y as f32 + 0.5) * s[1],
            h.get(x, y),
        ];
        let heading = to.to_degrees().rem_euclid(360.0);
        // [E] how dense the streamers look for the flux: 0.05 kg/(m·s) is a strong drift.
        let dense = (q / 0.05).sqrt().min(2.0);
        if sand > 0.0 {
            out.push(Emitter {
                kind: EmitterKind::Sand,
                at,
                box_m: [patch * 2.0, patch * 2.0, 0.2],
                heading_deg: heading,
                elevation_deg: 6.0,
                spread_deg: 8.0,
                speed_mps: [0.6 * near, 1.2 * near],
                rate_per_s: (sand * dense * 40.0).min(400.0),
                burst_s: 0.0,
                life_s: (3.0 * patch / near.max(0.5)).clamp(1.0, 6.0),
                radius_m: [0.03 * patch + 0.1, 0.12 * patch + 0.3],
                gravity: 0.02,
                drag_per_s: 1.0,
                wind_mps: [near * to.sin(), near * to.cos()],
                color: fx.tints.sand.map(|c| c as f32),
                opacity: 0.25,
            });
        }
        if dust > 0.0 {
            // Turbulence near the ground lifts dust at about 1.25 u*, less its own fall.
            let lift = (1.25 * us - settling_speed(fx.dust.dust_um as f32 * 1e-6)).max(0.05);
            out.push(Emitter {
                kind: EmitterKind::Dust,
                at,
                box_m: [patch * 2.0, patch * 2.0, 1.0],
                heading_deg: heading,
                elevation_deg: lift.atan2(local.max(0.1)).to_degrees(),
                spread_deg: 15.0,
                speed_mps: [0.3 * local, 0.8 * local],
                // [E] few, wide puffs: a strong wind at `dust` 1 covers the ground about 15 times at
                // 6 % each, a veil the land shows through; many more only cost fill rate.
                rate_per_s: dust * dense * 1.2,
                burst_s: 0.0,
                life_s: 12.0,
                radius_m: [0.3 * patch + 0.5, 1.5 * patch + 3.0],
                // The share of gravity that gives its settling speed against the drag below.
                gravity: (settling_speed(fx.dust.dust_um as f32 * 1e-6) * 0.5 - lift * 0.25) / G,
                drag_per_s: 0.5,
                wind_mps: [local * to.sin(), local * to.cos()],
                color: fx.tints.dust.map(|c| c as f32),
                opacity: 0.06,
            });
        }
    }
    Ok(())
}

/// A column over every vent.
fn smoke(fx: &Effects, w: &Scene, s: [f32; 2], wind: [f32; 2], out: &mut Vec<Emitter>) {
    let amount = fx.smoke.amount as f32;
    if amount <= 0.0 {
        return;
    }
    let total: f32 = w.vents.iter().map(|v| v.1).sum();
    for (at, rate) in w.vents {
        let share = if total > 0.0 { rate / total } else { 1.0 };
        let top = plume_height_m(fx.smoke.ash_kg_s as f32 * share);
        let rise = fx.smoke.rise_mps as f32;
        let mouth = (2.0 * s[0].max(s[1])).clamp(4.0, 60.0);
        let life = (top / rise).max(4.0);
        let grey = 0.85 - 0.75 * fx.smoke.darkness as f32;
        let (x, y) = (
            ((at[0] / s[0]) as u32).min(w.height.width() - 1),
            ((at[1] / s[1]) as u32).min(w.height.height() - 1),
        );
        out.push(Emitter {
            kind: EmitterKind::Smoke,
            at: [at[0], at[1], w.height.get(x, y)],
            box_m: [mouth, mouth, 1.0],
            heading_deg: wind[0].atan2(wind[1]).to_degrees().rem_euclid(360.0),
            elevation_deg: 88.0,
            spread_deg: 8.0,
            speed_mps: [0.7 * rise, 1.1 * rise],
            // [E] enough puffs to fill the column, fewer a second the longer each lasts.
            rate_per_s: amount * (400.0 / life).min(10.0),
            burst_s: 0.0,
            life_s: life,
            // Entrainment: radius 6/5·0.1 of the height climbed.
            radius_m: [0.6 * mouth, 0.6 * mouth + 0.12 * top],
            // Buoyancy holds the column at its rise speed, so it reaches `top` as it dies.
            gravity: -rise * PLUME_DRAG / G,
            drag_per_s: PLUME_DRAG,
            wind_mps: wind,
            color: [grey, grey, grey * 0.98],
            opacity: 0.35,
        });
    }
}

/// How molten lava moves, for shaders that scroll its glow and crust: a [`crate::water::FlowMap`]
/// whose B is heat, not depth. Speed is a viscous sheet's, v = ρ·g·d²·S/(3η) (Jeffreys 1925), with
/// the viscosity rising `decades` orders of magnitude from the vent (`heat` 1) to the solidus (0).
#[allow(clippy::too_many_arguments)]
pub fn lava_flow_map(
    surface: &Heightfield,
    lava: &Heightfield,
    heat: &Heightfield,
    spacing_m: [f32; 2],
    density_kg_m3: f32,
    viscosity_pa_s: f32,
    decades: f32,
) -> Option<crate::water::FlowMap> {
    let (w, h) = (surface.width(), surface.height());
    let mut v = vec![[0.0f32; 3]; (w * h) as usize];
    let mut top = 0.0f32;
    for y in 0..h {
        for x in 0..w {
            let (d, t) = (lava.get(x, y), heat.get(x, y).clamp(0.0, 1.0));
            if d <= 0.0 {
                continue;
            }
            let (x0, x1) = (x.saturating_sub(1), (x + 1).min(w - 1));
            let (y0, y1) = (y.saturating_sub(1), (y + 1).min(h - 1));
            let gx = (surface.get(x1, y) - surface.get(x0, y))
                / ((x1 - x0).max(1) as f32 * spacing_m[0]);
            let gy = (surface.get(x, y1) - surface.get(x, y0))
                / ((y1 - y0).max(1) as f32 * spacing_m[1]);
            let slope = gx.hypot(gy);
            let eta = viscosity_pa_s.max(0.01) * 10f32.powf(decades * (1.0 - t));
            let speed = if t > 0.0 {
                (density_kg_m3 * G * d * d * slope.min(1.0) / (3.0 * eta)).min(20.0)
            } else {
                0.0
            };
            top = top.max(speed);
            let k = if slope > 1e-6 { speed / slope } else { 0.0 };
            v[(y * w + x) as usize] = [-gx * k, -gy * k, t.max(1.0 / 255.0)];
        }
    }
    let any = v.iter().any(|c| c[2] > 0.0);
    let scale = if top > 0.0 { top } else { 1.0 };
    any.then(|| crate::water::FlowMap {
        rgba: v
            .iter()
            .flat_map(|c| {
                let e = |x: f32| ((0.5 + 0.5 * x / scale) * 255.0).round() as u8;
                [
                    e(c[0]),
                    e(c[1]),
                    (c[2] * 255.0).round() as u8,
                    if c[2] > 0.0 { 255 } else { 0 },
                ]
            })
            .collect(),
        size: [w, h],
        max_speed_mps: scale,
        max_depth_m: 1.0,
    })
}

/// A 0..1 field as an 8-bit grey PNG, its first row the north edge (engines) or the south
/// (Studio's and the glTF's UVs).
pub fn unit_png(f: &Heightfield, north_first: bool) -> JdResult<Vec<u8>> {
    let (w, h) = (f.width(), f.height());
    let mut px = Vec::with_capacity((w * h) as usize);
    for row in 0..h {
        let y = if north_first { h - 1 - row } else { row };
        px.extend((0..w).map(|x| (f.get(x, y).clamp(0.0, 1.0) * 255.0).round() as u8));
    }
    crate::detail::encode(&px, [w, h], image::ExtendedColorType::L8)
}

/// Haze per metre at the lowest ground for `light.volumetric` in a world `size_m` across: at 1 it
/// hides what lies two worlds away (Koschmieder: 3.912 / visibility).
pub fn haze_extinction(volumetric: f32, size_m: f32) -> f32 {
    volumetric.powi(2) * 3.912 / (2.0 * size_m)
}

/// The haze a storm adds: extinction per metre so that visibility falls to a kilometre — the
/// meteorological definition of a dust storm — at `storm` 1 (Koschmieder: 3.912 / visibility).
pub fn storm_extinction(storm: f32) -> f32 {
    3.912 / 1000.0 * storm * storm
}

/// Henyey–Greenstein phase function: the share of light haze scatters per steradian at angle `cos`.
pub fn henyey_greenstein(cos: f32, g: f32) -> f32 {
    (1.0 - g * g) / (4.0 * PI * (1.0 + g * g - 2.0 * g * cos).powf(1.5))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{WaveParams, wave_spectrum};

    fn field(w: u32, h: u32, f: impl Fn(u32, u32) -> f32 + Sync) -> Heightfield {
        let mut hf = Heightfield::new(w, h, 32, 0).expect("hf");
        hf.fill_with(f);
        hf
    }

    fn scene<'a>(height: &'a Heightfield, wind: f32) -> Scene<'a> {
        Scene {
            height,
            extent_m: [640.0, 640.0],
            wind: [270.0, wind],
            sea: None,
            waves: None,
            water: None,
            falls: &[],
            vents: &[],
            sand: None,
        }
    }

    /// The column climbs to the height its ash rate gives, whatever its speed.
    #[test]
    fn smoke_reaches_the_plume_height() {
        let h = Heightfield::new(32, 32, 32, 0).expect("field");
        for (ash, rise) in [(10.0, 5.0), (1000.0, 10.0), (1e6, 40.0)] {
            let mut fx = Effects::default();
            (fx.smoke.amount, fx.smoke.ash_kg_s, fx.smoke.rise_mps) = (1.0, ash, rise);
            let e = &plan(
                &fx,
                &Scene {
                    height: &h,
                    extent_m: [1000.0, 1000.0],
                    wind: [270.0, 5.0],
                    sea: None,
                    waves: None,
                    water: None,
                    falls: &[],
                    vents: &[([500.0, 500.0], 30.0)],
                    sand: None,
                },
            )
            .expect("plan")[0];
            // Launched at the drift speed, it keeps it: height = drift · life.
            let climbed = -G * e.gravity / e.drag_per_s * e.life_s;
            let top = plume_height_m(ash as f32);
            assert!(
                (climbed / top - 1.0).abs() < 0.01,
                "{ash} kg/s: {climbed} of {top}"
            );
            assert!(e.rate_per_s * e.life_s <= 401.0);
        }
    }

    #[test]
    fn presets_are_whole_and_only_off_does_nothing() {
        for (name, _, set) in PRESETS {
            let fx = Effects::preset(name)
                .unwrap_or_else(|| panic!("{name}: a property it sets does not exist"));
            assert_eq!(fx.validate(), Ok(()), "{name}");
            assert_eq!(fx == Effects::default(), set.is_empty(), "{name}");
            assert_eq!(fx.placed(), *name != "off", "{name}");
        }
        assert!(Effects::preset("no such").is_none());
    }

    #[test]
    fn defaults_are_off_valid_and_every_property_is_reachable() {
        let mut fx = Effects::default();
        fx.validate().expect("valid");
        assert!(Effects::fields().count() > 40);
        for f in Effects::fields() {
            assert_eq!(
                fx.slot(f.group, f.key).copied(),
                Some(f.default),
                "{}.{}",
                f.group,
                f.key
            );
            assert!((f.min..=f.max).contains(&f.default) && f.step > 0.0 && !f.help.is_empty());
        }
        // One value out of range is named.
        *fx.slot("water", "mist").expect("mist") = 9.0;
        assert!(fx.validate().expect_err("range").contains("water.mist"));
        // Old projects and partial documents read as the defaults.
        let part: Effects = serde_json::from_str(r#"{"dust":{"sand":1}}"#).expect("partial");
        assert_eq!((part.dust.sand, part.dust.grain_um), (1.0, 200.0));
        let back: Effects =
            serde_json::from_value(serde_json::to_value(&part).expect("v")).expect("back");
        assert_eq!(back, part);
        // Off: a world with everything in it gets no emitter.
        let h = field(64, 64, |_, _| 0.0);
        assert!(
            plan(&Effects::default(), &scene(&h, 30.0))
                .expect("plan")
                .is_empty()
        );
    }

    #[test]
    fn sand_moves_only_above_the_measured_threshold() {
        // The easiest grains to move are about 75–100 µm (Kok et al. 2012, fig. 2.2).
        let easiest = (20..=500).min_by(|a, b| {
            threshold_friction_velocity(*a as f32 * 1e-6)
                .total_cmp(&threshold_friction_velocity(*b as f32 * 1e-6))
        });
        assert!(
            easiest.is_some_and(|d| (70..=110).contains(&d)),
            "{easiest:?} µm"
        );
        let t = threshold_friction_velocity(200e-6);
        assert!((0.2..0.32).contains(&t), "{t}");
        assert_eq!(sand_flux(t, t), 0.0);
        assert!(sand_flux(2.0 * t, t) > sand_flux(1.2 * t, t));
        // Stokes: a 20 µm grain falls a few centimetres a second.
        assert!((0.02..0.05).contains(&settling_speed(20e-6)));
        let h = field(64, 64, |_, _| 0.0);
        let mut fx = Effects::default();
        (fx.dust.sand, fx.dust.dust) = (1.0, 1.0);
        assert!(plan(&fx, &scene(&h, 3.0)).expect("calm").is_empty());
        let windy = plan(&fx, &scene(&h, 12.0)).expect("windy");
        assert!(!windy.is_empty() && windy.len() <= 2 * fx.dust.emitters as usize);
        // A westerly carries it east.
        assert!(
            windy
                .iter()
                .all(|e| (e.heading_deg - 90.0).abs() < 1.0 && e.wind_mps[0] > 0.0)
        );
        // Never from water, cliffs or where the sand layer says there is none.
        let wet = field(64, 64, |x, _| if x < 32 { 1.0 } else { 0.0 });
        let sand = field(64, 64, |_, y| if y < 32 { 1.0 } else { 0.0 });
        let sc = Scene {
            water: Some(&wet),
            sand: Some(&sand),
            ..scene(&h, 12.0)
        };
        let some = plan(&fx, &sc).expect("masked");
        assert!(!some.is_empty() && some.iter().all(|e| e.at[0] > 320.0 && e.at[1] < 320.0));
        let cliff = field(64, 64, |x, _| x as f32 * 20.0);
        assert!(plan(&fx, &scene(&cliff, 12.0)).expect("cliff").is_empty());
    }

    #[test]
    fn surf_bursts_where_deep_water_meets_land_not_on_the_beach() {
        // Sea west, land east; the southern half drops straight to 20 m, the northern shelves gently.
        let depth = field(64, 64, |x, y| {
            if x >= 32 {
                0.0
            } else if y < 32 {
                20.0
            } else {
                (32 - x) as f32 * 0.1
            }
        });
        let ground = field(64, 64, |x, y| if x >= 32 { 5.0 } else { -depth.get(x, y) });
        let open = field(64, 64, |x, _| if x < 32 { 1.0 } else { 0.0 });
        let waves = wave_spectrum(&WaveParams {
            wind_speed_mps: 15.0,
            fetch_km: None,
            wind_azimuth_deg: 270.0,
        })
        .expect("sea");
        let mut fx = Effects::default();
        fx.water.surf = 1.0;
        let sc = Scene {
            sea: Some((&depth, &open, 0.0)),
            waves: Some(&waves),
            ..scene(&ground, 15.0)
        };
        let e = plan(&fx, &sc).expect("surf");
        assert!(
            !e.is_empty()
                && e.iter()
                    .all(|e| e.kind == EmitterKind::Surf && e.at[1] < 330.0),
            "{e:?}"
        );
        let b = &e[0];
        // At the waterline, thrown back to sea, a burst a wave period, as high as asked.
        assert!(
            (b.at[0] - 320.0).abs() < 1.0
                && b.at[2].abs() < 0.01
                && (b.heading_deg - 270.0).abs() < 1.0
        );
        assert_eq!(b.burst_s, waves.peak_period_s);
        let high = b.speed_mps[1].powi(2) / (2.0 * G);
        assert!(
            (high - 2.0 * waves.significant_height_m).abs() < 0.05 * high,
            "{high}"
        );
    }

    #[test]
    fn falls_make_mist_and_spray_at_their_foot_and_vents_make_smoke() {
        let h = field(64, 64, |_, y| if y > 32 { 80.0 } else { 0.0 });
        let fall = [FallSheet {
            lip: [320.0, 330.0, 80.0],
            base: [320.0, 320.0, 0.0],
            width_m: 12.0,
        }];
        let vents = [([100.0, 500.0], 30.0)];
        let mut fx = Effects::default();
        (fx.water.mist, fx.water.spray, fx.smoke.amount) = (1.0, 1.0, 1.0);
        let e = plan(
            &fx,
            &Scene {
                falls: &fall,
                vents: &vents,
                ..scene(&h, 5.0)
            },
        )
        .expect("plan");
        let kinds: Vec<_> = e.iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            [EmitterKind::Mist, EmitterKind::Spray, EmitterKind::Smoke]
        );
        // The mist sits where the jet lands and heads downstream (south).
        assert!(e[0].at[1] < 325.0 && e[0].at[2] == 0.0 && (e[0].heading_deg - 180.0).abs() < 1.0);
        assert!(e[1].gravity == 1.0 && e[0].gravity == 0.0);
        assert_eq!(e[2].at, [100.0, 500.0, 80.0]);
        // Mastin's relation at 1 000 kg/s.
        assert!(
            (plume_height_m(1000.0) - 1606.0).abs() < 10.0,
            "{}",
            plume_height_m(1000.0)
        );
    }

    #[test]
    fn dust_settles_on_flat_sheltered_ground() {
        // A ridge across a westerly on a plain.
        let h = field(64, 64, |x, _| {
            60.0 * (-((x as f32 - 32.0) / 5.0).powi(2)).exp()
        });
        let d = dust_deposit(&h, [10.0, 10.0], 270.0, 200.0).expect("deposit");
        let (plain, face, crest) = (d.get(4, 32), d.get(28, 32), d.get(32, 32));
        assert!(
            plain > 0.5 && face < 0.05 && crest < plain,
            "{plain} {face} {crest}"
        );
        assert!((0..64).all(|x| (0.0..=1.0).contains(&d.get(x, 10))));
    }

    #[test]
    fn lava_runs_downhill_and_cools_to_red_then_dark() {
        let ground = field(32, 32, |x, _| 100.0 - x as f32);
        let lava = field(32, 32, |x, _| if x < 20 { 3.0 } else { 0.0 });
        let heat = field(32, 32, |x, _| if x < 10 { 1.0 } else { 0.0 });
        let m =
            lava_flow_map(&ground, &lava, &heat, [10.0, 10.0], 2600.0, 100.0, 4.0).expect("lava");
        let px = |x: usize, y: usize| &m.rgba[(y * 32 + x) * 4..][..4];
        assert!(
            px(5, 5)[0] == 255 && px(5, 5)[1] == 128 && px(5, 5)[2] == 255,
            "{:?}",
            px(5, 5)
        );
        assert!(
            px(15, 5)[0] == 128 && px(15, 5)[3] == 255,
            "frozen lava stands: {:?}",
            px(15, 5)
        );
        assert_eq!(px(25, 5)[3], 0);
        assert!(
            lava_flow_map(
                &ground,
                &field(32, 32, |_, _| 0.0),
                &heat,
                [10.0, 10.0],
                2600.0,
                100.0,
                4.0
            )
            .is_none()
        );
        let (hot, warm) = (blackbody(1400.0), blackbody(1000.0));
        let lum = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        assert!((lum(hot) - 1.0).abs() < 0.15, "{hot:?}");
        assert!(
            lum(warm) < 0.05 * lum(hot) && warm[1] / warm[0] < hot[1] / hot[0],
            "{warm:?}"
        );
    }

    #[test]
    fn the_phase_function_conserves_light() {
        for g in [0.0, 0.7, 0.9] {
            let n = 20_000;
            let sum: f32 = (0..n)
                .map(|i| {
                    let c = -1.0 + (i as f32 + 0.5) * 2.0 / n as f32;
                    henyey_greenstein(c, g) * 2.0 * PI * 2.0 / n as f32
                })
                .sum();
            assert!((sum - 1.0).abs() < 0.01, "g {g}: {sum}");
        }
        assert!((storm_extinction(1.0) * 1000.0 - 3.912).abs() < 1e-3);
    }
}

//! Tileable detail maps for a material layer: a seeded, periodic value-noise relief baked into
//! an albedo tile (the layer's colour with its variation) and a tangent-space normal tile, both
//! wrapping seamlessly so an engine can repeat them every `tile_m` metres. The same relief is
//! what the macro maps (`bake_maps_with`, the GLB) carry, sampled by world position, so the
//! viewport, the exports and the engines agree on where the grain lies.
//!
//! ponytail: one procedural look (fractal value noise on a wrapped lattice); texture-library
//! swatches plug in later by replacing the tile, not the plumbing.

use jd_types::{JdError, JdResult};
use serde::{Deserialize, Serialize};

/// The detail of one material layer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Detail {
    /// Metres per repeat of the tile.
    pub tile_m: f32,
    /// Normal-map strength 0..1 (0 = flat).
    pub bump: f32,
    /// Albedo variation 0..1 (0 = the flat colour).
    pub contrast: f32,
    /// Noise seed.
    pub seed: u64,
    /// Tile side in pixels (power of two is kindest to engines).
    pub px: u32,
}

impl Default for Detail {
    fn default() -> Self {
        Detail {
            tile_m: 8.0,
            bump: 0.5,
            contrast: 0.3,
            seed: 0,
            px: 512,
        }
    }
}

impl Detail {
    /// Range checks, naming layer `k` in the error.
    pub fn validate(&self, k: usize) -> JdResult<()> {
        if !(self.tile_m.is_finite() && self.tile_m > 0.0) {
            return Err(JdError::invalid(
                "materials",
                format!("layer {k}: detail.tile_m must be positive metres"),
            ));
        }
        if !(0.0..=1.0).contains(&self.bump) || !(0.0..=1.0).contains(&self.contrast) {
            return Err(JdError::invalid(
                "materials",
                format!("layer {k}: detail.bump and detail.contrast must be within 0..=1"),
            ));
        }
        if !(16..=2048).contains(&self.px) {
            return Err(JdError::invalid(
                "materials",
                format!("layer {k}: detail.px must be within 16..=2048"),
            ));
        }
        Ok(())
    }
}

fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Lattice value in 0..1 at integer cell (i, j) of a `period`-cell torus.
fn lattice(seed: u64, period: u32, i: i64, j: i64) -> f32 {
    let p = period as i64;
    let (i, j) = (i.rem_euclid(p) as u64, j.rem_euclid(p) as u64);
    let h = mix(seed ^ mix(i.wrapping_mul(73_856_093) ^ j.wrapping_mul(19_349_663)));
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// Periodic value noise in 0..1 at (u, v) in tile units (one tile = `period` cells).
fn periodic_noise(seed: u64, period: u32, u: f32, v: f32) -> f32 {
    let (x, y) = (u * period as f32, v * period as f32);
    let (x0, y0) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (tx, ty) = (ease(x - x0), ease(y - y0));
    let (i, j) = (x0 as i64, y0 as i64);
    let l = |di: i64, dj: i64| lattice(seed, period, i + di, j + dj);
    let a = l(0, 0) + (l(1, 0) - l(0, 0)) * tx;
    let b = l(0, 1) + (l(1, 1) - l(0, 1)) * tx;
    a + (b - a) * ty
}

/// The tile's relief in 0..1 at (u, v) in tile units: four octaves, periods 8, 16, 32, 64 cells
/// per tile, so every octave wraps and the tile is seamless by construction.
pub fn relief(seed: u64, u: f32, v: f32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut total = 0.0;
    for (k, period) in [8u32, 16, 32, 64].iter().enumerate() {
        sum += amp
            * periodic_noise(
                seed.wrapping_add(k as u64 * 0x9E37),
                *period,
                u.rem_euclid(1.0),
                v.rem_euclid(1.0),
            );
        total += amp;
        amp *= 0.5;
    }
    sum / total
}

/// A baked tile: PNG bytes of the albedo (sRGB) and the tangent-space normal, `px` square, and
/// the same set channel-packed for each engine ([`Packs`]).
#[derive(Debug, Clone)]
pub struct DetailTile {
    /// The colour tile, sRGB PNG.
    pub albedo: Vec<u8>,
    /// The tangent-space normal tile (OpenGL, +Y up), PNG.
    pub normal: Vec<u8>,
    /// The relief, 8-bit grey PNG (128 = the mean surface): displacement and parallax.
    pub height: Vec<u8>,
    /// The channel packs, when asked for (exports): encoding them costs four more PNGs per tile.
    pub packs: Option<Packs>,
    /// Tile side, pixels.
    pub px: u32,
    /// Metres per repeat.
    pub tile_m: f32,
}

/// A texture set's maps channel-packed the ways engines read them (PNG bytes, `px` square):
/// Terrain3D's two files (albedo + height, normal + roughness), Unity's TerrainLayer mask map
/// (URP/HDRP Terrain Lit: R metallic, G ambient occlusion, B height, A smoothness — height-based
/// blending reads B) and Unreal's ORM (R ambient occlusion, G roughness, B metallic). All but the
/// albedo's colour are linear data.
#[derive(Debug, Clone)]
pub struct Packs {
    /// RGB albedo (sRGB), A height.
    pub albedo_height: Vec<u8>,
    /// RGB normal (OpenGL), A roughness.
    pub normal_roughness: Vec<u8>,
    /// Unity mask map: R metallic, G AO, B height, A smoothness (1 − roughness).
    pub unity_mask: Vec<u8>,
    /// Unreal ORM: R AO, G roughness, B metallic.
    pub unreal_orm: Vec<u8>,
}

/// The maps of a set at `n`², 0..255: albedo and normal RGB, height (128 = the mean surface),
/// roughness, ambient occlusion (255 = open), metallic.
struct Channels<'a> {
    albedo: &'a [u8],
    normal: &'a [u8],
    height: &'a [u8],
    roughness: &'a [u8],
    ao: &'a [u8],
    metallic: &'a [u8],
}

fn pack(n: u32, c: &Channels<'_>) -> JdResult<Packs> {
    let texels = (n * n) as usize;
    let rgba = |f: &dyn Fn(usize) -> [u8; 4]| -> JdResult<Vec<u8>> {
        let raw: Vec<u8> = (0..texels).flat_map(f).collect();
        encode(&raw, [n, n], image::ExtendedColorType::Rgba8)
    };
    Ok(Packs {
        albedo_height: rgba(&|i| {
            [
                c.albedo[i * 3],
                c.albedo[i * 3 + 1],
                c.albedo[i * 3 + 2],
                c.height[i],
            ]
        })?,
        normal_roughness: rgba(&|i| {
            [
                c.normal[i * 3],
                c.normal[i * 3 + 1],
                c.normal[i * 3 + 2],
                c.roughness[i],
            ]
        })?,
        unity_mask: rgba(&|i| [c.metallic[i], c.ao[i], c.height[i], 255 - c.roughness[i]])?,
        unreal_orm: encode(
            &(0..texels)
                .flat_map(|i| [c.ao[i], c.roughness[i], c.metallic[i]])
                .collect::<Vec<_>>(),
            [n, n],
            image::ExtendedColorType::Rgb8,
        )?,
    })
}

/// Bake the albedo and normal tiles for `d` in the layer's colour (sRGB 0..1) and roughness, with
/// the [`Packs`] when `with_packs`: the relief is the packs' height, AO open, metallic 0.
pub fn bake_detail(
    d: &Detail,
    albedo: [f32; 3],
    roughness: f32,
    with_packs: bool,
) -> JdResult<DetailTile> {
    d.validate(0)?;
    let n = d.px;
    let mut alb = Vec::with_capacity((n * n * 3) as usize);
    let mut nrm = Vec::with_capacity((n * n * 3) as usize);
    let mut height = Vec::with_capacity((n * n) as usize);
    let step = 1.0 / n as f32;
    for j in 0..n {
        for i in 0..n {
            let (u, v) = ((i as f32 + 0.5) * step, (j as f32 + 0.5) * step);
            let r = relief(d.seed, u, v);
            height.push((r.clamp(0.0, 1.0) * 255.0).round() as u8);
            // Albedo: the colour, darkened and lightened by the relief around its mean.
            let f = 1.0 + d.contrast * (r - 0.5) * 2.0;
            for c in albedo {
                alb.push(((c * f).clamp(0.0, 1.0) * 255.0).round() as u8);
            }
            // Normal: finite differences on the wrapped tile; `bump` scales the slope.
            let dx = (relief(d.seed, u + step, v) - relief(d.seed, u - step, v)) / (2.0 * step);
            let dy = (relief(d.seed, u, v + step) - relief(d.seed, u, v - step)) / (2.0 * step);
            let s = d.bump * 0.25;
            let (nx, ny, nz) = (-dx * s, -dy * s, 1.0f32);
            let len = (nx * nx + ny * ny + nz * nz).sqrt();
            for c in [nx / len, ny / len, nz / len] {
                nrm.push(((c * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8);
            }
        }
    }
    let texels = (n * n) as usize;
    let rough = vec![(roughness.clamp(0.0, 1.0) * 255.0).round() as u8; texels];
    let packs = with_packs
        .then(|| {
            pack(
                n,
                &Channels {
                    albedo: &alb,
                    normal: &nrm,
                    height: &height,
                    roughness: &rough,
                    ao: &vec![255; texels],
                    metallic: &vec![0; texels],
                },
            )
        })
        .transpose()?;
    Ok(DetailTile {
        albedo: png(&alb, n)?,
        normal: png(&nrm, n)?,
        height: encode(&height, [n, n], image::ExtendedColorType::L8)?,
        packs,
        px: n,
        tile_m: d.tile_m,
    })
}

fn png(rgb: &[u8], n: u32) -> JdResult<Vec<u8>> {
    encode(rgb, [n, n], image::ExtendedColorType::Rgb8)
}

/// PNG bytes of `raw` pixels, `[width, height]`.
pub(crate) fn encode(
    raw: &[u8],
    [w, h]: [u32; 2],
    kind: image::ExtendedColorType,
) -> JdResult<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::write_buffer_with_format(&mut out, raw, w, h, kind, image::ImageFormat::Png).map_err(
        |e| {
            JdError::new(
                jd_types::ErrorCode::E_INTERNAL,
                format!("PNG encode failed: {e}"),
            )
        },
    )?;
    Ok(out.into_inner())
}

/// An image texture set for a material layer: a tileable albedo (sRGB) and optionally a
/// tangent-space normal (OpenGL, +Y up), height, roughness, ambient occlusion and metallic map,
/// repeated every `tile_m` metres — World Creator's texture sets. It feeds the same [`DetailTile`]
/// path as the procedural grain, packed per engine ([`Packs`]).
#[derive(Debug, Clone)]
pub struct TextureSet {
    /// Albedo, sRGB.
    pub albedo: image::RgbImage,
    /// Tangent-space normal (OpenGL, +Y up), or None for a flat tile.
    pub normal: Option<image::RgbImage>,
    /// Height (mid-grey = the mean surface): drives engines' height-based blending.
    pub height: Option<image::GrayImage>,
    /// Roughness (0 smooth … 1 rough); None = the layer's roughness everywhere.
    pub roughness: Option<image::GrayImage>,
    /// Ambient occlusion (white = open); None = open.
    pub ao: Option<image::GrayImage>,
    /// Metallic; None = 0.
    pub metallic: Option<image::GrayImage>,
    /// Metres per repeat.
    pub tile_m: f32,
    /// Exported tile side in pixels (the images are resampled to it).
    pub px: u32,
}

/// How a layer's tile hides its repetition (Terrain3D's detiling and macro variation, projection on
/// cliffs), for the viewport and the generated Unreal material; all off by default. Blender gets
/// unique baked maps (nothing repeats); Unity's terrain shaders need a custom shader for these.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Tiling {
    /// 0..1: blend two offset copies of the tile picked by slow noise (Inigo Quilez's texture
    /// repetition, technique 3) — offsets, not rotations, so the normals stay valid.
    pub detile: f32,
    /// 0..1: large-scale colour variation over the tile (±25 % brightness at 1).
    pub macro_variation: f32,
    /// Size of that variation, metres (0 = 50 × the tile).
    pub macro_m: f32,
    /// Project the tile from the sides on steep ground (tri-planar), so cliffs are not stretched.
    pub cliff: bool,
}

impl Tiling {
    /// In range.
    pub fn validate(&self) -> JdResult<()> {
        if !(0.0..=1.0).contains(&self.detile) || !(0.0..=1.0).contains(&self.macro_variation) {
            return Err(JdError::invalid(
                "tiling",
                "detile and macro_variation must be within 0..1",
            ));
        }
        if !(self.macro_m >= 0.0 && self.macro_m.is_finite()) {
            return Err(JdError::invalid("tiling.macro_m", "must be finite and ≥ 0"));
        }
        Ok(())
    }
}

/// The files of a [`TextureSet`]: albedo required, the rest optional.
#[derive(Debug, Clone, Copy)]
pub struct TextureFiles<'a> {
    /// Albedo (sRGB).
    pub albedo: &'a std::path::Path,
    /// Tangent-space normal.
    pub normal: Option<&'a std::path::Path>,
    /// The normal is DirectX (−Y: Unreal, 3ds Max, CryEngine): its green is flipped on load.
    pub normal_directx: bool,
    /// Height.
    pub height: Option<&'a std::path::Path>,
    /// Roughness.
    pub roughness: Option<&'a std::path::Path>,
    /// Ambient occlusion.
    pub ao: Option<&'a std::path::Path>,
    /// Metallic.
    pub metallic: Option<&'a std::path::Path>,
    /// The roughness file holds smoothness (Unity's convention): inverted on load.
    pub smoothness: bool,
    /// No height file: derive height from the albedo's luminance, stretched to the full range
    /// (Terrain3D's packer does the same) — a rough stand-in for height-based blending.
    pub height_from_albedo: bool,
}

impl TextureSet {
    /// Load the images (any format the `image` crate reads) and validate.
    pub fn load(files: TextureFiles<'_>, tile_m: f32, px: u32) -> JdResult<Self> {
        let open = |path: &std::path::Path| {
            image::open(path).map_err(|e| {
                JdError::new(jd_types::ErrorCode::E_FORMAT_CORRUPT, format!("texture {}: {e}", path.display()))
                    .next("Texture sets are image files in the project's assets/ (import them with project.import_asset).")
            })
        };
        let grey =
            |p: Option<&std::path::Path>| p.map(|p| open(p).map(|i| i.into_luma8())).transpose();
        let mut normal = files
            .normal
            .map(|p| open(p).map(|i| i.into_rgb8()))
            .transpose()?;
        if files.normal_directx
            && let Some(n) = normal.as_mut()
        {
            for px in n.pixels_mut() {
                px.0[1] = 255 - px.0[1];
            }
        }
        let albedo = open(files.albedo)?.into_rgb8();
        if files.smoothness && files.roughness.is_none() {
            return Err(JdError::invalid(
                "texture.smoothness",
                "says the roughness file holds smoothness, but no roughness file is given",
            ));
        }
        let mut roughness = grey(files.roughness)?;
        if files.smoothness
            && let Some(r) = roughness.as_mut()
        {
            for px in r.pixels_mut() {
                px.0[0] = 255 - px.0[0];
            }
        }
        let height = match grey(files.height)? {
            Some(h) => Some(h),
            None if files.height_from_albedo => {
                let l = image::DynamicImage::ImageRgb8(albedo.clone()).into_luma8();
                let (lo, hi) = l
                    .pixels()
                    .fold((255u8, 0u8), |(lo, hi), p| (lo.min(p.0[0]), hi.max(p.0[0])));
                // A flat albedo has no relief: mid height, the mean surface.
                let span = f32::from(hi - lo);
                Some(image::GrayImage::from_fn(l.width(), l.height(), |x, y| {
                    image::Luma([if span == 0.0 {
                        128
                    } else {
                        ((f32::from(l.get_pixel(x, y).0[0] - lo) / span) * 255.0).round() as u8
                    }])
                }))
            }
            None => None,
        };
        let set = Self {
            albedo,
            normal,
            height,
            roughness,
            ao: grey(files.ao)?,
            metallic: grey(files.metallic)?,
            tile_m,
            px,
        };
        set.validate()?;
        Ok(set)
    }

    /// Positive repeat, a usable tile size, non-empty images.
    pub fn validate(&self) -> JdResult<()> {
        if !(self.tile_m > 0.0 && self.tile_m.is_finite()) {
            return Err(JdError::invalid("texture.tile_m", "must be positive"));
        }
        if !(16..=4096).contains(&self.px) {
            return Err(JdError::invalid("texture.px", "must be within 16..=4096"));
        }
        if self.albedo.width() == 0
            || self.albedo.height() == 0
            || self
                .normal
                .as_ref()
                .is_some_and(|n| n.width() == 0 || n.height() == 0)
            || [&self.height, &self.roughness, &self.ao, &self.metallic]
                .iter()
                .any(|g| {
                    g.as_ref()
                        .is_some_and(|g| g.width() == 0 || g.height() == 0)
                })
        {
            return Err(JdError::invalid("texture", "images must not be empty"));
        }
        Ok(())
    }

    /// The albedo texel under a world position (nearest, wrapping every `tile_m`), sRGB 0..1.
    pub fn albedo_at(&self, x_m: f64, z_m: f64) -> [f32; 3] {
        let (w, h) = (self.albedo.width(), self.albedo.height());
        let u = (x_m / f64::from(self.tile_m)).rem_euclid(1.0);
        let v = (z_m / f64::from(self.tile_m)).rem_euclid(1.0);
        let px = self.albedo.get_pixel(
            ((u * f64::from(w)) as u32).min(w - 1),
            ((v * f64::from(h)) as u32).min(h - 1),
        );
        [
            f32::from(px[0]) / 255.0,
            f32::from(px[1]) / 255.0,
            f32::from(px[2]) / 255.0,
        ]
    }

    /// The set as an exportable tile at `px`, with its packs when `with_packs`: a flat normal,
    /// mid height, the layer's `roughness`, open AO and no metal where a map was not given.
    pub fn tile(&self, roughness: f32, with_packs: bool) -> JdResult<DetailTile> {
        self.validate()?;
        let n = self.px;
        let fit = image::imageops::FilterType::Triangle;
        let alb = image::imageops::resize(&self.albedo, n, n, fit);
        let nrm = match &self.normal {
            Some(img) => image::imageops::resize(img, n, n, fit).into_raw(),
            None => [128u8, 128, 255].repeat((n * n) as usize),
        };
        let grey = |img: &Option<image::GrayImage>, or: u8| match img {
            Some(i) => image::imageops::resize(i, n, n, fit).into_raw(),
            None => vec![or; (n * n) as usize],
        };
        let height = grey(&self.height, 128);
        let packs = with_packs
            .then(|| {
                pack(
                    n,
                    &Channels {
                        albedo: alb.as_raw(),
                        normal: &nrm,
                        height: &height,
                        roughness: &grey(
                            &self.roughness,
                            (roughness.clamp(0.0, 1.0) * 255.0).round() as u8,
                        ),
                        ao: &grey(&self.ao, 255),
                        metallic: &grey(&self.metallic, 0),
                    },
                )
            })
            .transpose()?;
        Ok(DetailTile {
            albedo: png(alb.as_raw(), n)?,
            normal: png(&nrm, n)?,
            height: encode(&height, [n, n], image::ExtendedColorType::L8)?,
            packs,
            px: n,
            tile_m: self.tile_m,
        })
    }
}

/// The relief's slope at a world position, in tile units per tile, for the macro bakes:
/// `(dr/du, dr/dv)` and the relief itself.
pub fn relief_at_world(d: &Detail, x_m: f64, z_m: f64) -> (f32, f32, f32) {
    let (u, v) = (
        (x_m / d.tile_m as f64) as f32,
        (z_m / d.tile_m as f64) as f32,
    );
    let e = 1.0 / 256.0;
    let r = relief(d.seed, u, v);
    let du = (relief(d.seed, u + e, v) - relief(d.seed, u - e, v)) / (2.0 * e);
    let dv = (relief(d.seed, u, v + e) - relief(d.seed, u, v - e)) / (2.0 * e);
    (r, du, dv)
}

/// [`palette`] of an image file (any format the `image` crate reads).
pub fn palette_file(path: &std::path::Path, k: usize) -> JdResult<Vec<([f32; 3], f32)>> {
    let img = image::open(path).map_err(|e| {
        JdError::new(
            jd_types::ErrorCode::E_FORMAT_CORRUPT,
            format!("image {}: {e}", path.display()),
        )
    })?;
    palette(&img.into_rgb8(), k)
}

/// The `k` dominant colours of an image, dark to light (sRGB 0..1) — a palette from a photograph
/// (Gaea's Synth): k-means on a downsampled copy (≤ 128 px a side), seeded at the image's
/// luminance quantiles so the result is the same every time. Returns `(colour, share of pixels)`.
pub fn palette(img: &image::RgbImage, k: usize) -> JdResult<Vec<([f32; 3], f32)>> {
    if !(2..=16).contains(&k) || img.width() == 0 || img.height() == 0 {
        return Err(JdError::invalid(
            "colors",
            "2..=16 colours from a non-empty image",
        ));
    }
    let small = image::imageops::thumbnail(img, img.width().min(128), img.height().min(128));
    let px: Vec<[f32; 3]> = small
        .pixels()
        .map(|p| p.0.map(|c| f32::from(c) / 255.0))
        .collect();
    let lum = |c: &[f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let mut by_lum = px.clone();
    by_lum.sort_by(|a, b| lum(a).total_cmp(&lum(b)));
    let mut centres: Vec<[f32; 3]> = (0..k)
        .map(|i| by_lum[((2 * i + 1) * by_lum.len()) / (2 * k)])
        .collect();
    let mut count = vec![0usize; k];
    for _ in 0..20 {
        let mut sum = vec![[0.0f32; 3]; k];
        count.iter_mut().for_each(|c| *c = 0);
        for p in &px {
            let d = |c: &[f32; 3]| (0..3).map(|j| (p[j] - c[j]).powi(2)).sum::<f32>();
            let best = (0..k)
                .min_by(|&a, &b| d(&centres[a]).total_cmp(&d(&centres[b])))
                .unwrap_or(0);
            count[best] += 1;
            for j in 0..3 {
                sum[best][j] += p[j];
            }
        }
        for i in 0..k {
            if count[i] > 0 {
                centres[i] = sum[i].map(|v| v / count[i] as f32);
            }
        }
    }
    let mut out: Vec<([f32; 3], f32)> = centres
        .into_iter()
        .zip(count)
        .filter(|(_, n)| *n > 0)
        .map(|(c, n)| (c, n as f32 / px.len() as f32))
        .collect();
    out.sort_by(|a, b| lum(&a.0).total_cmp(&lum(&b.0)));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_palette_finds_a_photos_dominant_colours_dark_to_light() {
        // A third dark green, two thirds sandy: two colours, in that order and share.
        let img = image::RgbImage::from_fn(90, 30, |x, _| {
            if x < 30 {
                image::Rgb([40, 80, 30])
            } else {
                image::Rgb([210, 180, 130])
            }
        });
        let p = palette(&img, 2).expect("palette");
        assert_eq!(p.len(), 2);
        let close = |a: [f32; 3], b: [u8; 3]| {
            a.iter()
                .zip(b)
                .all(|(x, y)| (x * 255.0 - f32::from(y)).abs() < 3.0)
        };
        assert!(
            close(p[0].0, [40, 80, 30]) && close(p[1].0, [210, 180, 130]),
            "{p:?}"
        );
        assert!((p[0].1 - 1.0 / 3.0).abs() < 0.03, "{}", p[0].1);
        assert_eq!(palette(&img, 2).expect("again"), p, "deterministic");
        assert!(palette(&img, 1).is_err());
    }

    #[test]
    fn a_texture_set_samples_by_world_position_and_exports_a_tile() {
        // Two columns: red on the west half of each repeat, blue on the east.
        let albedo = image::RgbImage::from_fn(2, 2, |x, _| {
            if x == 0 {
                image::Rgb([255, 0, 0])
            } else {
                image::Rgb([0, 0, 255])
            }
        });
        let set = TextureSet {
            albedo,
            normal: None,
            height: None,
            roughness: None,
            ao: None,
            metallic: None,
            tile_m: 10.0,
            px: 16,
        };
        assert_eq!(set.albedo_at(2.0, 3.0), [1.0, 0.0, 0.0]);
        assert_eq!(set.albedo_at(7.0, 3.0), [0.0, 0.0, 1.0]);
        assert_eq!(
            set.albedo_at(12.0, 3.0),
            [1.0, 0.0, 0.0],
            "wraps every tile_m"
        );
        let tile = set.tile(0.7, true).expect("tile");
        assert_eq!(tile.px, 16);
        let img = image::load_from_memory(&tile.albedo)
            .expect("png")
            .into_rgb8();
        assert_eq!((img.width(), img.height()), (16, 16));
        let nrm = image::load_from_memory(&tile.normal)
            .expect("png")
            .into_rgb8();
        assert_eq!(
            nrm.get_pixel(3, 3).0,
            [128, 128, 255],
            "flat normal when none is given"
        );
        assert!(
            TextureSet {
                px: 8,
                ..set.clone()
            }
            .tile(0.7, true)
            .is_err()
        );
    }

    #[test]
    fn a_set_packs_its_maps_the_ways_each_engine_reads_them() {
        // Four constant maps on disk, a DirectX normal: every pack puts each one where its engine
        // looks for it.
        let dir = tempfile::tempdir().expect("tmp");
        let save_grey = |name: &str, v: u8| {
            let p = dir.path().join(name);
            image::GrayImage::from_pixel(4, 4, image::Luma([v]))
                .save(&p)
                .expect("save");
            p
        };
        let albedo = dir.path().join("a.png");
        image::RgbImage::from_pixel(4, 4, image::Rgb([200, 150, 100]))
            .save(&albedo)
            .expect("save");
        let normal = dir.path().join("n.png");
        image::RgbImage::from_pixel(4, 4, image::Rgb([140, 100, 240]))
            .save(&normal)
            .expect("save");
        let (h, r, ao, m) = (
            save_grey("h.png", 90),
            save_grey("r.png", 60),
            save_grey("ao.png", 220),
            save_grey("m.png", 30),
        );
        let set = TextureSet::load(
            TextureFiles {
                albedo: &albedo,
                normal: Some(&normal),
                normal_directx: true,
                height: Some(&h),
                roughness: Some(&r),
                ao: Some(&ao),
                metallic: Some(&m),
                smoothness: false,
                height_from_albedo: false,
            },
            4.0,
            16,
        )
        .expect("load");
        let t = set.tile(0.5, true).expect("tile");
        let px = |bytes: &[u8]| {
            image::load_from_memory(bytes)
                .expect("png")
                .to_rgba8()
                .get_pixel(5, 5)
                .0
        };
        assert_eq!(
            px(&t.normal),
            [140, 155, 240, 255],
            "DirectX green flipped to OpenGL"
        );
        assert_eq!(
            px(&t.packs.as_ref().unwrap().albedo_height),
            [200, 150, 100, 90]
        );
        assert_eq!(
            px(&t.packs.as_ref().unwrap().normal_roughness),
            [140, 155, 240, 60]
        );
        assert_eq!(
            px(&t.packs.as_ref().unwrap().unity_mask),
            [30, 220, 90, 255 - 60],
            "R metallic, G AO, B height, A smoothness"
        );
        assert_eq!(
            px(&t.packs.as_ref().unwrap().unreal_orm),
            [220, 60, 30, 255],
            "R AO, G roughness, B metallic"
        );
        // Without the optional maps: mid height, the layer's roughness, open AO, no metal.
        let bare = TextureSet {
            height: None,
            roughness: None,
            ao: None,
            metallic: None,
            ..set
        };
        let t = bare.tile(0.4, true).expect("tile");
        assert_eq!(
            px(&t.packs.as_ref().unwrap().unity_mask),
            [0, 255, 128, 255 - 102]
        );
        assert_eq!(
            px(&t.packs.as_ref().unwrap().unreal_orm),
            [255, 102, 0, 255]
        );
        // The procedural grain packs its relief as the height.
        let d = Detail {
            px: 32,
            ..Default::default()
        };
        let g = bake_detail(&d, [0.5, 0.4, 0.3], 0.8, true).expect("bake");
        let mask = image::load_from_memory(&g.packs.as_ref().unwrap().unity_mask)
            .expect("png")
            .to_rgba8();
        let (lo, hi) = mask
            .pixels()
            .fold((255u8, 0u8), |(lo, hi), p| (lo.min(p.0[2]), hi.max(p.0[2])));
        assert!(hi > lo + 40, "the relief varies the height: {lo}..{hi}");
        assert!(mask.pixels().all(|p| p.0[3] == 255 - 204 && p.0[0] == 0));
        // Smoothness inverted to roughness; a height derived from a two-tone albedo spans 0..255.
        let two = dir.path().join("two.png");
        image::RgbImage::from_fn(4, 4, |x, _| {
            if x < 2 {
                image::Rgb([40, 40, 40])
            } else {
                image::Rgb([200, 200, 200])
            }
        })
        .save(&two)
        .expect("save");
        let set = TextureSet::load(
            TextureFiles {
                albedo: &two,
                normal: None,
                normal_directx: false,
                height: None,
                roughness: Some(&r),
                ao: None,
                metallic: None,
                smoothness: true,
                height_from_albedo: true,
            },
            4.0,
            16,
        )
        .expect("load");
        let h = set.height.as_ref().expect("derived height");
        assert_eq!((h.get_pixel(0, 0).0[0], h.get_pixel(3, 0).0[0]), (0, 255));
        assert_eq!(
            set.roughness.as_ref().expect("r").get_pixel(0, 0).0[0],
            255 - 60
        );
        // A flat albedo has no relief to derive: mid height. Smoothness without a file is refused.
        let flat = dir.path().join("flat.png");
        image::RgbImage::from_pixel(4, 4, image::Rgb([90, 90, 90]))
            .save(&flat)
            .expect("save");
        let files = TextureFiles {
            albedo: &flat,
            normal: None,
            normal_directx: false,
            height: None,
            roughness: None,
            ao: None,
            metallic: None,
            smoothness: false,
            height_from_albedo: true,
        };
        let set = TextureSet::load(files, 4.0, 16).expect("load");
        assert!(set.height.expect("h").pixels().all(|p| p.0[0] == 128));
        assert!(
            TextureSet::load(
                TextureFiles {
                    smoothness: true,
                    ..files
                },
                4.0,
                16
            )
            .is_err()
        );
    }

    #[test]
    fn the_tile_wraps_and_the_relief_varies() {
        let d = Detail {
            px: 64,
            ..Default::default()
        };
        let t = bake_detail(&d, [0.5, 0.4, 0.3], 0.8, true).unwrap();
        assert_eq!((t.px, t.tile_m), (64, 8.0));
        let img = image::load_from_memory(&t.albedo).unwrap().to_rgb8();
        assert_eq!(img.dimensions(), (64, 64));
        // Seamless: the relief at u and u+1 is identical, and the first and last columns are
        // neighbours (their difference is no larger than any interior neighbour pair's).
        for k in 0..16 {
            let v = k as f32 / 16.0;
            assert!((relief(7, 0.3, v) - relief(7, 1.3, v)).abs() < 1e-6);
        }
        let col = |x: u32| {
            (0..64)
                .map(|y| img.get_pixel(x, y).0[0] as i32)
                .collect::<Vec<_>>()
        };
        let seam: i32 = col(0)
            .iter()
            .zip(col(63))
            .map(|(a, b)| (a - b).abs())
            .max()
            .unwrap();
        let inner: i32 = col(31)
            .iter()
            .zip(col(32))
            .map(|(a, b)| (a - b).abs())
            .max()
            .unwrap();
        assert!(seam <= inner.max(4), "seam {seam} vs interior {inner}");
        let (lo, hi) = img
            .pixels()
            .fold((255u8, 0u8), |(lo, hi), p| (lo.min(p.0[0]), hi.max(p.0[0])));
        assert!(hi - lo > 20, "the albedo varies: {lo}..{hi}");
        // The normal tile points mostly out of the surface and is not flat.
        let nm = image::load_from_memory(&t.normal).unwrap().to_rgb8();
        let (zmin, xs) = nm.pixels().fold((255u8, 0u32), |(z, x), p| {
            (z.min(p.0[2]), x + (p.0[0] != 128) as u32)
        });
        assert!(zmin > 200 && xs > 1000, "z {zmin}, varied x {xs}");
        assert!(Detail { tile_m: 0.0, ..d }.validate(0).is_err());
        assert!(bake_detail(&Detail { bump: 2.0, ..d }, [0.0; 3], 0.8, false).is_err());
        // Determinism.
        assert_eq!(
            bake_detail(&d, [0.5, 0.4, 0.3], 0.8, true).unwrap().albedo,
            t.albedo
        );
    }
}

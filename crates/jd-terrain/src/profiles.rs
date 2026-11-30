//! Engine export profiles (`docs/research/formats-sdks.md` §7, interoperability matrix): one
//! call writes everything an engine's terrain importer wants — heightmap in its preferred
//! encoding and row order, one weightmap per mask at the matching resolution, and a README with
//! the exact import settings (Unity Terrain Height / Unreal Z scale) computed from the data.
//!
//! The engine-side steps are documented, and verified headlessly where an editor is installed
//! (`scripts/unity-import-check.sh` rebuilds the Terrain; `scripts/unreal-import-check.sh` imports
//! the textures and the glTF mesh — the Landscape actor has no scripting entry point); the
//! README still spells out the manual steps for the editor.
//!
//! ponytail: two profiles, PNG8 weightmaps, no resampling to Unreal's recommended sizes (a
//! warning instead); resampling and Unity splatmap packing come with the material graph.

use std::path::{Path, PathBuf};

use crate::Heightfield;
use crate::export::{ExportOptions, HeightmapFormat};
use jd_types::{JdError, JdResult};
use serde::{Deserialize, Serialize};

/// Target engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EngineProfile {
    /// Unity Terrain: RAW 16-bit little-endian, row 0 = south (no flip), Terrain Height = range.
    Unity,
    /// Unreal Landscape: PNG16, row 0 = north, Z scale = range_m × 100 / 512, 8-bit weightmaps.
    Unreal,
}

/// Engine-specific numbers the importer needs.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ProfileSettings {
    /// Lowest encoded height (metres) — the terrain's base offset.
    pub min_m: f32,
    /// Highest encoded height (metres).
    pub max_m: f32,
    /// Unity: Terrain Height in metres (max − min); place the terrain at y = min.
    pub unity_terrain_height_m: Option<f32>,
    /// Unreal: Landscape Z scale for this encoding (range × 100 / 512).
    pub unreal_z_scale: Option<f32>,
    /// Unreal: Z location in centimetres so mid-grey (32768) lands at (min + max) / 2.
    pub unreal_location_z_cm: Option<f32>,
}

/// What the profile wrote.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ProfileReport {
    /// Engine.
    pub profile: EngineProfile,
    /// Output directory.
    pub dir: PathBuf,
    /// Files written, relative to `dir`, in write order (heightmap, sidecar, weightmaps, README).
    pub files: Vec<String>,
    /// Heightmap size in pixels.
    pub size_px: [u32; 2],
    /// Import numbers.
    pub settings: ProfileSettings,
    /// Non-fatal notes (e.g. a size Unreal does not recommend).
    pub notes: Vec<String>,
    /// What the engine's material model cannot take from the material stack (empty without `materials`).
    #[serde(default)]
    pub loss: Vec<String>,
}

const UNREAL_SIZES: [u32; 7] = [127, 253, 505, 1009, 2017, 4033, 8129];

fn is_pow2_plus_1(n: u32) -> bool {
    n >= 33 && (n - 1).is_power_of_two()
}

/// A material layer to translate for an engine: a named weight (its mask) plus the look.
#[derive(Debug, Clone)]
pub struct ProfileMaterial<'a> {
    /// Layer name (file-safe); the weightmap is `weight_<name>.png`.
    pub name: String,
    /// 0..1 weight field at the heightmap's resolution; None = everywhere (cannot be a weightmap).
    pub mask: Option<&'a Heightfield>,
    /// Base colour, sRGB 0..1.
    pub albedo: [f32; 3],
    /// Roughness 0..1.
    pub roughness: f32,
    /// Emitted light, linear RGB 0..1 (black = none).
    pub emissive: [f32; 3],
    /// Tileable detail: written as `detail_<name>_albedo.png` / `detail_<name>_normal.png`
    /// with `tile_m` in the manifest.
    pub detail: Option<crate::detail::Detail>,
    /// Image texture set (exported as the layer's tile when there is no procedural detail).
    pub texture: Option<std::sync::Arc<crate::detail::TextureSet>>,
    /// How the tile hides its repetition (written to the manifest for the engines' materials).
    pub tiling: crate::detail::Tiling,
    /// Replace or multiply: a multiply layer's mask is `multiply_<name>.png`, not a weightmap.
    pub blend: crate::mesh::Blend,
}

/// Samples a block spans along a side of `n` cut into `tiles` (`None` when it does not cut): plain
/// cuts take n / tiles; shared-edge blocks take (n − 1) / tiles when that is whole — a 2ⁿ+1 world
/// (Unity's 129, 513, …) cuts exactly, no resampling — else n / tiles of a resampled field.
pub fn tile_span(n: u32, tiles: u32, shared: bool) -> Option<u32> {
    if tiles == 0 {
        None
    } else if shared && n > tiles && (n - 1).is_multiple_of(tiles) {
        Some((n - 1) / tiles)
    } else {
        n.is_multiple_of(tiles).then_some(n / tiles)
    }
}

/// Block (tx, ty) of `f` cut into `tiles` × `tiles` (x east, y north): a plain cut of
/// width / tiles samples, or — `shared` — tw + 1 samples (tw from [`tile_span`]) of the field,
/// resampled to tiles × tw + 1 unless it already has that size, so a block's last row is its
/// neighbour's first.
pub fn tile_of(
    f: &Heightfield,
    tiles: u32,
    tx: u32,
    ty: u32,
    shared: bool,
) -> JdResult<Heightfield> {
    let spans = (
        tile_span(f.width(), tiles, shared),
        tile_span(f.height(), tiles, shared),
    );
    let (Some(tw), Some(th)) = spans else {
        return Err(JdError::invalid(
            "tiles",
            format!(
                "tile ({tx}, {ty}) of {tiles}² does not cut {}×{}",
                f.width(),
                f.height()
            ),
        ));
    };
    if tx >= tiles || ty >= tiles {
        return Err(JdError::invalid(
            "tiles",
            format!(
                "tile ({tx}, {ty}) of {tiles}² does not cut {}×{}",
                f.width(),
                f.height()
            ),
        ));
    }
    if !shared {
        return f.crop(tx * tw, ty * th, tw, th);
    }
    let (nw, nh) = (tiles * tw + 1, tiles * th + 1);
    // Corner-aligned: sample i of the resampled field sits at i · (w − 1) / (nw − 1) of the original.
    let (sx, sy) = (
        (f.width() - 1) as f32 / (nw - 1) as f32,
        (f.height() - 1) as f32 / (nh - 1) as f32,
    );
    let mut out = Heightfield::new(tw + 1, th + 1, f.tile_size(), f.halo())?;
    out.fill_with(|x, y| {
        let (u, v) = (((tx * tw + x) as f32) * sx, ((ty * th + y) as f32) * sy);
        let (x0, y0) = (u.floor() as u32, v.floor() as u32);
        let (x1, y1) = ((x0 + 1).min(f.width() - 1), (y0 + 1).min(f.height() - 1));
        let (fx, fy) = (u - x0 as f32, v - y0 as f32);
        let row = |y| f.get(x0, y) + (f.get(x1, y) - f.get(x0, y)) * fx;
        row(y0) + (row(y1) - row(y0)) * fy
    });
    Ok(out)
}

/// Write the profile for `height` with `masks` (name, 0..1 field) as weightmaps.
pub fn export_profile(
    profile: EngineProfile,
    height: &Heightfield,
    masks: &[(String, &Heightfield)],
    dir: &Path,
    range_m: Option<[f32; 2]>,
) -> JdResult<ProfileReport> {
    export_profile_with(profile, height, masks, &[], dir, range_m, None)
}

/// [`export_profile_with`] cut into `tiles × tiles` blocks, one engine folder per block
/// (`tile_<x>_<y>/`, x east, y north from the south-west corner) sharing one height range so
/// the blocks line up, plus a `tiles.json` manifest with each block's origin and size in metres.
/// With `shared` every block has tw + 1 samples and neighbours repeat the same edge row: a 2ⁿ+1
/// world (size − 1 divides by `tiles`) is cut exactly, any other is first resampled (bilinear,
/// corners kept) to `tiles` × tw + 1 samples a side ([`tile_span`]) — seams that
/// meet (World Machine's "edge vertices should match the adjacent tiles"; Unity's 2ⁿ+1 neighbour
/// terrains). Without it blocks are plain cuts and the report says the seams need welding.
#[allow(clippy::too_many_arguments)]
pub fn export_profile_tiled(
    profile: EngineProfile,
    height: &Heightfield,
    masks: &[(String, &Heightfield)],
    materials: &[ProfileMaterial<'_>],
    dir: &Path,
    range_m: Option<[f32; 2]>,
    geo: Option<&crate::GeoRef>,
    extent_m: [f64; 2],
    tiles: u32,
    holes: Option<&Heightfield>,
    shared: bool,
) -> JdResult<ProfileReport> {
    if !(2..=16).contains(&tiles) {
        return Err(JdError::invalid("tiles", "must be within 2..=16"));
    }
    let (w, h) = (height.width(), height.height());
    let (Some(tw), Some(th)) = (tile_span(w, tiles, shared), tile_span(h, tiles, shared)) else {
        return Err(JdError::invalid(
            "tiles",
            format!("{w}×{h} does not divide into {tiles}×{tiles} blocks"),
        )
        .next(if shared {
            "Shared edges cut a resolution whose size − 1 (2ⁿ+1: 129, 513, …) or size divides by the tile count."
        } else {
            "Pick a tile count that divides the resolution, or a resolution that divides."
        }));
    };
    let stats = height.stats();
    let range = range_m.unwrap_or([stats.min, stats.max]);
    std::fs::create_dir_all(dir)?;
    let mut files = Vec::new();
    let mut manifest = Vec::new();
    let mut first: Option<ProfileReport> = None;
    for ty in 0..tiles {
        for tx in 0..tiles {
            let name = format!("tile_{tx}_{ty}");
            let sub = dir.join(&name);
            let hf = tile_of(height, tiles, tx, ty, shared)?;
            let cut: Vec<(String, Heightfield)> = masks
                .iter()
                .map(|(n, m)| Ok((n.clone(), tile_of(m, tiles, tx, ty, shared)?)))
                .collect::<JdResult<_>>()?;
            let refs: Vec<(String, &Heightfield)> =
                cut.iter().map(|(n, m)| (n.clone(), m)).collect();
            let mats: Vec<ProfileMaterial<'_>> = materials
                .iter()
                .map(|m| ProfileMaterial {
                    name: m.name.clone(),
                    mask: m
                        .mask
                        .and_then(|_| refs.iter().find(|(n, _)| *n == m.name).map(|(_, f)| *f)),
                    albedo: m.albedo,
                    roughness: m.roughness,
                    emissive: m.emissive,
                    detail: m.detail,
                    texture: m.texture.clone(),
                    tiling: m.tiling,
                    blend: m.blend,
                })
                .collect();
            let cut_holes = holes
                .map(|m| tile_of(m, tiles, tx, ty, shared))
                .transpose()?;
            let r = export_profile_with_holes(
                profile,
                &hf,
                &refs,
                &mats,
                &sub,
                Some(range),
                geo,
                cut_holes.as_ref(),
            )?;
            for f in &r.files {
                files.push(format!("{name}/{f}"));
            }
            manifest.push(serde_json::json!({
                "tile": [tx, ty], "dir": name, "size_px": r.size_px,
                "origin_m": [tx as f64 * extent_m[0] / tiles as f64, ty as f64 * extent_m[1] / tiles as f64],
                "extent_m": [extent_m[0] / tiles as f64, extent_m[1] / tiles as f64],
            }));
            if first.is_none() {
                first = Some(r);
            }
        }
    }
    let side = if shared { [tw + 1, th + 1] } else { [tw, th] };
    let mut loss = Vec::new();
    // Three cases: shared edges cut exactly (a 2ⁿ+1 world: no loss), shared edges on a resampled
    // world, plain cuts.
    let exact = (tiles * tw + 1, tiles * th + 1) == (w, h);
    if shared && !exact {
        loss.push(format!("tiles share their border row: the world was resampled (bilinear, corners kept) from {w}×{h} to {}×{} samples, so the tiles' heights are interpolated — a sharp peak can come out a little lower", tiles * tw + 1, tiles * th + 1));
    } else if !shared {
        loss.push("tiles are plain cuts: neighbouring blocks share no edge row, so an engine that stitches tiles needs its seams welded (Unity: neighbour terrains; Unreal: World Partition's landscape streaming proxies)".to_owned());
    }
    if profile == EngineProfile::Unity && !(side[0] - 1).is_power_of_two() {
        loss.push(format!(
            "Unity wants 2ⁿ+1 samples per terrain tile; these are {}×{}",
            side[0], side[1]
        ));
    }
    std::fs::write(
        dir.join("tiles.json"),
        serde_json::to_vec_pretty(
            &serde_json::json!({ "engine": match profile { EngineProfile::Unity => "unity", EngineProfile::Unreal => "unreal" }, "tiles": tiles, "shared_edges": shared, "range_m": range, "blocks": manifest, "loss": loss }),
        )?,
    )?;
    files.push("tiles.json".to_owned());
    let mut report =
        first.ok_or_else(|| JdError::new(jd_types::ErrorCode::E_INTERNAL, "no tiles written"))?;
    report.dir = dir.to_path_buf();
    report.files = files;
    report.size_px = [w, h];
    Ok(report)
}

/// [`export_profile`] with the material stack translated for the engine: every masked layer
/// becomes a weightmap, `materials.json` carries the look per layer, and `loss` says what the
/// engine's own material model cannot take from the stack (the translation layer's report).
#[allow(clippy::too_many_arguments)]
pub fn export_profile_with(
    profile: EngineProfile,
    height: &Heightfield,
    masks: &[(String, &Heightfield)],
    materials: &[ProfileMaterial<'_>],
    dir: &Path,
    range_m: Option<[f32; 2]>,
    geo: Option<&crate::GeoRef>,
) -> JdResult<ProfileReport> {
    export_profile_with_holes(profile, height, masks, materials, dir, range_m, geo, None)
}

/// [`export_profile_with`] plus a 0..1 hole mask written as `holes.png` (255 = hole, row 0 north):
/// Unity's holes texture, Unreal's Visibility layer.
#[allow(clippy::too_many_arguments)]
pub fn export_profile_with_holes(
    profile: EngineProfile,
    height: &Heightfield,
    masks: &[(String, &Heightfield)],
    materials: &[ProfileMaterial<'_>],
    dir: &Path,
    range_m: Option<[f32; 2]>,
    geo: Option<&crate::GeoRef>,
    holes: Option<&Heightfield>,
) -> JdResult<ProfileReport> {
    height.validate_finite()?;
    if let Some(m) = holes
        && (m.width(), m.height()) != (height.width(), height.height())
    {
        return Err(JdError::invalid(
            "holes",
            "the hole mask must match the heightmap's size",
        ));
    }
    let safe = |name: &str| {
        !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    };
    for m in materials {
        m.tiling.validate()?;
        if m.blend == crate::mesh::Blend::Multiply {
            if m.detail.is_some() || m.texture.is_some() {
                return Err(JdError::invalid(
                    "materials",
                    format!(
                        "layer `{}`: a multiply layer is a flat colour (no detail or texture)",
                        m.name
                    ),
                ));
            }
            // Engines name layers by it: one landscape layer cannot be both painted and multiplied.
            if materials
                .iter()
                .any(|o| o.blend == crate::mesh::Blend::Replace && o.name == m.name)
            {
                return Err(JdError::invalid(
                    "materials",
                    format!("layer `{}` is both a replace and a multiply layer", m.name),
                )
                .next("Give the multiply row its own mask layer (e.g. publish a copy as `wet`)."));
            }
        }
        if !safe(&m.name) {
            return Err(JdError::invalid(
                "materials",
                format!("layer `{}` is not a safe file name", m.name),
            ));
        }
        if let Some(f) = m.mask
            && (f.width(), f.height()) != (height.width(), height.height())
        {
            return Err(JdError::invalid(
                "materials",
                format!("layer `{}`: mask size differs from the heightmap", m.name),
            ));
        }
    }
    for (name, m) in masks {
        if (m.width(), m.height()) != (height.width(), height.height()) {
            return Err(JdError::invalid("masks", format!("mask `{name}` size differs from the heightmap"))
                .next("Engines require weightmaps at the heightmap's resolution; evaluate both from the same graph."));
        }
        if !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            || name.is_empty()
        {
            return Err(JdError::invalid(
                "masks",
                format!("mask `{name}` is not a safe file name"),
            ));
        }
    }
    std::fs::create_dir_all(dir)?;
    let (w, h) = (height.width(), height.height());
    let mut notes = Vec::new();
    let (hm_name, format, flip) = match profile {
        EngineProfile::Unity => {
            if !(is_pow2_plus_1(w) && w == h) {
                notes.push(format!("Unity Terrain resolutions are 2ⁿ+1 squares (33…4097); this is {w}×{h} — Unity will clamp or resample on import"));
            }
            ("heightmap.r16", HeightmapFormat::RawR16, Some(false))
        }
        EngineProfile::Unreal => {
            if !(UNREAL_SIZES.contains(&w) && w == h) {
                notes.push(format!("Unreal's recommended overall resolutions are 127/253/505/1009/2017/4033/8129; this is {w}×{h} — the importer will offer to resample or pad"));
            }
            ("heightmap.png", HeightmapFormat::Png16, Some(true))
        }
    };
    let report = crate::export_heightmap_geo(
        height,
        &dir.join(hm_name),
        &ExportOptions {
            format,
            flip_y: flip,
            range_m,
            georeference: true,
        },
        geo,
    )?;
    let [min_m, max_m] = report.range_m;
    let range = max_m - min_m;
    let mut files = vec![
        hm_name.to_owned(),
        report
            .sidecar
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("heightmap.jd-height.json")
            .to_owned(),
    ];
    // Weightmaps: 8-bit grayscale PNG (Unreal's format; Unity reads them through the script).
    let write_weight =
        |prefix: &str, name: &str, m: &Heightfield, files: &mut Vec<String>| -> JdResult<String> {
            let mut img = image::GrayImage::new(w, h);
            for y in 0..h {
                for x in 0..w {
                    let v = (m.get(x, y).clamp(0.0, 1.0) * 255.0).round() as u8;
                    // Image row 0 is north for both engines' weightmap importers.
                    img.put_pixel(x, h - 1 - y, image::Luma([v]));
                }
            }
            let file = format!("{prefix}_{name}.png");
            if files.contains(&file) {
                return Ok(file); // named in `masks` and as a material mask: one weightmap
            }
            img.save(dir.join(&file)).map_err(|e| {
                JdError::new(
                    jd_types::ErrorCode::E_INTERNAL,
                    format!("PNG write failed: {e}"),
                )
            })?;
            files.push(file.clone());
            Ok(file)
        };
    for (name, m) in masks {
        write_weight("weight", name, m, &mut files)?;
    }
    // Ambient occlusion: 8-bit, 1 − sky occlusion within 16 cells (Unity: a custom terrain
    // shader's AO input or a mask-map G channel; Unreal: a landscape material texture sample).
    {
        let sp = geo.map_or([1.0, 1.0], |g| [g.spacing[0] as f32, g.spacing[1] as f32]);
        let occ =
            crate::occlusion_mask(height, sp, crate::mesh::AO_REACH_CELLS * sp[0].max(sp[1]))?;
        let mut img = image::GrayImage::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let v = ((1.0 - occ.get(x, y).clamp(0.0, 1.0)) * 255.0).round() as u8;
                img.put_pixel(x, h - 1 - y, image::Luma([v]));
            }
        }
        img.save(dir.join("ao.png")).map_err(|e| {
            JdError::new(
                jd_types::ErrorCode::E_INTERNAL,
                format!("PNG write failed: {e}"),
            )
        })?;
        files.push("ao.png".to_owned());
    }
    if let Some(m) = holes {
        let mut img = image::GrayImage::new(w, h);
        for y in 0..h {
            for x in 0..w {
                img.put_pixel(
                    x,
                    h - 1 - y,
                    image::Luma([if m.get(x, y) >= 0.5 { 255 } else { 0 }]),
                );
            }
        }
        img.save(dir.join("holes.png")).map_err(|e| {
            JdError::new(
                jd_types::ErrorCode::E_INTERNAL,
                format!("PNG write failed: {e}"),
            )
        })?;
        files.push("holes.png".to_owned());
    } // Material translation: masked layers → weightmaps + a manifest; what does not fit → `loss`.
    let mut loss = Vec::new();
    if !materials.is_empty() {
        let mut layers = Vec::new();
        for m in materials {
            if m.blend == crate::mesh::Blend::Multiply {
                // Not a paint layer: engines normalise weightmaps against each other, and a tint
                // or wetness sits on top of them all. Its mask under its own name.
                let file = match m.mask {
                    Some(f) => Some(write_weight("multiply", &m.name, f, &mut files)?),
                    None => None,
                };
                layers.push(serde_json::json!({
                    "name": m.name, "blend": "multiply", "multiply_map": file,
                    "albedo_srgb": m.albedo, "roughness": m.roughness,
                }));
                continue;
            }
            let weightmap = match m.mask {
                Some(f) => Some(write_weight("weight", &m.name, f, &mut files)?),
                None => {
                    loss.push(format!("layer `{}` has no mask (it applies everywhere): no weightmap — treat it as the base layer", m.name));
                    None
                }
            };
            let mut entry = serde_json::json!({
                "name": m.name, "weightmap": weightmap, "albedo_srgb": m.albedo, "roughness": m.roughness,
                "smoothness": 1.0 - m.roughness, "emissive": m.emissive,
            });
            let tile = match (&m.detail, &m.texture) {
                (Some(d), _) => Some(crate::detail::bake_detail(d, m.albedo, m.roughness, true)?),
                (None, Some(t)) => Some(t.tile(m.roughness, true)?),
                (None, None) => None,
            };
            if let Some(tile) = tile {
                let (fa, fn_) = (
                    format!("detail_{}_albedo.png", m.name),
                    format!("detail_{}_normal.png", m.name),
                );
                std::fs::write(dir.join(&fa), &tile.albedo)?;
                std::fs::write(dir.join(&fn_), &tile.normal)?;
                files.push(fa.clone());
                files.push(fn_.clone());
                entry["detail_albedo"] = serde_json::json!(fa);
                entry["detail_normal"] = serde_json::json!(fn_);
                // Each engine's packing of the same set (linear data, import without sRGB).
                let p = tile.packs.as_ref().ok_or_else(|| {
                    JdError::new(jd_types::ErrorCode::E_INTERNAL, "packs not baked")
                })?;
                let packs: &[(&str, &str, &Vec<u8>)] = match profile {
                    EngineProfile::Unity => &[("detail_mask", "mask", &p.unity_mask)],
                    EngineProfile::Unreal => &[
                        ("detail_albedo_height", "albedo_height", &p.albedo_height),
                        ("detail_orm", "orm", &p.unreal_orm),
                    ],
                };
                for (key, suffix, bytes) in packs {
                    let f = format!("detail_{}_{suffix}.png", m.name);
                    std::fs::write(dir.join(&f), bytes)?;
                    files.push(f.clone());
                    entry[*key] = serde_json::json!(f);
                }
                entry["tile_m"] = serde_json::json!(tile.tile_m);
                entry["tiling"] = serde_json::json!(m.tiling);
                entry["detail_px"] = serde_json::json!(tile.px);
            }
            layers.push(entry);
        }
        if materials
            .iter()
            .any(|m| m.detail.is_some() || m.texture.is_some())
        {
            loss.push("detail tiles: `detail_<name>_albedo.png` (the colour with its grain) and `detail_<name>_normal.png` (tangent space, +Y up) repeat every `tile_m` metres — Unity: TerrainLayer diffuse + normal + `detail_<name>_mask.png` as its mask map (R metallic, G AO, B height, A smoothness; URP/HDRP Terrain Lit reads it, and height-based blending its B) with tileSize = tile_m (the headless importer does this); Unreal: `detail_<name>_albedo_height.png` (A height, for LB_HeightBlend) and `detail_<name>_orm.png` (R AO, G roughness, B metallic) beside the normal, sampled with UV × extent ÷ tile_m".to_owned());
        } else {
            loss.push("flat colours: both engines paint terrain layers with textures, not colours — assign a texture per layer and use `albedo_srgb` as its tint, or give the layer a `detail`".to_owned());
        }
        loss.push("blend order: the stack lerps layers in order; engine weightmaps blend by normalised weight, so overlapping masks mix instead of the later one winning — order your masks to overlap little or pre-multiply them in the graph".to_owned());
        loss.push("weights are 8-bit (256 steps) at the heightmap's resolution".to_owned());
        if materials
            .iter()
            .any(|m| m.blend == crate::mesh::Blend::Multiply)
        {
            loss.push(match profile {
                EngineProfile::Unity => "multiply layers (tint, wetness): `multiply_<name>.png` with the layer's `albedo_srgb` and `roughness` factors — Unity's terrain shaders have no multiply layer, so the importer does not apply it (a custom terrain shader would); the Blender GLB carries it baked",
                EngineProfile::Unreal => "multiply layers (tint, wetness): import `multiply_<name>.png` onto a Non Weight-Blended layer of that name — jd_landscape_material.py multiplies the blended colour by lerp(1, albedo_srgb, the layer) and the roughness by lerp(1, roughness, the layer)",
            }.to_owned());
        }
        if materials
            .iter()
            .any(|m| m.emissive.iter().any(|c| *c > 0.0))
        {
            loss.push("emissive: listed per layer; a terrain layer's material must take it as an emissive colour input (Unity: a custom terrain shader; Unreal: the Landscape material's Emissive Color, weighted by the layer)".to_owned());
        }
        match profile {
            EngineProfile::Unity => loss.push("roughness: a Unity Terrain Layer takes smoothness (= 1 − roughness, listed) through its mask map's alpha, not a scalar".to_owned()),
            EngineProfile::Unreal => loss.push("roughness: the Landscape material must expose a roughness input per layer; the scalar is listed, not applied".to_owned()),
        }
        // Packed splat maps: four weightmaps per RGBA PNG in layer order (Unity's alphamap, Unreal's
        // weight-blended layer packs), named splat_<k>.png with the layer names in the manifest.
        let mut splats = Vec::new();
        let weights: Vec<(&str, &Heightfield)> = materials
            .iter()
            .filter(|m| m.blend == crate::mesh::Blend::Replace)
            .filter_map(|m| m.mask.map(|f| (m.name.as_str(), f)))
            .collect();
        for (k, chunk) in weights.chunks(4).enumerate() {
            let mut img = image::RgbaImage::new(w, h);
            for y in 0..h {
                for x in 0..w {
                    let mut px = [0u8; 4];
                    for (c, (_, f)) in chunk.iter().enumerate() {
                        px[c] = (f.get(x, y).clamp(0.0, 1.0) * 255.0).round() as u8;
                    }
                    img.put_pixel(x, h - 1 - y, image::Rgba(px));
                }
            }
            let file = format!("splat_{k}.png");
            img.save(dir.join(&file)).map_err(|e| {
                JdError::new(
                    jd_types::ErrorCode::E_INTERNAL,
                    format!("PNG write failed: {e}"),
                )
            })?;
            files.push(file.clone());
            splats.push(serde_json::json!({ "file": file, "channels": chunk.iter().map(|(n, _)| *n).collect::<Vec<_>>() }));
        }
        // Material ID map (World Machine's "Material ID … as bytemap"): per sample the strongest
        // paint layer, 1-based in `weights` order, 0 where none weighs more than 0 (the base).
        if weights.len() > 255 {
            loss.push(format!(
                "material_id.png not written: {} paint layers do not fit an 8-bit ID",
                weights.len()
            ));
        }
        let id_map = if weights.is_empty() || weights.len() > 255 {
            None
        } else {
            let mut img = image::GrayImage::new(w, h);
            for y in 0..h {
                for x in 0..w {
                    let (mut best, mut id) = (0.0f32, 0u8);
                    for (k, (_, f)) in weights.iter().enumerate() {
                        let v = f.get(x, y);
                        if v > best {
                            (best, id) = (v, k as u8 + 1);
                        }
                    }
                    img.put_pixel(x, h - 1 - y, image::Luma([id]));
                }
            }
            img.save(dir.join("material_id.png")).map_err(|e| {
                JdError::new(
                    jd_types::ErrorCode::E_INTERNAL,
                    format!("PNG write failed: {e}"),
                )
            })?;
            files.push("material_id.png".to_owned());
            Some(
                serde_json::json!({ "file": "material_id.png", "ids": std::iter::once("base").chain(weights.iter().map(|(n, _)| *n)).collect::<Vec<_>>() }),
            )
        };
        let manifest = serde_json::json!({ "engine": match profile { EngineProfile::Unity => "unity", EngineProfile::Unreal => "unreal" }, "layers": layers, "ao": "ao.png", "holes": holes.map(|_| "holes.png"), "splatmaps": splats, "material_id": id_map, "loss": loss });
        std::fs::write(
            dir.join("materials.json"),
            serde_json::to_vec_pretty(&manifest)?,
        )?;
        files.push("materials.json".to_owned());
    }
    let settings = match profile {
        EngineProfile::Unity => ProfileSettings {
            min_m,
            max_m,
            unity_terrain_height_m: Some(range),
            unreal_z_scale: None,
            unreal_location_z_cm: None,
        },
        EngineProfile::Unreal => ProfileSettings {
            min_m,
            max_m,
            unity_terrain_height_m: None,
            unreal_z_scale: Some(range * 100.0 / 512.0),
            unreal_location_z_cm: Some((min_m + max_m) * 0.5 * 100.0),
        },
    };
    let mut readme = readme(profile, w, h, &settings, masks, &notes);
    if !materials.is_empty() {
        if holes.is_some() {
            readme.push_str(match profile {
            EngineProfile::Unity => "\nHoles: `holes.png` (255 = hole, row 0 north) — the import script calls TerrainData.SetHoles (a cell is a quad; true = terrain present), so the marked cells render nothing and colliders skip them.\n",
            EngineProfile::Unreal => "\nHoles: `holes.png` (255 = hole, row 0 north) — import it as the landscape's **Visibility** weight layer (Landscape Visibility Mask node in the material; 1 = hidden).\n",
        });
        }
        readme.push_str("\nMaterials: `materials.json` lists one entry per layer of the material stack (weightmap, albedo_srgb, roughness/smoothness, emissive) and the RGBA-packed `splat_<k>.png` maps (four layers per image, in order); `ao.png` is the terrain's ambient occlusion (8-bit, 1 − sky occlusion). Lost in translation:\n");
        for l in &loss {
            readme.push_str(&format!("- {l}\n"));
        }
    }
    std::fs::write(dir.join("README.md"), readme)?;
    files.push("README.md".to_owned());
    Ok(ProfileReport {
        profile,
        dir: dir.to_path_buf(),
        files,
        size_px: [w, h],
        settings,
        notes,
        loss,
    })
}

fn readme(
    profile: EngineProfile,
    w: u32,
    h: u32,
    s: &ProfileSettings,
    masks: &[(String, &Heightfield)],
    notes: &[String],
) -> String {
    let mut out = String::new();
    let layers: Vec<String> = masks
        .iter()
        .map(|(n, _)| format!("`weight_{n}.png`"))
        .collect();
    match profile {
        EngineProfile::Unity => {
            out.push_str(&format!("# Unity Terrain import (Jenga Dunia)\n\nHeightmap: `heightmap.r16` — {w}×{h}, 16-bit, little-endian, row 0 = south.\n\n"));
            out.push_str("1. Create a Terrain (GameObject → 3D Object → Terrain). In Terrain Settings set **Heightmap Resolution** to the file size.\n");
            out.push_str("2. Terrain Settings → **Import Raw**: Depth **Bit 16**, Byte Order **Windows**, **Flip Vertically: off**, Resolution = file size.\n");
            out.push_str(&format!("3. Set **Terrain Height** to **{:.2} m** (max − min of the encoded range) and move the Terrain to **y = {:.2} m** so heights are absolute.\n", s.unity_terrain_height_m.unwrap_or(0.0), s.min_m));
            out.push_str("4. Terrain Width/Length = the world extent in metres (see `heightmap.jd-height.json` → `size_px` and your project's `extent_m`).\n");
            if !layers.is_empty() {
                out.push_str(&format!("5. Splat layers: {} are 8-bit weights (row 0 = north); load them with `TerrainData.SetAlphamaps` (float[y, x, layer], 0..1 — normalise so each texel's weights sum to 1).\n", layers.join(", ")));
            }
            out.push_str("\nStatus: these steps follow the Unity 6 manual (Import Raw, TerrainData API). The repository's headless importer (`integrations/unity/Editor/JengaDuniaImport.cs`, run by `scripts/unity-import-check.sh`) rebuilds the Terrain from this directory on Unity 6000.4 and writes `jd-unity-import.json` with what Unity got.\n");
        }
        EngineProfile::Unreal => {
            out.push_str(&format!("# Unreal Landscape import (Jenga Dunia)\n\nHeightmap: `heightmap.png` — {w}×{h}, 16-bit grayscale PNG, row 0 = north.\n\n"));
            out.push_str("1. Landscape mode → **Import from File** → pick `heightmap.png` (keep the suggested component layout; see notes below for recommended sizes).\n");
            out.push_str(&format!("2. Location Z = **{:.1} cm**, Scale Z = **{:.3}**, Scale X/Y = **100** for 1 m per quad (scale X/Y by extent_m ÷ (size − 1) × 100 otherwise).\n", s.unreal_location_z_cm.unwrap_or(0.0), s.unreal_z_scale.unwrap_or(100.0)));
            out.push_str(&format!("   Derivation: the file encodes {:.2}…{:.2} m over 0…65535; Unreal maps that span to −256…+256 units × Z scale, so Z scale = range × 100 / 512 and mid-grey sits at (min + max) / 2.\n", s.min_m, s.max_m));
            if !layers.is_empty() {
                out.push_str(&format!("3. Layers: add one Landscape Layer per weightmap and assign {} (8-bit grayscale, same resolution as the heightmap — required by the importer).\n", layers.join(", ")));
            }
            out.push_str("\nStatus: follows the Unreal 5 Landscape Technical Guide (PNG16/r16 import, Z-scale formula, weightmap rules). The repository's headless check (`integrations/unreal/jd_import_check.py`, run by `scripts/unreal-import-check.sh`) imports this directory's PNGs through UnrealEditor-Cmd 5.8 and writes `jd-unreal-import.json` with what Unreal got; the Landscape actor itself is the editor's Landscape mode → Import from file, with the Z scale above — that step has no scripting entry point.\n");
        }
    }
    if !notes.is_empty() {
        out.push_str("\nNotes:\n");
        for n in notes {
            out.push_str(&format!("- {n}\n"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_tiles_repeat_their_neighbours_edge_and_keep_the_worlds_corners() {
        let mut f = Heightfield::new(64, 64, 64, 0).expect("hf");
        f.fill_with(|x, y| (x as f32 * 0.31).sin() * 10.0 + y as f32);
        let t = |tx, ty| tile_of(&f, 2, tx, ty, true).expect("tile");
        let (sw, se, nw) = (t(0, 0), t(1, 0), t(0, 1));
        assert_eq!((sw.width(), sw.height()), (33, 33), "2ⁿ+1 for Unity");
        for k in 0..33 {
            assert_eq!(sw.get(32, k), se.get(0, k), "east seam row {k}");
            assert_eq!(sw.get(k, 32), nw.get(k, 0), "north seam column {k}");
        }
        assert_eq!(sw.get(0, 0), f.get(0, 0));
        assert_eq!(
            t(1, 1).get(32, 32),
            f.get(63, 63),
            "the far corner is the world's"
        );
        // Plain cuts are the original samples.
        let cut = tile_of(&f, 2, 1, 0, false).expect("cut");
        assert_eq!((cut.width(), cut.get(0, 0)), (32, f.get(32, 0)));
        // A 2ⁿ+1 world (65²) cuts exactly into shared-edge tiles: the original samples, no
        // resampling (it was refused as "does not divide" before; found by the CLI/MCP smoke run).
        let mut g = Heightfield::new(65, 65, 64, 0).expect("hf");
        g.fill_with(|x, y| (x as f32 * 0.31).sin() * 10.0 + y as f32);
        let ne = tile_of(&g, 2, 1, 1, true).expect("tile");
        assert_eq!((ne.width(), ne.height()), (33, 33));
        assert!(
            (0..33)
                .all(|k| ne.get(k, 0) == g.get(32 + k, 32) && ne.get(32, k) == g.get(64, 32 + k))
        );
        assert_eq!(
            (
                tile_span(65, 2, true),
                tile_span(65, 2, false),
                tile_span(64, 2, true)
            ),
            (Some(32), None, Some(32))
        );
    }

    #[test]
    fn a_hole_mask_becomes_holes_png_with_the_north_row_first() {
        let mut h = Heightfield::new(8, 8, 8, 0).expect("hf");
        h.fill_with(|x, _| x as f32);
        let mut holes = h.clone();
        holes.fill_with(|x, y| if x == 1 && y == 6 { 1.0 } else { 0.0 });
        let dir = tempfile::tempdir().expect("tmp");
        // One base material so materials.json (which names the holes file) is written.
        let base = [ProfileMaterial {
            name: "base".into(),
            mask: None,
            albedo: [0.5, 0.5, 0.5],
            roughness: 0.9,
            emissive: [0.0; 3],
            detail: None,
            texture: None,
            tiling: Default::default(),
            blend: Default::default(),
        }];
        let r = export_profile_with_holes(
            EngineProfile::Unreal,
            &h,
            &[],
            &base,
            &dir.path().join("u"),
            None,
            None,
            Some(&holes),
        )
        .expect("profile");
        assert!(r.files.contains(&"holes.png".to_owned()));
        let img = image::open(dir.path().join("u/holes.png"))
            .expect("png")
            .into_luma8();
        assert_eq!(
            img.get_pixel(1, 1)[0],
            255,
            "field row 6 is image row 1 (north first)"
        );
        assert_eq!(img.get_pixel(1, 6)[0], 0);
        let manifest: serde_json::Value = serde_json::from_slice(
            &std::fs::read(dir.path().join("u/materials.json")).expect("read"),
        )
        .expect("json");
        assert_eq!(manifest["holes"], "holes.png");
        let readme = std::fs::read_to_string(dir.path().join("u/README.md")).expect("readme");
        assert!(
            readme.contains("Visibility"),
            "the Unreal README names the visibility layer"
        );
    }

    #[test]
    fn tiled_export_cuts_the_world_into_blocks_that_share_one_range() {
        let mut h = Heightfield::new(64, 64, 64, 0).expect("hf");
        h.fill_with(|x, y| (x + y) as f32);
        let dir = tempfile::tempdir().expect("tmp");
        let r = export_profile_tiled(
            EngineProfile::Unreal,
            &h,
            &[],
            &[],
            &dir.path().join("tiles"),
            None,
            None,
            [6400.0, 6400.0],
            2,
            None,
            false,
        )
        .expect("tiled");
        assert_eq!(r.size_px, [64, 64]);
        for name in ["tile_0_0", "tile_1_0", "tile_0_1", "tile_1_1"] {
            assert!(
                dir.path()
                    .join("tiles")
                    .join(name)
                    .join("heightmap.png")
                    .exists(),
                "{name}"
            );
        }
        let manifest: serde_json::Value = serde_json::from_slice(
            &std::fs::read(dir.path().join("tiles/tiles.json")).expect("manifest"),
        )
        .expect("json");
        assert_eq!(manifest["blocks"].as_array().expect("blocks").len(), 4);
        assert_eq!(
            manifest["blocks"][3]["origin_m"],
            serde_json::json!([3200.0, 3200.0])
        );
        assert_eq!(
            manifest["range_m"],
            serde_json::json!([0.0, 126.0]),
            "one range for every block"
        );
        assert!(
            export_profile_tiled(
                EngineProfile::Unity,
                &h,
                &[],
                &[],
                &dir.path().join("bad"),
                None,
                None,
                [6400.0, 6400.0],
                3,
                None,
                false
            )
            .is_err(),
            "64 does not divide by 3"
        );
        // A 2ⁿ+1 world in shared-edge tiles: cut exactly, so neither the resampling nor the
        // plain-cut note (its seams match; nothing to weld).
        let mut g = Heightfield::new(65, 65, 64, 0).expect("hf");
        g.fill_with(|x, y| (x + y) as f32);
        let r = export_profile_tiled(
            EngineProfile::Unity,
            &g,
            &[],
            &[],
            &dir.path().join("exact"),
            None,
            None,
            [6400.0, 6400.0],
            2,
            None,
            true,
        )
        .expect("exact");
        assert!(
            r.loss
                .iter()
                .all(|l| !l.contains("resampled") && !l.contains("plain cuts")),
            "{:?}",
            r.loss
        );
    }

    #[test]
    fn materials_translate_to_weightmaps_a_manifest_and_a_loss_list() {
        let mut h = Heightfield::new(33, 33, 64, 0).expect("hf");
        h.fill_with(|x, y| 100.0 + x as f32 * 10.0 + y as f32);
        let mut m = h.clone();
        m.fill_with(|x, _| if x < 16 { 1.0 } else { 0.0 });
        let stack = [
            ProfileMaterial {
                name: "base".into(),
                mask: None,
                albedo: [0.5, 0.5, 0.5],
                roughness: 0.9,
                emissive: [0.0; 3],
                detail: None,
                texture: None,
                tiling: Default::default(),
                blend: Default::default(),
            },
            ProfileMaterial {
                name: "snow".into(),
                mask: Some(&m),
                albedo: [0.95, 0.96, 0.98],
                roughness: 0.45,
                emissive: [0.0; 3],
                detail: None,
                texture: None,
                tiling: Default::default(),
                blend: Default::default(),
            },
        ];
        let dir = tempfile::tempdir().expect("tmp");
        let r = export_profile_with(
            EngineProfile::Unity,
            &h,
            &[],
            &stack,
            &dir.path().join("u"),
            None,
            None,
        )
        .expect("unity");
        assert!(
            r.files.contains(&"weight_snow.png".to_owned())
                && r.files.contains(&"materials.json".to_owned())
        );
        let manifest: serde_json::Value = serde_json::from_slice(
            &std::fs::read(dir.path().join("u/materials.json")).expect("read"),
        )
        .expect("json");
        assert_eq!(manifest["engine"], "unity");
        assert_eq!(manifest["layers"][1]["weightmap"], "weight_snow.png");
        assert_eq!(
            manifest["splatmaps"][0]["channels"][0], "snow",
            "the masked layers are packed four per RGBA splat map"
        );
        // The material ID map: 1 (snow) where its mask weighs, 0 (base) elsewhere; row 0 = north.
        assert_eq!(
            manifest["material_id"]["ids"],
            serde_json::json!(["base", "snow"])
        );
        let ids = image::open(dir.path().join("u/material_id.png"))
            .expect("ids")
            .to_luma8();
        assert_eq!(
            (ids.get_pixel(2, 5).0[0], ids.get_pixel(30, 5).0[0]),
            (1, 0)
        );
        assert!(dir.path().join("u/splat_0.png").exists());
        assert_eq!(manifest["ao"], "ao.png");
        assert!(manifest["holes"].is_null(), "no hole mask given");
        assert!(
            dir.path().join("u/ao.png").exists(),
            "the ambient-occlusion map is part of every profile"
        );
        assert!(manifest["layers"][0]["weightmap"].is_null());
        assert!((manifest["layers"][1]["smoothness"].as_f64().expect("s") - 0.55).abs() < 1e-6);
        assert!(
            r.loss.iter().any(|l| l.contains("base layer"))
                && r.loss.iter().any(|l| l.contains("smoothness")),
            "{:?}",
            r.loss
        );
        let readme = std::fs::read_to_string(dir.path().join("u/README.md")).expect("readme");
        assert!(readme.contains("Lost in translation"));
        // A multiply (wet) layer: its mask as multiply_<name>.png, no weightmap, no splat
        // channel, its mode in the manifest; a name shared with a paint layer or a detail is refused.
        let wet = ProfileMaterial {
            name: "wet".into(),
            blend: crate::mesh::Blend::Multiply,
            albedo: [0.73; 3],
            roughness: 0.4,
            ..stack[1].clone()
        };
        let r = export_profile_with(
            EngineProfile::Unreal,
            &h,
            &[],
            &[stack[1].clone(), wet.clone()],
            &dir.path().join("w"),
            None,
            None,
        )
        .expect("wet");
        assert!(r.files.contains(&"multiply_wet.png".to_owned()));
        assert!(!r.files.contains(&"weight_wet.png".to_owned()));
        let manifest: serde_json::Value = serde_json::from_slice(
            &std::fs::read(dir.path().join("w/materials.json")).expect("read"),
        )
        .expect("json");
        assert_eq!(manifest["layers"][1]["blend"], "multiply");
        assert_eq!(manifest["layers"][1]["multiply_map"], "multiply_wet.png");
        assert_eq!(
            manifest["splatmaps"][0]["channels"],
            serde_json::json!(["snow"])
        );
        assert!(r.loss.iter().any(|l| l.contains("Non Weight-Blended")));
        let clash = ProfileMaterial {
            name: "snow".into(),
            ..wet.clone()
        };
        let grainy = ProfileMaterial {
            detail: Some(crate::detail::Detail::default()),
            ..wet
        };
        for bad in [clash, grainy] {
            assert!(
                export_profile_with(
                    EngineProfile::Unreal,
                    &h,
                    &[],
                    &[stack[1].clone(), bad],
                    &dir.path().join("x"),
                    None,
                    None
                )
                .is_err()
            );
        }
        let plain = export_profile(EngineProfile::Unreal, &h, &[], &dir.path().join("p"), None)
            .expect("plain");
        assert!(plain.loss.is_empty() && !plain.files.contains(&"materials.json".to_owned()));
        let bad = [ProfileMaterial {
            name: "no/slash".into(),
            mask: None,
            albedo: [0.0; 3],
            roughness: 0.5,
            emissive: [0.0; 3],
            detail: None,
            texture: None,
            tiling: Default::default(),
            blend: Default::default(),
        }];
        assert!(
            export_profile_with(
                EngineProfile::Unity,
                &h,
                &[],
                &bad,
                &dir.path().join("b"),
                None,
                None,
            )
            .is_err()
        );
    }

    #[test]
    fn profiles_write_heightmap_weightmaps_and_import_numbers() {
        let mut h = Heightfield::new(33, 33, 64, 0).expect("hf");
        h.fill_with(|x, y| 100.0 + x as f32 * 10.0 + y as f32); // 100..452
        let mut m = h.clone();
        m.fill_with(|x, _| if x < 16 { 1.0 } else { 0.0 });
        let dir = tempfile::tempdir().expect("tmp");
        let u = export_profile(
            EngineProfile::Unity,
            &h,
            &[("forest".into(), &m)],
            &dir.path().join("unity"),
            None,
        )
        .expect("unity");
        assert_eq!(
            u.files,
            [
                "heightmap.r16",
                "heightmap.r16.jd-height.json",
                "weight_forest.png",
                "ao.png",
                "README.md"
            ]
        );
        assert!(
            u.notes.is_empty(),
            "33² is a valid Unity size: {:?}",
            u.notes
        );
        assert!((u.settings.unity_terrain_height_m.expect("th") - 352.0).abs() < 1e-3);
        let raw = std::fs::read(dir.path().join("unity/heightmap.r16")).expect("raw");
        assert_eq!(raw.len(), 33 * 33 * 2);
        assert_eq!(
            u16::from_le_bytes([raw[0], raw[1]]),
            0,
            "row 0 = south, x = 0 is the minimum"
        );
        let readme = std::fs::read_to_string(dir.path().join("unity/README.md")).expect("readme");
        assert!(
            readme.contains("Flip Vertically: off")
                && readme.contains("352.00 m")
                && readme.contains("unity-import-check")
        );
        let wm = image::open(dir.path().join("unity/weight_forest.png"))
            .expect("png")
            .into_luma8();
        assert_eq!(wm.dimensions(), (33, 33));
        assert_eq!(
            (wm.get_pixel(0, 0).0[0], wm.get_pixel(32, 0).0[0]),
            (255, 0)
        );

        let r = export_profile(
            EngineProfile::Unreal,
            &h,
            &[],
            &dir.path().join("unreal"),
            None,
        )
        .expect("unreal");
        assert_eq!(
            r.files,
            [
                "heightmap.png",
                "heightmap.png.jd-height.json",
                "ao.png",
                "README.md"
            ]
        );
        assert_eq!(r.notes.len(), 1, "33 is not an Unreal size");
        let z = r.settings.unreal_z_scale.expect("z");
        assert!((z - 352.0 * 100.0 / 512.0).abs() < 1e-3, "{z}");
        assert!((r.settings.unreal_location_z_cm.expect("loc") - 27600.0).abs() < 1e-2);
        let png = image::open(dir.path().join("unreal/heightmap.png"))
            .expect("png")
            .into_luma16();
        assert_eq!(
            png.get_pixel(0, 32).0[0],
            0,
            "row 0 = north: the south-west minimum is on the last row"
        );

        let mut bad = Heightfield::new(16, 16, 64, 0).expect("hf");
        bad.fill_with(|_, _| 1.0);
        assert!(
            export_profile(
                EngineProfile::Unity,
                &h,
                &[("x".into(), &bad)],
                &dir.path().join("bad"),
                None
            )
            .is_err()
        );
        assert!(
            export_profile(
                EngineProfile::Unity,
                &h,
                &[("../x".into(), &m)],
                &dir.path().join("bad2"),
                None
            )
            .is_err()
        );
    }
}

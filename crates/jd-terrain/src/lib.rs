//! Terrain data and generators.
//!
//! [`Heightfield`] is an f32 raster stored as tiles with halos (ADR-0005) so
//! every kernel runs per tile with bounded memory. Generators are deterministic
//! for a given seed and independent of tiling or thread count (ADR-0007).
//! Export writes the formats engines actually consume (`docs/architecture/08-io-formats.md`).

pub mod aeolian;
pub mod bathymetry;
pub mod cavegen;
pub mod caves;
pub mod cliffs;
pub mod climate;
pub mod coastal;
pub mod debris;
pub mod decimate;
pub mod detail;
pub use detail::{Packs, TextureFiles, TextureSet, Tiling, palette, palette_file};
mod dist;
pub mod droplet;
pub mod export;
pub mod falls;
pub mod fbx;
pub mod flow;
pub mod fx;
pub mod glacier;
pub mod heightfield;
pub mod import;
pub mod karst;
pub mod landform;
pub mod lava;
pub mod masks;
pub mod mesh;
pub mod network;
pub mod noise;
pub mod ocean;
pub mod preview;
pub mod profiles;
pub mod rain;
pub mod roads;
pub mod rocks;
pub mod scatter;
pub mod sculpt;
pub mod seabed;
pub mod sim;
pub mod sky;
pub mod snowpack;
pub mod spline;
pub mod transform;
pub use transform::{RegionShape, RegionTransform, TransformKind, apply_transforms};
pub mod vector;
pub mod water;
pub mod wetland;
pub use vector::{Polyline, contour_lines, geojson_lines, river_polylines};
pub use wetland::{
    MAX_WETLAND_WATER_M, WetlandParams, WetlandResult, height_above_drainage, wetland,
};
pub mod stamp;
pub mod strata;
pub mod wind;
pub mod yardang;

pub use aeolian::{AeolianParams, aeolian_transport, aeolian_transport_with};
pub use bathymetry::{BathymetryParams, bathymetry, bathymetry_with};
pub use cavegen::{
    CaveKind, CaveParams, Generated, Ground, cave_in_terrain, generate_cave, mask_points,
    thin_by_cover,
};
pub use caves::{
    CaveField, CaveSystem, Chamber, Entrance, EntranceKind, Passage, Profile, Speleothem,
    SpeleothemKind, SpeleothemParams, append_mesh, auto_voxel_for, auto_voxel_m, cave_mesh,
    cave_plan, entrance_holes, place_speleothems, speleothem_mesh, wall_area_m2,
};
pub use cliffs::{CliffParams, Cliffs, cliff_mesh};
pub use climate::{SnowParams, snow_cover};
pub use coastal::{CoastalParams, coastal_erode, coastal_erode_budget, coastal_erode_with};
pub use debris::{DebrisParams, DebrisResult, rockfall};
pub use decimate::decimate;
pub use droplet::{DropletParams, DropletResult, droplet_erode};
pub use export::{
    ExportOptions, GeoRef, HeightmapFormat, epsg_code, export_heightmap, export_heightmap_geo,
    sidecar_path,
};
pub use falls::{FallsParams, FallsResult, Waterfall, waterfalls};
pub use flow::{
    FlowMethod, carve_rivers, carve_rivers_area, carve_rivers_sourced, carve_rivers_with,
    d8_receivers, fill_depressions, fill_depressions_with, flow_accumulation,
    flow_accumulation_sourced, flow_accumulation_with, river_water, sea_level, wetness_index,
    wetness_index_with,
};
pub use glacier::{Glaciation, GlacierParams, glaciate};
pub use heightfield::{Heightfield, HeightfieldStats, Tile, TileCoord};
pub use import::{
    ForeignImport, GeoTags, geotiff_tags, looks_normalised, read_foreign, read_foreign_with_tags,
    resample_to_world, resample_to_world_geo,
};
pub use karst::{KarstParams, Sinkhole, SinkholeProfile, karst_sinkholes};
pub use landform::{Fingerprint, GEOMORPHON_NAMES, SlopeStats, fingerprint, geomorphons};
pub use lava::{LavaParams, LavaResult, LavaVent, lava_flow};
pub use masks::{
    MatchMode, NavBox, Pattern, Rule, TerrainAction, aspect_mask, blocked_boxes, edge_fade, heal,
    insolation, match_reference, occlusion_mask, pattern_mask, rule_mask, seamless, terrain_action,
    walkable, wet_ground,
};
pub use mesh::{
    BakedMaps, Blend, GridMesh, MaterialLayer, MeshExportReport, MeshTopology, auto_step,
    bake_maps, bake_maps_with, export_collision, export_glb, export_mesh, export_mesh_lods,
    export_mesh_lods_with, export_mesh_lods_with_holes, export_mesh_with, export_mesh_with_holes,
    export_obj, export_ply, export_stl, export_usda, export_usdc, export_usdz, mesh_topology,
    min_filter, write_usdc,
};
pub use network::{Mouths, NetworkParams, hydrology_first};
pub use noise::{FractalKind, NoiseKind, NoiseParams, generate_noise};
pub use ocean::{
    WaterLook, WaterMaps, WaveComponent, WaveParams, WaveSpectrum, bake_water, bake_water_with,
    bake_wave_displacement, bake_wave_normal, surface_current, water_colour, wave_exposure,
    wave_refraction, wave_spectrum,
};
pub use profiles::{
    EngineProfile, ProfileMaterial, ProfileReport, ProfileSettings, export_profile,
    export_profile_tiled, export_profile_with, export_profile_with_holes, tile_of, tile_span,
};
pub use rain::{RainParams, orographic_rain};
pub use roads::road_ribbon;
pub use rocks::{RockParams, rock_mesh};
pub use scatter::{
    ScatterParams, ScatterPoint, exclude_near, parse_points_csv, read_points_csv, scatter_points,
    write_points, write_points_engine, write_points_with,
};
pub use sculpt::{
    BrushAlpha, LayerArea, LayerSettings, Stroke, StrokeMode, StrokeShape, apply_layer_settings,
    apply_strokes,
};
pub use seabed::{SeabedParams, classify_seabed, classify_seabed_current, classify_seabed_with};
pub use sim::{
    HydraulicParams, HydraulicResult, StreamPowerParams, THERMAL_MAX_RATE, hydraulic_erode,
    hydraulic_erode_layered, hydraulic_erode_with, slope_mask, stream_power_erode,
    stream_power_erode_with, thermal_erode, thermal_erode_tiled, thermal_erode_with,
};
pub use sky::{HdriPreview, Sky, SkyParams, bake_sky_hdri, load_hdri_preview, sky_preview_png};
pub use snowpack::{SnowpackParams, snowpack};
pub use spline::{SplineMode, SplineParams, apply_spline};
pub use stamp::{
    BomberParams, PlaceOp, Placement, PolygonParams, Primitive, PrimitiveParams, bomb_placements,
    place_polygon, place_primitive, place_primitive_into, place_stamp, place_stamp_into,
};
pub use strata::{StrataParams, strata_hardness};
pub use water::{FallSheet, FlowMap, MANNING_N, fall_sheets, flow_map, water_surface};
pub use wind::terrain_wind;
pub use yardang::{YardangParams, wind_abrasion};

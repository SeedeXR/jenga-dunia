//! A fixed world drawn by the viewport alone (no engine, no panels): a cliff coast with a beach, a
//! plateau with a waterfall, detail tiles on the ground. Every frame is the same frame.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, missing_docs)]

use eframe::egui_wgpu::RenderState;
use egui_kittest::Harness;
use jd_studio::viewport::{Camera, Detail, FallSheet, Image, Maps, Sea, Viewport};
use jd_terrain::Heightfield;

pub const N: u32 = 256;
pub const EXTENT: [f32; 2] = [1024.0, 1024.0];
pub const CELL: f32 = 4.0;

/// The ground: sea in the west, a cliff in the south and a beach in the north, a plateau with a step
/// (the fall) in the east.
pub fn ground() -> Heightfield {
    let mut h = Heightfield::new(N, N, 64, 0).unwrap();
    h.fill_with(|x, y| {
        let (u, v) = (x as f32 / N as f32, y as f32 / N as f32);
        let wave = 6.0 * (u * 23.0).sin() * (v * 17.0).cos() + 3.0 * (u * 61.0 + v * 47.0).sin();
        let shore = 0.35 + 0.03 * (v * 19.0).sin();
        let cliff = v < 0.55;
        let land = u - shore;
        if land < 0.0 {
            if cliff {
                -25.0 + wave * 0.3
            } else {
                (land * 220.0).max(-25.0)
            }
        } else if u > 0.72 && v < 0.5 {
            130.0 + wave
        } else if cliff {
            40.0 + 60.0 * land + wave
        } else {
            (land * 160.0).min(60.0) + wave * (land * 6.0).min(1.0)
        }
    });
    h
}

pub fn sea() -> Sea {
    Sea {
        level_m: 0.0,
        visibility_m: 15.0,
        tint: [0.1, 0.35, 0.4],
        breaking_depth_m: 3.0,
        waves: Vec::new(),
        waves_m: None,
    }
}

pub fn fall() -> FallSheet {
    FallSheet {
        lip: [738.0, 330.0, 130.0],
        base: [728.0, 330.0, 66.0],
        width_m: 26.0,
    }
}

fn image(png: &[u8]) -> Image {
    use base64::Engine as _;
    Image::from_png_base64(&base64::engine::general_purpose::STANDARD.encode(png)).unwrap()
}

/// Baked maps with one detail tile everywhere.
pub fn maps(h: &Heightfield, detail: impl Fn(&jd_terrain::mesh::BakedMaps) -> Detail) -> Maps {
    let layer = jd_terrain::MaterialLayer {
        mask: None,
        albedo: [0.62, 0.5, 0.36],
        roughness: 0.9,
        emissive: [0.0; 3],
        detail: Some(jd_terrain::detail::Detail {
            tile_m: 24.0,
            bump: 0.6,
            contrast: 0.5,
            seed: 3,
            px: 256,
        }),
        texture: None,
        blend: Default::default(),
    };
    let m = jd_terrain::bake_maps_with(h, [1024.0, 1024.0], 512, &[layer]).unwrap();
    Maps {
        albedo: image(&m.albedo),
        normal: image(&m.normal),
        roughness: image(&m.roughness),
        emissive: None,
        details: vec![detail(&m)],
        detail_weights: m.detail_weights.as_deref().map(image),
        multiply: None,
    }
}

pub fn tile(m: &jd_terrain::mesh::BakedMaps, k: &str) -> Image {
    let t = &m.details[0].1;
    image(match k {
        "albedo" => &t.albedo,
        "height" => &t.height,
        _ => &t.normal,
    })
}

struct App {
    viewport: Viewport,
    rs: Option<RenderState>,
}
impl eframe::App for App {
    fn ui(&mut self, ui: &mut eframe::egui::Ui, frame: &mut eframe::Frame) {
        self.rs = frame.wgpu_render_state().cloned();
        self.viewport.show(ui, frame.wgpu_render_state());
    }
}

/// The image `set` leads to, `size` points across, as (width, height, RGBA).
pub fn shot(size: [f32; 2], set: impl FnOnce(&mut Viewport)) -> (u32, u32, Vec<u8>) {
    let mut viewport = Viewport::default();
    let h = ground();
    viewport.set_terrain(&jd_terrain::preview::preview_u16(&h, 0), EXTENT);
    viewport.set_sea(Some(sea()));
    set(&mut viewport);
    let mut app = Harness::builder()
        .with_size(size)
        .with_max_steps(64)
        .wgpu()
        .build_eframe(move |_| App { viewport, rs: None });
    app.run_steps(3);
    let app = app.state();
    app.viewport
        .capture(app.rs.as_ref().expect("a GPU"))
        .expect("an image")
}

pub fn view(theta: f32, phi: f32, radius: f32, at: [f32; 3]) -> Camera {
    Camera {
        theta,
        phi,
        radius,
        centre_x: at[0],
        centre_y: at[1],
        centre_z: at[2],
        ..Camera::fit(EXTENT)
    }
}

/// Milliseconds per frame, sorted: `frames` of what `set` leads to, a sixtieth of a second apart,
/// each waited for on the GPU.
pub fn frame_ms(size: [f32; 2], frames: u32, set: impl FnOnce(&mut Viewport)) -> Vec<f64> {
    let mut viewport = Viewport::default();
    viewport.set_terrain(&jd_terrain::preview::preview_u16(&ground(), 0), EXTENT);
    viewport.set_sea(Some(sea()));
    set(&mut viewport);
    let mut app = Harness::builder()
        .with_size(size)
        .with_max_steps(64)
        .wgpu()
        .build_eframe(move |_| App { viewport, rs: None });
    app.run_steps(5);
    let mut ms: Vec<f64> = (0..frames)
        .map(|i| {
            // A camera on the move, as in a flythrough: every frame is drawn anew.
            let v = &mut app.state_mut().viewport;
            v.at_seconds = Some(1.0 + i as f32 / 60.0);
            let mut camera = v.camera;
            camera.theta += 1e-3;
            v.set_camera(camera);
            let start = std::time::Instant::now();
            app.step();
            let rs = app.state().rs.as_ref().expect("a GPU");
            rs.device
                .poll(eframe::wgpu::PollType::wait_indefinitely())
                .expect("the GPU answers");
            start.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    ms
}

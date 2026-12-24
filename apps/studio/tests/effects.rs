//! The viewport's effects on a fixed world (`scene`): each changes the image where it should and
//! nowhere else, and off means off. `JD_OUT=<dir>` keeps the images to look at.
#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

mod scene;

use jd_studio::viewport::{Camera, Detail, FxPlan, Image, Viewport};
use jd_terrain::Heightfield;
use jd_terrain::fx::{Effects, Scene};

type Shot = (u32, u32, Vec<u8>);
const SIZE: [f32; 2] = [900.0, 560.0];

fn keep(name: &str, s: &Shot) {
    if let Ok(dir) = std::env::var("JD_OUT") {
        image::save_buffer(
            format!("{dir}/{name}.png"),
            &s.2,
            s.0,
            s.1,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
}

fn coast() -> Camera {
    scene::view(-0.9, 1.15, 700.0, [0.0, 30.0, 100.0])
}
fn waterfall() -> Camera {
    scene::view(-1.25, 1.35, 210.0, [205.0, 95.0, 182.0])
}
fn shore() -> Camera {
    scene::view(-1.0, 1.32, 190.0, [-140.0, 10.0, 130.0])
}

fn grey(h: &Heightfield) -> Image {
    let rgba = (0..scene::N)
        .flat_map(|y| (0..scene::N).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let v = (h.get(x, y).clamp(0.0, 1.0) * 255.0) as u8;
            [v, v, v, 255]
        })
        .collect();
    Image {
        size: [scene::N; 2],
        rgba,
    }
}

/// The core's plan for the fixed world, as Studio receives it.
fn plan(fx: &Effects) -> FxPlan {
    let h = scene::ground();
    let mut depth = h.clone();
    depth.fill_with(|x, y| (-h.get(x, y)).max(0.0));
    let s = [scene::CELL; 2];
    let open = jd_terrain::wave_exposure(
        &{
            let mut o = h.clone();
            o.fill_with(|x, y| f32::from(u8::from(h.get(x, y) < 0.0)));
            o
        },
        s,
        270.0,
        1.0,
    )
    .unwrap();
    let waves = jd_terrain::wave_spectrum(&jd_terrain::WaveParams {
        wind_speed_mps: 14.0,
        fetch_km: Some(200.0),
        wind_azimuth_deg: 270.0,
    })
    .unwrap();
    // Lava down the middle of the southern plateau.
    let blob = |x: u32, y: u32| {
        let (u, v) = (x as f32 / 256.0, y as f32 / 256.0);
        let d = (v - 0.25 - 0.04 * (u * 25.0).sin()).abs() / 0.09;
        if u > 0.45 && u < 0.7 {
            (1.0 - d).max(0.0)
        } else {
            0.0
        }
    };
    let (mut lava, mut heat) = (h.clone(), h.clone());
    lava.fill_with(|x, y| 4.0 * blob(x, y).min(0.6));
    heat.fill_with(|x, y| (blob(x, y) * 2.2).min(1.0));
    let map = jd_terrain::fx::lava_flow_map(&h, &lava, &heat, s, 2600.0, 300.0, 3.0).unwrap();
    FxPlan {
        emitters: jd_terrain::fx::plan(
            fx,
            &Scene {
                height: &h,
                extent_m: [1024.0, 1024.0],
                wind: [270.0, 14.0],
                sea: Some((&depth, &open, 0.0)),
                waves: Some(&waves),
                water: None,
                falls: &[scene::fall()],
                vents: &[([600.0, 260.0], 30.0)],
                sand: None,
            },
        )
        .unwrap(),
        occlusion: Some(grey(
            &jd_terrain::occlusion_mask(&h, s, fx.light.ao_reach_m as f32).unwrap(),
        )),
        dust: Some(grey(
            &jd_terrain::fx::dust_deposit(&h, s, 270.0, 100.0).unwrap(),
        )),
        lava: Some(Image {
            size: map.size,
            rgba: map.rgba.clone(),
        }),
        water: None,
        speeds: [0.0, map.max_speed_mps],
        lava_colors: [1100.0, 1200.0, 1300.0, 1400.0].map(jd_terrain::fx::blackbody),
    }
}

/// The world with `set`'s effects, textured, seen by `camera` at `t` seconds.
fn draw(name: &str, camera: Camera, t: f32, set: impl FnOnce(&mut Effects)) -> Shot {
    let mut fx = Effects::default();
    set(&mut fx);
    let p = plan(&fx);
    let s = scene::shot(SIZE, |v: &mut Viewport| {
        v.camera = camera;
        v.at_seconds = Some(t);
        v.set_maps(Some(scene::maps(&scene::ground(), |m| Detail {
            albedo: scene::tile(m, "albedo"),
            normal: scene::tile(m, "normal"),
            height: Some(scene::tile(m, "height")),
            tile_m: 24.0,
            tiling: [0.0; 4],
        })));
        v.set_falls(vec![scene::fall()]);
        v.set_effects(fx.clone());
        v.set_fx_plan(p);
    });
    keep(name, &s);
    s
}

fn off(camera: Camera) -> Shot {
    draw("off", camera, 1.0, |_| {})
}

/// Mean brightness 0..255 over the rectangle `[x0, y0, x1, y1]` (shares of the image).
fn light(s: &Shot, r: [f32; 4]) -> f32 {
    let (w, h) = (s.0 as f32, s.1 as f32);
    let (mut sum, mut n) = (0.0f64, 0.0);
    for y in (r[1] * h) as u32..(r[3] * h) as u32 {
        for x in (r[0] * w) as u32..(r[2] * w) as u32 {
            let k = ((y * s.0 + x) * 4) as usize;
            sum += s.2[k..k + 3].iter().map(|c| f64::from(*c)).sum::<f64>() / 3.0;
            n += 1.0;
        }
    }
    (sum / n) as f32
}

/// Share of pixels that differ by more than `by` levels.
fn changed(a: &Shot, b: &Shot, by: u8) -> f32 {
    let n =
        a.2.chunks(4)
            .zip(b.2.chunks(4))
            .filter(|(p, q)| (0..3).any(|c| p[c].abs_diff(q[c]) > by))
            .count();
    n as f32 / (a.0 * a.1) as f32
}

#[test]
fn shadows_fall_and_soften_with_the_suns_size() {
    let plain = off(coast());
    let hard = draw("shadows", coast(), 1.0, |f| f.light.shadows = 1.0);
    let soft = draw("shadows_soft", coast(), 1.0, |f| {
        (f.light.shadows, f.light.sun_angle_deg) = (1.0, 8.0)
    });
    let part = changed(&plain, &hard, 6);
    assert!(
        (0.01..0.6).contains(&part),
        "shadows change {part} of the image"
    );
    assert!(light(&hard, [0.0, 0.2, 1.0, 1.0]) < light(&plain, [0.0, 0.2, 1.0, 1.0]));
    assert!(changed(&hard, &soft, 6) > 0.005);
}

#[test]
fn occlusion_darkens_hollows() {
    let plain = off(coast());
    let ao = draw("ao", coast(), 1.0, |f| f.light.ao = 1.0);
    assert!(changed(&plain, &ao, 3) > 0.02);
    assert!(light(&ao, [0.0, 0.2, 1.0, 1.0]) < light(&plain, [0.0, 0.2, 1.0, 1.0]));
}

#[test]
fn haze_and_storms_fill_the_air() {
    let plain = off(coast());
    let haze = draw("haze", coast(), 1.0, |f| {
        (f.light.volumetric, f.light.shadows) = (0.8, 1.0)
    });
    let storm = draw("storm", coast(), 1.0, |f| {
        (f.dust.storm, f.light.shadows) = (1.0, 1.0)
    });
    assert!(changed(&plain, &haze, 6) > 0.3 && changed(&plain, &storm, 6) > 0.5);
    // Dust is the colour of the ground it came from: more red than blue where the sky was blue.
    let k = ((storm.1 / 8 * storm.0 + storm.0 / 2) * 4) as usize;
    assert!(storm.2[k] > storm.2[k + 2], "{:?}", &storm.2[k..k + 3]);
}

#[test]
fn displacement_and_noise_change_the_grounds_relief() {
    let near = || scene::view(-0.6, 1.2, 90.0, [60.0, 62.0, 200.0]);
    let plain = off(near());
    let tiles = draw("parallax", near(), 1.0, |f| f.surface.parallax_m = 1.0);
    // The noise relief belongs to steep ground: seen on the sea cliff.
    let rock = off(shore());
    let noise = draw("noise", shore(), 1.0, |f| {
        (f.surface.noise_m, f.surface.noise_size_m) = (3.0, 14.0)
    });
    assert!(
        changed(&plain, &tiles, 8) > 0.1 && changed(&rock, &noise, 8) > 0.05,
        "{} {}",
        changed(&plain, &tiles, 8),
        changed(&rock, &noise, 8)
    );
}

#[test]
fn light_passes_through_pale_ground() {
    let plain = off(coast());
    let sss = draw("subsurface", coast(), 1.0, |f| f.surface.subsurface = 1.0);
    assert!(changed(&plain, &sss, 3) > 0.05);
}

#[test]
fn water_mirrors_the_land() {
    let plain = off(shore());
    let mirror = draw("mirror", shore(), 1.0, |f| f.water.reflection = 1.0);
    assert!(changed(&plain, &mirror, 8) > 0.05);
    // The falling water, up on the right, is no mirror.
    let sheet = [0.86, 0.06, 0.88, 0.18];
    assert!((light(&plain, sheet) - light(&mirror, sheet)).abs() < 3.0);
}

#[test]
fn falls_run_and_mist_hangs_at_their_foot() {
    let still = off(waterfall());
    let a = draw("falls_a", waterfall(), 1.0, |f| f.water.flow = 1.0);
    let b = draw("falls_b", waterfall(), 1.4, |f| f.water.flow = 1.0);
    assert!(
        changed(&still, &a, 8) > 0.01 && changed(&a, &b, 8) > 0.005,
        "{} {}",
        changed(&still, &a, 8),
        changed(&a, &b, 8)
    );
    let mist = draw("mist", waterfall(), 5.0, |f| {
        (f.water.flow, f.water.mist, f.water.spray) = (1.0, 1.0, 1.0)
    });
    assert!(changed(&a, &mist, 8) > 0.01);
}

#[test]
fn waves_burst_on_the_cliff() {
    let plain = off(shore());
    let surf = draw("surf", shore(), 4.0, |f| f.water.surf = 1.0);
    assert!(changed(&plain, &surf, 8) > 0.005);
}

#[test]
fn sand_and_dust_blow_and_dust_settles() {
    let plain = off(coast());
    let blow = draw("sand", coast(), 6.0, |f| {
        (f.dust.sand, f.dust.dust) = (1.0, 1.0)
    });
    draw(
        "sand_only",
        scene::view(-0.6, 1.3, 160.0, [60.0, 62.0, 200.0]),
        6.0,
        |f| f.dust.sand = 1.0,
    );
    let lie = draw("settled", coast(), 1.0, |f| f.dust.settle = 1.0);
    assert!(changed(&plain, &blow, 4) > 0.02 && changed(&plain, &lie, 4) > 0.05);
}

#[test]
fn lava_flows_glows_and_smokes() {
    let at = || scene::view(0.2, 1.0, 330.0, [80.0, 60.0, 255.0]);
    let plain = off(at());
    let a = draw("lava", at(), 1.0, |f| {
        (f.lava.flow, f.lava.boil, f.light.bloom) = (1.0, 0.8, 0.3)
    });
    let b = draw("lava_later", at(), 2.0, |f| {
        (f.lava.flow, f.lava.boil, f.light.bloom) = (1.0, 0.8, 0.3)
    });
    let smoke = draw("smoke", coast(), 30.0, |f| {
        (f.lava.flow, f.smoke.amount) = (1.0, 1.0)
    });
    assert!(changed(&plain, &a, 20) > 0.05 && changed(&a, &b, 6) > 0.01);
    assert!(changed(&off(coast()), &smoke, 8) > 0.02);
}

/// Milliseconds a frame takes to draw and finish on the GPU, per look:
/// `cargo test --release -p jd-studio --test effects frame_times -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, not a check"]
fn frame_times() {
    for (name, ..) in jd_terrain::fx::PRESETS {
        let fx = Effects::preset(name).unwrap();
        let p = plan(&fx);
        let ms = scene::frame_ms([1600.0, 1000.0], 60, |v: &mut Viewport| {
            v.camera = coast();
            v.at_seconds = Some(1.0);
            v.set_maps(Some(scene::maps(&scene::ground(), |m| Detail {
                albedo: scene::tile(m, "albedo"),
                normal: scene::tile(m, "normal"),
                height: Some(scene::tile(m, "height")),
                tile_m: 24.0,
                tiling: [0.0; 4],
            })));
            v.set_falls(vec![scene::fall()]);
            v.set_effects(fx.clone());
            v.set_fx_plan(p);
        });
        println!("{name:16} median {:.2} ms, worst {:.2} ms", ms[30], ms[59]);
    }
}

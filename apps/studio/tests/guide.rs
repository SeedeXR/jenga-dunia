//! The user guide's figures, rendered from Studio offscreen (plan P6, S4):
//! `JD_GUIDE_OUT=<dir> cargo test -p jd-studio --test guide -- --ignored --test-threads 1` writes
//! `<dir>/raw/<name>.png` and `<dir>/<name>.annot.json` per figure, then
//! `node apps/desktop/scripts/annotate.mjs <dir>/*.annot.json` draws the callouts into
//! `<dir>/<name>.png`. The callouts are placed on the controls they name (their accessible label),
//! so a layout change moves them with it.
#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{Rect, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{Queryable, by};
use jd_core::{Context, Request};
use jd_ipc::Server;
use jd_studio::{Options, StudioApp};
use serde_json::{Value, json};

mod common;
use common::*;

const SIZE: [f32; 2] = [1440.0, 900.0];

/// A guide world: 4096 m at 1024², seed 42, generated — the desktop guide's.
fn world(dir: &std::path::Path) -> Arc<Server> {
    world_of(dir, 4096.0, 1024)
}

/// A generated world of `extent` metres at `res`² (the slow simulations run on smaller grids).
fn world_of(dir: &std::path::Path, extent: f64, res: u32) -> Arc<Server> {
    let server = Server::bind(jd_plugins::registry(), Context::default()).expect("bind");
    let world = json!({ "resolution_px": [res, res], "extent_m": [extent, extent], "tile_size": 512, "halo": 4, "origin": [0, 0], "seed": 42 });
    for (op, params) in [
        (
            "project.create",
            json!({ "path": dir.join("Hills.jdproj"), "name": "Hills", "world": world }),
        ),
        ("graph.evaluate", json!({ "lod": 0 })),
    ] {
        let r = server.invoke(Request::new(op, params));
        assert!(r.error.is_none(), "{op}: {:?}", r.error);
    }
    Arc::new(server)
}

fn studio(server: Arc<Server>) -> Harness<'static, StudioApp> {
    Harness::builder()
        .with_size(SIZE)
        .with_max_steps(64)
        .with_render_cursor(false)
        .wgpu()
        .with_context_setup(jd_studio::theme::install)
        .build_eframe(move |cc| StudioApp::new(cc, server, Options::default()))
}

/// Settle on a shown terrain with its maps and sky.
fn ready(h: &mut Harness<'static, StudioApp>) {
    settle(h, |a| {
        a.viewport.info().is_some()
            && a.viewport.maps_px().is_some()
            && a.viewport.sky_px().is_some()
    });
    h.run_steps(4);
}

/// A callout: the control (its accessible label, or a part of it) and the caption.
struct Callout(&'static str, &'static str);

/// Render the window as `name` with numbered callouts on the controls they name.
fn shot(h: &mut Harness<'static, StudioApp>, name: &str, callouts: &[Callout]) {
    let out = PathBuf::from(std::env::var("JD_GUIDE_OUT").expect("JD_GUIDE_OUT=<dir>"));
    std::fs::create_dir_all(out.join("raw")).unwrap();
    // Nothing running (no "working…" in the header), and a few frames for the camera and fades.
    settle(h, |_| true);
    h.run_steps(4);
    let img = render(h);
    let ppp = img.width() as f32 / SIZE[0];
    let raw = out.join("raw").join(format!("{name}.png"));
    img.save(&raw).unwrap();
    // The largest match: a field over its own label ("Path" names both).
    let rect = |label: &str| -> Rect {
        let exact: Vec<Rect> = h.query_all(by().label(label)).map(|n| n.rect()).collect();
        let all = if exact.is_empty() {
            h.query_all(by().label_contains(label))
                .map(|n| n.rect())
                .collect()
        } else {
            exact
        };
        all.into_iter()
            .max_by(|a, b| a.area().total_cmp(&b.area()))
            .unwrap_or_else(|| panic!("{name}: no control labelled {label:?}"))
    };
    let annotations: Vec<Value> = callouts
        .iter()
        .enumerate()
        .map(|(i, Callout(label, _what))| {
            let r = rect(label).expand(4.0);
            let [x, y, w, hgt] = [r.left(), r.top(), r.width(), r.height()].map(|v| (v * ppp).round());
            // The badge sits off the box's top-left corner, or inside the image when that corner is
            // at an edge. The callout's meaning is in the guide's numbered list, not on the image.
            let lx = if x < 36.0 { x + w + 18.0 } else { x - 18.0 };
            let ly = if y < 36.0 { y + hgt / 2.0 } else { y - 18.0 };
            json!({ "type": "box", "x": x, "y": y, "w": w, "h": hgt, "label": (i + 1).to_string(), "lx": lx, "ly": ly })
        })

        .collect();
    let spec =
        json!({ "src": raw, "out": out.join(format!("{name}.png")), "annotations": annotations });
    std::fs::write(
        out.join(format!("{name}.annot.json")),
        serde_json::to_vec_pretty(&spec).unwrap(),
    )
    .unwrap();
}

/// Scroll a column to a control and let the scroll settle.
fn show(h: &mut Harness<'static, StudioApp>, label: &str) {
    h.query_all(by().label(label))
        .next()
        .unwrap_or_else(|| panic!("no {label}"))
        .scroll_to_me();
    h.run_steps(8);
}

fn slider(h: &mut Harness<'static, StudioApp>, label: &str, key: eframe::egui::Key, n: usize) {
    h.get(by().role(Role::Slider).label_contains(label))
        .scroll_to_me();
    h.run_steps(4);
    h.get(by().role(Role::Slider).label_contains(label)).focus();
    h.run();
    for _ in 0..n {
        h.key_press(key);
        h.run();
    }
}

#[test]
#[ignore = "writes the user guide's figures (JD_GUIDE_OUT)"]
fn guide_basics() {
    // Empty: no project yet.
    let empty = Arc::new(Server::bind(jd_plugins::registry(), Context::default()).expect("bind"));
    let mut h = studio(empty);
    h.run_steps(8);
    shot(&mut h, "desktop-empty", &[]);

    let dir = tempfile::tempdir().unwrap();
    let mut h = studio(world(dir.path()));
    ready(&mut h);
    shot(&mut h, "desktop-generated", &[]);
    shot(
        &mut h,
        "tutorial-01-create-project",
        &[
            Callout("Path", "the project's folder (a .jdproj directory)"),
            Callout("New", "create it with the world below"),
            Callout("Generate terrain (⌘G)", "generate"),
            Callout("Show the log", "what ran, and the log behind it"),
        ],
    );
    show(&mut h, "Export heightmap");
    shot(
        &mut h,
        "tutorial-02-generated",
        &[
            Callout("viewport: wgpu", "the viewport readout"),
            Callout("Measure landform", "the shown layer's statistics"),
            Callout("Export heightmap", "export"),
        ],
    );

    // Settings, scrolled into view in the project column.
    show(&mut h, "Language");
    shot(
        &mut h,
        "desktop-settings",
        &[Callout(
            "Autosave (s)",
            "project settings, committed on leaving a field",
        )],
    );
    show(&mut h, "Project");

    // The project column collapsed to a strip: the viewport takes its room.
    h.get_by_label("Collapse the project panel to the edge")
        .click();
    h.run_steps(8);
    shot(
        &mut h,
        "desktop-docking",
        &[Callout("Show the project panel", "bring the panel back")],
    );
    h.get_by_label("Show the project panel").click();
    h.run_steps(8);

    // A low, warm sun.
    slider(&mut h, "Elevation", eframe::egui::Key::ArrowLeft, 23);
    settle(&mut h, |a| a.viewport.sky_px().is_some());
    h.run_steps(8);
    shot(
        &mut h,
        "desktop-sun",
        &[Callout(
            "Elevation 12°",
            "the sun's height; azimuth above it",
        )],
    );

    // The physical sky: orbit down to the horizon.
    let mut cam = h.state().viewport.camera;
    cam.phi = 1.42;
    h.state_mut().viewport.set_camera(cam);
    h.run_steps(8);
    shot(
        &mut h,
        "desktop-sky-dome",
        &[Callout("Turbidity", "haze of the physical sky")],
    );

    // Textured (PBR), back at the home view and a midday sun.
    h.get_by_label("Fit: back to the home view").click();
    slider(&mut h, "Elevation", eframe::egui::Key::ArrowRight, 23);
    settle(&mut h, |a| a.viewport.maps_px().is_some());
    h.run_steps(8);
    shot(
        &mut h,
        "desktop-pbr",
        &[Callout(
            "Textured (PBR)",
            "baked albedo, normal and roughness maps",
        )],
    );
}

/// An engine op that must succeed; its result.
fn ok(server: &Server, op: &str, params: Value) -> Value {
    let r = server.invoke(Request::new(op, params));
    assert!(r.error.is_none(), "{op}: {:?}", r.error);
    r.result.unwrap_or(Value::Null)
}

/// The first node of `kind` (its id).
fn node(server: &Server, kind: &str) -> Value {
    let g = ok(server, "graph.list", json!({}));
    g["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["kind"] == kind)
        .unwrap()["id"]
        .clone()
}

fn add(server: &Server, kind: &str, params: Value) -> Value {
    ok(
        server,
        "graph.add_node",
        json!({ "kind": kind, "params": params }),
    )["id"]
        .clone()
}

fn connect(server: &Server, from: &Value, port: &str, to: &Value, to_port: &str) {
    ok(
        server,
        "graph.connect",
        json!({ "from": from, "from_port": port, "to": to, "to_port": to_port }),
    );
}

/// Publish `from.port` as `layer` (a second output node).
fn publish(server: &Server, from: &Value, port: &str, layer: &str) {
    let out = add(server, "jd.output.height@1", json!({ "layer": layer }));
    connect(server, from, port, &out, "in");
}

/// Pick `option` in the combo box labelled `combo`.
fn choose(h: &mut Harness<'static, StudioApp>, combo: &str, option: &str) {
    h.get(by().role(Role::ComboBox).label(combo)).scroll_to_me();
    h.run_steps(4);
    h.get(by().role(Role::ComboBox).label(combo)).click();
    h.run();
    h.get_all(by().label(option)).last().unwrap().click();
    h.run_steps(2);
}

#[test]
#[ignore = "writes the user guide's figures (JD_GUIDE_OUT)"]
fn guide_hydrology() {
    let dir = tempfile::tempdir().unwrap();
    let server = world(dir.path());
    // noise → rivers → height; the rivers mask and a wetness index as their own layers.
    let rivers = ok(
        &server,
        "graph.splice",
        json!({ "layer": "height", "kind": "jd.hydrology.rivers@1", "params": {} }),
    )["id"]
        .clone();
    publish(&server, &rivers, "rivers", "rivers");
    let wet = add(&server, "jd.hydrology.wetness@1", json!({}));
    connect(&server, &rivers, "out", &wet, "in");
    publish(&server, &wet, "out", "wetness");
    ok(&server, "graph.evaluate", json!({ "lod": 0 }));
    let probe = server.clone();
    let mut h = studio(server);
    ready(&mut h);
    shot(&mut h, "desktop-rivers", &[Callout("layer", "")]);
    choose(&mut h, "colour", "rivers");
    settle(&mut h, |a| a.viewport.overlay_on());
    shot(&mut h, "desktop-colour-by-layer", &[Callout("colour", "")]);
    choose(&mut h, "colour", "height ramp");
    // Scatter along the rivers.
    choose(&mut h, "Mask", "rivers");
    fill(&mut h, "Spacing (m)", "20");
    show(&mut h, "Place");
    h.get_by_label("Place").click();
    settle(&mut h, |a| a.viewport.instance_count() > 0);
    shot(
        &mut h,
        "desktop-scatter",
        &[Callout("Mask", ""), Callout("Place", "")],
    );
    // Paint density on the wetness mask: the brush armed on a clamped strokes node.
    choose(&mut h, "Mask", "wetness");
    show(&mut h, "Paint density");
    h.get_by_label("Paint density").click();
    settle(&mut h, |a| a.viewport.tool.is_some());
    // The brush panel opened above the Scatter section: scroll its button back into view.
    show(&mut h, "Paint density");
    shot(
        &mut h,
        "desktop-paint-density",
        &[Callout("Paint density", ""), Callout("Sculpting:", "")],
    );
    h.get_by_label("Sculpting: drag on the terrain to paint a stroke (click to stop)")
        .click();
    h.run_steps(2);

    // A sea at 250 m on the carved terrain; then murky water; then a gale.
    let sea = add(
        &probe,
        "jd.hydrology.sea_level@1",
        json!({ "level_m": 250.0 }),
    );
    connect(&probe, &rivers, "out", &sea, "in");
    settle(&mut h, |a| a.viewport_readout().contains(" · sea 250 m"));
    shot(
        &mut h,
        "desktop-sea-level",
        &[Callout("viewport: wgpu", "")],
    );
    ok(
        &probe,
        "graph.set_param",
        json!({ "id": sea, "key": "visibility_m", "value": 4.0 }),
    );
    ok(
        &probe,
        "graph.set_param",
        json!({ "id": sea, "key": "tint", "value": [0.12, 0.42, 0.36] }),
    );
    // Down to the shore, close enough to read the water's colour and the surf.
    let mut cam = h.state().viewport.camera;
    (cam.radius, cam.phi) = (0.4 * cam.size, 1.2);
    h.state_mut().viewport.set_camera(cam);
    settle(&mut h, |_| true);
    shot(&mut h, "desktop-water-clarity", &[]);
    ok(
        &probe,
        "graph.set_param",
        json!({ "id": sea, "key": "wind_speed_mps", "value": 20.0 }),
    );
    settle(&mut h, |a| a.viewport_readout().contains(" · waves "));
    shot(&mut h, "desktop-waves", &[Callout("viewport: wgpu", "")]);
    h.get_by_label("Fit: back to the home view").click();

    // The seabed under that sea, coloured by class; then the bathymetry's filled floor.
    let seabed = add(&probe, "jd.biome.seabed@1", json!({ "level_m": 250.0 }));
    connect(&probe, &rivers, "out", &seabed, "in");
    publish(&probe, &seabed, "seabed", "seabed");
    ok(
        &probe,
        "graph.set_param",
        json!({ "id": sea, "key": "level_m", "value": 0.0 }),
    );
    ok(&probe, "graph.evaluate", json!({ "lod": 0 }));
    settle(&mut h, |a| a.layers().iter().any(|l| l == "seabed"));
    choose(&mut h, "colour", "seabed");
    settle(&mut h, |a| a.viewport.overlay_on());
    shot(&mut h, "desktop-seabed", &[Callout("colour", "")]);
    let bathy = add(&probe, "jd.ocean.bathymetry@1", json!({ "level_m": 250.0 }));
    connect(&probe, &rivers, "out", &bathy, "in");
    connect(&probe, &seabed, "seabed", &bathy, "seabed");
    publish(&probe, &bathy, "out", "floor");
    ok(&probe, "graph.evaluate", json!({ "lod": 0 }));
    settle(&mut h, |a| a.layers().iter().any(|l| l == "floor"));
    choose(&mut h, "layer", "floor");
    settle(&mut h, |a| a.layer() == Some("floor"));
    shot(&mut h, "desktop-bathymetry", &[Callout("layer", "")]);
}

#[test]
#[ignore = "writes the user guide's figures (JD_GUIDE_OUT)"]
fn guide_layers_and_project() {
    // Snow: a cover mask published beside the height, the terrain coloured by it.
    let dir = tempfile::tempdir().unwrap();
    let server = world(dir.path());
    let noise = node(&server, "jd.noise.fbm@1");
    // The snow line lowered to 300 m (as the biomes e2e does): the default sits above this world.
    let snow = add(
        &server,
        "jd.climate.snow@1",
        json!({ "snow_line_m": 300.0 }),
    );
    connect(&server, &noise, "out", &snow, "in");
    publish(&server, &snow, "snow", "snow");
    ok(&server, "graph.evaluate", json!({ "lod": 0 }));
    let mut h = studio(server);
    ready(&mut h);
    choose(&mut h, "colour", "snow");
    settle(&mut h, |a| a.viewport.overlay_on());
    shot(&mut h, "desktop-snow", &[Callout("colour", "")]);

    // The layer stack: a terrace on the noise, and the snowpack beside the output.
    let dir = tempfile::tempdir().unwrap();
    let server = world(dir.path());
    ok(
        &server,
        "graph.splice",
        json!({ "layer": "height", "kind": "jd.filter.terrace@1", "params": {} }),
    );
    ok(&server, "graph.add_simulation", json!({ "which": "snow" }));
    ok(&server, "graph.evaluate", json!({ "lod": 0 }));
    let mut h = studio(server);
    ready(&mut h);
    show(&mut h, "Search layers");
    shot(
        &mut h,
        "desktop-stack",
        &[
            Callout("Layer kind", ""),
            Callout("Remove filter.terrace", ""),
        ],
    );

    // Tasks and diagnostics with their results.
    show(&mut h, "Environment");
    for (button, op) in [
        ("Environment", "diag.env: ok"),
        ("Cache GC", "project.cache_gc: ok"),
        ("Bench 256²", "diag.bench: ok"),
    ] {
        h.get_by_label(button).click();
        h.run_steps(1);
        settle(&mut h, |a| a.log_lines().any(|l| l.text.starts_with(op)));
    }
    show(&mut h, "Bench 256²");
    shot(
        &mut h,
        "desktop-diagnostics",
        &[Callout("no running jobs", ""), Callout("Environment", "")],
    );

    // Import: an EXR export back as a heightmap node.
    show(&mut h, "Export heightmap");
    h.get_by_label("Export heightmap").click();
    h.run_steps(1);
    settle(&mut h, |_| true);
    let exr = dir.path().join("Hills.jdproj/exports/height.exr");
    fill(&mut h, "Import", &exr.display().to_string());
    h.get_by_label("Import this file (⌘I opens a dialog)")
        .click();
    h.run_steps(1);
    settle(&mut h, |a| {
        a.log_lines()
            .any(|l| l.text.starts_with("project.import_asset: ok"))
    });
    show(&mut h, "Project");
    shot(
        &mut h,
        "desktop-import",
        &[Callout("Import", ""), Callout("Show the log", "")],
    );
}

/// Move the camera: `radius` as a share of the world, `phi` from straight up.
fn frame(h: &mut Harness<'static, StudioApp>, radius: f32, phi: f32) {
    let mut cam = h.state().viewport.camera;
    (cam.radius, cam.phi) = (radius * cam.size, phi);
    h.state_mut().viewport.set_camera(cam);
    h.run_steps(8);
}

#[test]
#[ignore = "writes the user guide's figures (JD_GUIDE_OUT)"]
fn guide_tools() {
    use eframe::egui::vec2;
    let dir = tempfile::tempdir().unwrap();
    let server = world(dir.path());
    let probe = server.clone();
    let mut h = studio(server);
    ready(&mut h);

    // Horizon: the skirt around the world, seen from low down.
    h.get(by().label_contains("Horizon:")).click();
    h.run_steps(1);
    settle(&mut h, |a| a.viewport_readout().contains("horizon"));
    frame(&mut h, 1.6, 1.42);
    settle(&mut h, |_| true);
    shot(&mut h, "desktop-horizon", &[Callout("Horizon:", "")]);
    h.get(by().label_contains("Horizon:")).click();
    h.get_by_label("Fit: back to the home view").click();
    h.run_steps(8);

    // Sculpt: the brush armed, one raise stroke across the middle.
    h.get_by_label("Sculpt: adds a stroke node before the output and paints with the brush")
        .click();
    h.run_steps(1);
    settle(&mut h, |a| a.viewport.tool.is_some());
    let r = h.state().viewport.rect();
    drag_on(
        &mut h,
        r.center() - vec2(120.0, 20.0),
        r.center() + vec2(120.0, 20.0),
    );
    settle(&mut h, |a| {
        a.log_lines()
            .any(|l| l.text.starts_with("graph.evaluate: ok"))
    });
    show(&mut h, "Brush mode");
    shot(
        &mut h,
        "tutorial-04-sculpt",
        &[Callout("Sculpting:", ""), Callout("Brush mode", "")],
    );
    h.get_by_label("Sculpting: drag on the terrain to paint a stroke (click to stop)")
        .click();
    h.run_steps(2);

    // Road: one drag lays the spline that flattens its bed, widened to 40 m to read at this scale.
    frame(&mut h, 0.7, 0.95);
    h.get(by().label_contains("Road:")).click();
    h.run();
    let r = h.state().viewport.rect();
    drag_on(
        &mut h,
        r.center() - vec2(260.0, -60.0),
        r.center() + vec2(240.0, -40.0),
    );
    settle(&mut h, |a| a.selected_node().is_some());
    let road = node(&probe, "jd.terrain.spline@1");
    ok(
        &probe,
        "graph.set_param",
        json!({ "id": road, "key": "width_m", "value": 40.0 }),
    );
    ok(&probe, "graph.evaluate", json!({ "lod": 0 }));
    settle(&mut h, |_| true);
    shot(&mut h, "desktop-road", &[Callout("Road:", "")]);
    h.get_by_label("Fit: back to the home view").click();
    h.run_steps(8);

    // Grid: a block of cells of the 16 × 16 grid levelled to 600 m, above the 0..500 m noise.
    h.get(by().label_contains("Grid tool:")).click();
    h.run();
    choose(&mut h, "Cells per side", "16");
    let r = h.state().viewport.rect();
    for dy in [-40.0, 0.0, 40.0] {
        drag_on(
            &mut h,
            r.center() + vec2(-50.0, dy),
            r.center() + vec2(50.0, dy),
        );
    }
    h.run();
    fill(&mut h, "Height (m)", "600");
    h.get_by_label("Set height").click();
    h.run_steps(1);
    settle(&mut h, |_| {
        ok(&probe, "graph.list", json!({}))["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| {
                n["kind"] == "jd.sculpt.strokes@1"
                    && n["params"]["strokes"]
                        .as_array()
                        .is_some_and(|s| s.iter().any(|s| s["shape"] == "square"))
            })
    });
    ok(&probe, "graph.evaluate", json!({ "lod": 0 }));
    let max = ok(&probe, "terrain.stats", json!({ "layer": "height" }))["stats"]["max"].clone();
    assert!(max.as_f64().is_some_and(|m| m > 599.0), "max {max}");
    settle(&mut h, |_| true);
    shot(
        &mut h,
        "desktop-grid",
        &[Callout("Cells per side", ""), Callout("Set height", "")],
    );
}

#[test]
#[ignore = "writes the user guide's figures (JD_GUIDE_OUT)"]
fn guide_layers_caves_and_materials() {
    // A karst cave under the hills, the terrain x-rayed to show it.
    let dir = tempfile::tempdir().unwrap();
    let mut h = studio(world_of(dir.path(), 2048.0, 512));
    ready(&mut h);
    show(&mut h, "Add cave");
    h.get_by_label("Add cave").click();
    h.run_steps(1);
    settle(&mut h, |a| a.viewport.cave_triangles() > 0);
    slider(&mut h, "X-ray", eframe::egui::Key::ArrowRight, 15);
    show(&mut h, "Add cave");
    shot(
        &mut h,
        "desktop-caves",
        &[Callout("Add cave", ""), Callout("X-ray 75 %", "")],
    );

    // Simulation layers: snow, then lava from the summit, coloured by its heat.
    let dir = tempfile::tempdir().unwrap();
    let mut h = studio(world_of(dir.path(), 2048.0, 256));
    ready(&mut h);
    for which in ["+ snow", "+ lava"] {
        show(&mut h, which);
        h.get_by_label(which).click();
        h.run_steps(1);
        settle(&mut h, |a| a.viewport.overlay_on());
    }
    settle(&mut h, |a| a.layers().iter().any(|l| l == "heat"));
    choose(&mut h, "colour", "heat");
    settle(&mut h, |a| a.viewport.overlay_on());
    show(&mut h, "+ snow");
    shot(
        &mut h,
        "desktop-simlayers",
        &[Callout("+ snow", ""), Callout("colour", "")],
    );

    // Materials: a layer masked by the snow; then its detail tile at 4 m.
    let dir = tempfile::tempdir().unwrap();
    let server = world_of(dir.path(), 2048.0, 512);
    let probe = server.clone();
    let mut h = studio(server);
    ready(&mut h);
    show(&mut h, "+ snow");
    h.get_by_label("+ snow").click();
    h.run_steps(1);
    settle(&mut h, |a| a.viewport.overlay_on());
    choose(&mut h, "colour", "height ramp");
    show(&mut h, "+ layer");
    h.get_by_label("+ layer").click();
    h.run_steps(1);
    settle(&mut h, |a| {
        a.log_lines()
            .any(|l| l.text.contains("with 1 material layer"))
    });
    choose(&mut h, "Material 1 mask", "snow");
    settle(&mut h, |_| {
        ok(&probe, "project.info", json!({}))["look"]["materials"][0]["mask"] == "snow"
    });
    settle(&mut h, |_| true);
    show(&mut h, "+ layer");
    shot(
        &mut h,
        "desktop-materials",
        &[Callout("Material 1 mask", ""), Callout("+ layer", "")],
    );
    show(&mut h, "Material 1 detail");
    h.get_by_label("Material 1 detail").click();
    h.run_steps(1);
    settle(&mut h, |a| a.viewport.detail_tiles() == 1);
    fill(&mut h, "Material 1 tile (m)", "4");
    h.key_press(eframe::egui::Key::Tab);
    h.run_steps(1);
    settle(&mut h, |_| true);
    frame(&mut h, 0.35, 1.1);
    settle(&mut h, |_| true);
    shot(
        &mut h,
        "desktop-materials-detail",
        &[
            Callout("Material 1 detail", ""),
            Callout("Material 1 tile (m)", ""),
        ],
    );
    // The same view with the tile's repetition hidden (detile, macro variation, cliff projection).
    show(&mut h, "Material 1 anti-tiling");
    h.get_by_label("Material 1 anti-tiling").click();
    h.run_steps(1);
    settle(&mut h, |_| {
        ok(&probe, "project.info", json!({}))["look"]["materials"][0]["tiling"]["detile"]
            .as_f64()
            .is_some_and(|d| (d - 0.6).abs() < 1e-6)
    });
    settle(&mut h, |_| true);
    shot(
        &mut h,
        "desktop-materials-anti-tiling",
        &[Callout("Material 1 anti-tiling", "")],
    );

    // Timeline growth: a population placed on the height, grown to t = 1.
    let dir = tempfile::tempdir().unwrap();
    let server = world(dir.path());
    let probe = server.clone();
    let mut h = studio(server);
    ready(&mut h);
    choose(&mut h, "Mask", "height");
    show(&mut h, "Grow with timeline");
    h.get(by().role(Role::CheckBox).label("Grow with timeline"))
        .click();
    h.run();
    h.get_by_label("Place").click();
    h.run_steps(1);
    settle(&mut h, |a| {
        a.log_lines()
            .any(|l| l.text.starts_with("terrain.scatter: ok"))
    });
    ok(&probe, "graph.set_time", json!({ "time": 1.0 }));
    ok(&probe, "graph.evaluate", json!({ "lod": 0 }));
    settle(&mut h, |a| a.viewport.instance_count() > 100);
    show(&mut h, "Grow with timeline");
    shot(
        &mut h,
        "desktop-timeline-growth",
        &[Callout("Grow with timeline", ""), Callout("Place", "")],
    );
}

#[test]
#[ignore = "writes the user guide's figures (JD_GUIDE_OUT)"]
fn guide_desert_and_network() {
    // A desert plain (the panel's preset), dunes blown over it and sinkholes between them.
    let dir = tempfile::tempdir().unwrap();
    let server = world_of(dir.path(), 2048.0, 512);
    let noise = node(&server, "jd.noise.fbm@1");
    let height = node(&server, "jd.output.height@1");
    for (key, value) in [
        ("feature_size_m", json!(1200)),
        ("octaves", json!(3)),
        ("gain", json!(0.5)),
        ("height_range_m", json!([0, 40])),
        ("seed", json!(3)),
    ] {
        ok(
            &server,
            "graph.set_param",
            json!({ "id": noise, "key": key, "value": value }),
        );
    }
    let dunes = add(&server, "jd.erosion.aeolian@1", json!({ "iterations": 60 }));
    let karst = add(
        &server,
        "jd.erosion.karst@1",
        json!({ "density_per_km2": 6, "max_slope_deg": 15 }),
    );
    connect(&server, &noise, "out", &dunes, "in");
    connect(&server, &dunes, "out", &karst, "in");
    connect(&server, &karst, "out", &height, "in");
    publish(&server, &karst, "sinkholes", "sinkholes");
    ok(&server, "graph.evaluate", json!({ "lod": 0 }));
    let mut h = studio(server);
    ready(&mut h);
    choose(&mut h, "colour", "sinkholes");
    settle(&mut h, |a| a.viewport.overlay_on());
    frame(&mut h, 0.5, 1.0);
    settle(&mut h, |_| true);
    shot(&mut h, "desktop-desert", &[Callout("colour", "")]);

    // A drainage network grown first, the terrain made from it, its rivers as a layer.
    let dir = tempfile::tempdir().unwrap();
    let server = world_of(dir.path(), 6400.0, 512);
    let noise = node(&server, "jd.noise.fbm@1");
    let height = node(&server, "jd.output.height@1");
    ok(&server, "graph.remove_node", json!({ "id": noise }));
    let net = add(
        &server,
        "jd.hydrology.network@1",
        json!({ "river_order": 4 }),
    );
    connect(&server, &net, "out", &height, "in");
    publish(&server, &net, "rivers", "rivers");
    ok(&server, "graph.evaluate", json!({ "lod": 0 }));
    let mut h = studio(server);
    ready(&mut h);
    choose(&mut h, "colour", "rivers");
    settle(&mut h, |a| a.viewport.overlay_on());
    shot(&mut h, "desktop-network", &[Callout("colour", "")]);
}

#[test]
#[ignore = "writes the user guide's figures (JD_GUIDE_OUT); fetches public Terrarium tiles"]
fn guide_real_world() {
    // The panel's default point: Nairobi, 2 km around, from AWS Terrain Tiles.
    let dir = tempfile::tempdir().unwrap();
    let mut h = studio(world_of(dir.path(), 2048.0, 512));
    ready(&mut h);
    h.get_by_label("Fetch the DEM").click();
    h.run_steps(1);
    settle(&mut h, |a| {
        a.log_lines()
            .any(|l| l.text.starts_with("graph.evaluate: ok") || l.text.contains(": E_"))
    });
    let errors: Vec<_> = h
        .state()
        .log_lines()
        .filter(|l| l.text.contains(": E_"))
        .map(|l| l.text.clone())
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    settle(&mut h, |_| true);
    shot(&mut h, "desktop-geo", &[Callout("Fetch the DEM", "")]);
}

/// A screen recording of a scripted flow (the guide's `videos/`): frames rendered offscreen at
/// 1440×900 with the pointer drawn, piped raw into ffmpeg (a PNG per frame takes seconds to encode
/// in a debug build) and written at 24 fps to `<JD_GUIDE_OUT>/videos/<name>.mp4`.
struct Film {
    name: &'static str,
    out: PathBuf,
    ffmpeg: Option<std::process::Child>,
    at: eframe::egui::Pos2,
}

impl Film {
    fn new(name: &'static str) -> Self {
        let out = PathBuf::from(std::env::var("JD_GUIDE_OUT").expect("JD_GUIDE_OUT=<dir>"))
            .join("videos");
        std::fs::create_dir_all(&out).unwrap();
        Self {
            name,
            out,
            ffmpeg: None,
            at: eframe::egui::pos2(720.0, 450.0),
        }
    }

    /// `n` frames, the app stepping between them (animations, engine replies).
    fn shoot(&mut self, h: &mut Harness<'static, StudioApp>, n: usize) {
        use std::io::Write;
        for _ in 0..n {
            h.step();
            let img = render(h);
            let enc = self.ffmpeg.get_or_insert_with(|| {
                std::process::Command::new("ffmpeg")
                    .args([
                        "-loglevel",
                        "error",
                        "-y",
                        "-f",
                        "rawvideo",
                        "-pix_fmt",
                        "rgba",
                    ])
                    .args(["-s", &format!("{}x{}", img.width(), img.height())])
                    .args([
                        "-r", "24", "-i", "-", "-c:v", "libx264", "-pix_fmt", "yuv420p",
                    ])
                    .args(["-crf", "24", "-movflags", "+faststart"])
                    .arg(self.out.join(format!("{}.mp4", self.name)))
                    .stdin(std::process::Stdio::piped())
                    .spawn()
                    .expect("ffmpeg")
            });
            enc.stdin.as_mut().unwrap().write_all(img.as_raw()).unwrap();
        }
    }

    /// Film until `done` holds and nothing runs; past `cap` frames the wait goes on unfilmed.
    fn wait(
        &mut self,
        h: &mut Harness<'static, StudioApp>,
        cap: usize,
        done: impl Fn(&StudioApp) -> bool,
    ) {
        let mut shot = 0;
        let until = std::time::Instant::now() + std::time::Duration::from_secs(120);
        while !(done(h.state()) && !h.state().busy()) {
            if std::time::Instant::now() > until {
                let tail: Vec<_> = h.state().log_lines().map(|l| l.text.clone()).collect();
                panic!(
                    "{}: waited 120 s; log tail {:?}",
                    self.name,
                    &tail[tail.len().saturating_sub(8)..]
                );
            }
            if shot < cap {
                self.shoot(h, 1);
                shot += 1;
            } else {
                h.step();
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        self.shoot(h, 6);
    }

    /// Glide the pointer to `to` over `n` frames (eased).
    fn glide(&mut self, h: &mut Harness<'static, StudioApp>, to: eframe::egui::Pos2, n: usize) {
        let from = self.at;
        for k in 1..=n {
            let t = k as f32 / n as f32;
            let e = t * t * (3.0 - 2.0 * t);
            h.hover_at(from + (to - from) * e);
            self.shoot(h, 1);
        }
        self.at = to;
    }

    /// Glide to the largest control labelled `label` and click it.
    fn click(&mut self, h: &mut Harness<'static, StudioApp>, label: &str) {
        let r = h
            .query_all(by().label(label))
            .map(|n| n.rect())
            .max_by(|a, b| a.area().total_cmp(&b.area()))
            .unwrap_or_else(|| panic!("{}: no {label:?}", self.name));
        self.click_rect(h, r);
    }

    /// Click the control of `role` labelled `label` (a checkbox beside its own row label).
    fn click_on(&mut self, h: &mut Harness<'static, StudioApp>, role: Role, label: &str) {
        let r = h.get(by().role(role).label(label)).rect();
        self.click_rect(h, r);
    }

    fn click_rect(&mut self, h: &mut Harness<'static, StudioApp>, r: Rect) {
        self.glide(h, r.center(), 14);
        for pressed in [true, false] {
            h.event(eframe::egui::Event::PointerButton {
                pos: r.center(),
                button: eframe::egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
            self.shoot(h, 2);
        }
    }

    /// Open the combo box `combo` and pick `option` from its list.
    fn choose(&mut self, h: &mut Harness<'static, StudioApp>, combo: &str, option: &str) {
        show(h, combo);
        self.click_on(h, Role::ComboBox, combo);
        self.shoot(h, 6);
        let r = h.get_all(by().label(option)).last().unwrap().rect();
        self.click_rect(h, r);
    }

    /// A left-button drag from `a` to `b` over `n` frames (a brush stroke, a road).
    fn drag(
        &mut self,
        h: &mut Harness<'static, StudioApp>,
        a: eframe::egui::Pos2,
        b: eframe::egui::Pos2,
        n: usize,
    ) {
        self.glide(h, a, 12);
        let button = |pos, pressed| eframe::egui::Event::PointerButton {
            pos,
            button: eframe::egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        h.event(button(a, true));
        self.shoot(h, 1);
        for k in 1..=n {
            h.hover_at(a + (b - a) * (k as f32 / n as f32));
            self.shoot(h, 1);
        }
        h.event(button(b, false));
        self.shoot(h, 2);
        self.at = b;
    }

    /// Type `text` into the focused field, a character a frame.
    fn type_text(&mut self, h: &mut Harness<'static, StudioApp>, text: &str) {
        h.key_press_modifiers(eframe::egui::Modifiers::COMMAND, eframe::egui::Key::A);
        for c in text.chars() {
            h.event(eframe::egui::Event::Text(c.to_string()));
            self.shoot(h, 1);
        }
    }

    /// Orbit the camera by `d_theta` over `n` frames.
    fn orbit(&mut self, h: &mut Harness<'static, StudioApp>, d_theta: f32, n: usize) {
        for _ in 0..n {
            let mut cam = h.state().viewport.camera;
            cam.theta += d_theta / n as f32;
            h.state_mut().viewport.set_camera(cam);
            self.shoot(h, 1);
        }
    }

    fn finish(mut self) {
        let mut enc = self.ffmpeg.take().expect("no frames");
        drop(enc.stdin.take());
        assert!(
            enc.wait().unwrap().success(),
            "ffmpeg failed for {}",
            self.name
        );
    }
}

/// Studio as filmed: the pointer drawn.
fn filmed(server: Arc<Server>) -> Harness<'static, StudioApp> {
    Harness::builder()
        .with_size(SIZE)
        .with_max_steps(64)
        .wgpu()
        .with_context_setup(jd_studio::theme::install)
        .build_eframe(move |cc| StudioApp::new(cc, server, Options::default()))
}

#[test]
#[ignore = "records the user guide's videos (JD_GUIDE_OUT)"]
fn film_first_terrain() {
    let empty = Arc::new(Server::bind(jd_plugins::registry(), Context::default()).expect("bind"));
    let dir = tempfile::Builder::new()
        .prefix("jd")
        .tempdir_in("/tmp")
        .unwrap();
    let mut h = filmed(empty);
    let mut f = Film::new("first-terrain");
    f.shoot(&mut h, 18);
    // A path, New: the project opens with its starter graph evaluated.
    f.click(&mut h, "Path");
    f.type_text(
        &mut h,
        &dir.path().join("Hills.jdproj").display().to_string(),
    );
    f.shoot(&mut h, 8);
    f.click(&mut h, "New");
    // The live preview (height#lod1 on a 1024² world: no baked maps until a full evaluation).
    f.wait(&mut h, 96, |a| a.viewport.info().is_some());
    f.shoot(&mut h, 18);
    // Generate, then a look round.
    f.click(&mut h, "Generate terrain (⌘G)");
    f.wait(&mut h, 120, |a| {
        a.layer() == Some("height") && a.viewport.maps_px().is_some()
    });
    f.orbit(&mut h, 0.9, 72);
    // Export the heightmap and open the log behind the status bar.
    show(&mut h, "Export heightmap");
    f.shoot(&mut h, 8);
    f.click(&mut h, "Export heightmap");
    f.wait(&mut h, 72, |a| {
        a.log_lines()
            .any(|l| l.text.contains("export") && l.text.contains(": ok"))
    });
    f.click(&mut h, "Show the log");
    f.shoot(&mut h, 48);
    f.finish();
}

#[test]
#[ignore = "records the user guide's videos (JD_GUIDE_OUT)"]
fn film_graph_erosion() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = filmed(world(dir.path()));
    ready(&mut h);
    let mut f = Film::new("graph-erosion");
    f.shoot(&mut h, 18);
    // The layer strip's hydraulic erosion: spliced in front of the output, live-previewed.
    f.click(
        &mut h,
        "Simulation: hydraulic erosion (jd.erosion.hydraulic)",
    );
    f.wait(&mut h, 120, |a| {
        a.layer().is_some_and(|l| l.contains("#lod"))
    });
    f.orbit(&mut h, 0.6, 48);
    // Generate evaluates the whole graph at full resolution: the eroded terrain, textured.
    f.click(&mut h, "Generate terrain (⌘G)");
    f.wait(&mut h, 96, |a| {
        a.layer() == Some("height") && a.viewport.maps_px().is_some()
    });
    f.orbit(&mut h, 0.6, 48);
    f.finish();
}

#[test]
#[ignore = "records the user guide's videos (JD_GUIDE_OUT)"]
fn film_sculpt() {
    use eframe::egui::vec2;
    let dir = tempfile::tempdir().unwrap();
    let mut h = filmed(world_of(dir.path(), 2048.0, 512));
    ready(&mut h);
    let mut f = Film::new("sculpt");
    f.shoot(&mut h, 18);
    f.click(
        &mut h,
        "Sculpt: adds a stroke node before the output and paints with the brush",
    );
    f.wait(&mut h, 48, |a| a.viewport.tool.is_some());
    // One raise stroke across the middle, then one lower stroke beside it.
    let c = h.state().viewport.rect().center();
    f.drag(&mut h, c - vec2(160.0, 30.0), c + vec2(140.0, -10.0), 30);
    f.wait(&mut h, 72, |a| {
        a.log_lines()
            .any(|l| l.text.starts_with("graph.append_param"))
    });
    f.choose(&mut h, "Brush mode", "lower");
    f.drag(&mut h, c + vec2(-120.0, 70.0), c + vec2(160.0, 90.0), 30);
    f.wait(&mut h, 72, |a| {
        a.log_lines()
            .filter(|l| l.text.starts_with("graph.append_param"))
            .count()
            >= 2
    });
    f.click(
        &mut h,
        "Sculpting: drag on the terrain to paint a stroke (click to stop)",
    );
    f.orbit(&mut h, 0.8, 60);
    f.finish();
}

#[test]
#[ignore = "records the user guide's videos (JD_GUIDE_OUT)"]
fn film_terrain_pbr_import() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = filmed(world(dir.path()));
    ready(&mut h);
    let mut f = Film::new("terrain-pbr-import");
    f.shoot(&mut h, 18);
    // Textured off (the height ramp) and on (the baked maps).
    f.click_on(&mut h, Role::CheckBox, "Textured (PBR)");
    f.shoot(&mut h, 30);
    f.click_on(&mut h, Role::CheckBox, "Textured (PBR)");
    f.wait(&mut h, 48, |a| a.viewport.maps_px().is_some());
    f.shoot(&mut h, 18);
    // A low, warm sun.
    let r = h
        .get(by().role(Role::Slider).label_contains("Elevation"))
        .rect();
    f.glide(&mut h, r.center(), 12);
    h.get(by().role(Role::Slider).label_contains("Elevation"))
        .focus();
    for _ in 0..23 {
        h.key_press(eframe::egui::Key::ArrowLeft);
        f.shoot(&mut h, 2);
    }
    f.wait(&mut h, 24, |a| a.viewport.sky_px().is_some());
    f.shoot(&mut h, 18);
    // The heightmap out as EXR, and back in as a heightmap node.
    show(&mut h, "Export heightmap");
    f.click(&mut h, "Export heightmap");
    f.wait(&mut h, 48, |a| {
        a.log_lines()
            .any(|l| l.text.starts_with("terrain.export_heightmap: ok"))
    });
    show(&mut h, "Import");
    f.click_on(&mut h, Role::TextInput, "Import");
    let exr = dir.path().join("Hills.jdproj/exports/height.exr");
    f.type_text(&mut h, &exr.display().to_string());
    f.click(&mut h, "Import this file (⌘I opens a dialog)");
    f.wait(&mut h, 96, |a| {
        a.log_lines()
            .any(|l| l.text.starts_with("project.import_asset: ok"))
    });
    f.shoot(&mut h, 36);
    f.finish();
}

#[test]
#[ignore = "writes the user guide's figures (JD_GUIDE_OUT)"]
fn guide_wet_ground() {
    // Wet ground: rivers with their water, a wet-ground mask beside it, and a row that multiplies.
    let dir = tempfile::tempdir().unwrap();
    let server = world_of(dir.path(), 2048.0, 512);
    let probe = server.clone();
    let rivers = ok(
        &server,
        "graph.splice",
        json!({ "layer": "height", "kind": "jd.hydrology.rivers@1", "params": { "water_depth_m": 2.0, "water_width_m": 14.0 } }),
    )["id"]
        .clone();
    publish(&server, &rivers, "water", "river_water");
    let wet = add(
        &server,
        "jd.hydrology.wet_ground@1",
        json!({ "reach_m": 60.0, "rise_m": 3.0 }),
    );
    connect(&server, &rivers, "out", &wet, "in");
    connect(&server, &rivers, "water", &wet, "water");
    publish(&server, &wet, "out", "wet");
    ok(
        &server,
        "project.set_look",
        json!({ "materials": [{ "mask": "wet", "albedo": [0.5, 0.5, 0.5], "roughness": 0.9 }] }),
    );
    ok(&server, "graph.evaluate", json!({ "lod": 0 }));
    let mut h = studio(server);
    ready(&mut h);
    show(&mut h, "Material 1 multiply");
    h.get_by_label("Material 1 multiply").click();
    h.run_steps(1);
    settle(&mut h, |_| {
        ok(&probe, "project.info", json!({}))["look"]["materials"][0]["blend"] == "multiply"
    });
    settle(&mut h, |_| true);
    // Down to the river junction south-west of the centre, where the banks are low and wet.
    let mut cam = h.state().viewport.camera;
    (cam.centre_x, cam.centre_z, cam.centre_y) = (-150.0, 330.0, 150.0);
    h.state_mut().viewport.set_camera(cam);
    frame(&mut h, 0.3, 0.75);
    settle(&mut h, |_| true);
    show(&mut h, "Material 1 multiply");
    shot(
        &mut h,
        "desktop-materials-wet",
        &[
            Callout("Material 1 mask", ""),
            Callout("Material 1 multiply", ""),
        ],
    );
    // The pointer on the junction's bank: the readout (terrain.sample) bottom right.
    let r = h.state().viewport.rect();
    let at = r.min + eframe::egui::vec2(0.453 * r.width(), 0.517 * r.height());
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !h.state().hover_readout().is_some_and(|t| t.contains("wet")) {
        assert!(
            std::time::Instant::now() < until,
            "{:?}",
            h.state().hover_readout()
        );
        h.hover_at(at);
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    shot(&mut h, "desktop-hover-readout", &[]);
}

#[test]
#[ignore = "writes the user guide's figures (JD_GUIDE_OUT)"]
fn guide_auto_rule() {
    // A rock-grey row placed by slope (auto): the steep flanks turn grey, the gentle ground keeps
    // the height ramp.
    let dir = tempfile::tempdir().unwrap();
    let server = world_of(dir.path(), 2048.0, 512);
    let probe = server.clone();
    ok(
        &server,
        "project.set_look",
        json!({ "materials": [{ "albedo": [0.42, 0.40, 0.38], "roughness": 0.85 }] }),
    );
    ok(&server, "graph.evaluate", json!({ "lod": 0 }));
    let mut h = studio(server);
    ready(&mut h);
    show(&mut h, "Material 1 auto");
    h.get_by_label("Material 1 auto").click();
    h.run_steps(1);
    settle(&mut h, |_| {
        !ok(&probe, "project.info", json!({}))["look"]["materials"][0]["rule"].is_null()
    });
    settle(&mut h, |_| true);
    frame(&mut h, 0.6, 0.9);
    settle(&mut h, |_| true);
    show(&mut h, "Material 1 auto");
    shot(
        &mut h,
        "desktop-materials-auto",
        &[
            Callout("Material 1 auto", ""),
            Callout("Material 1 slope from (°)", ""),
        ],
    );
}

#[test]
#[ignore = "records the user guide's videos (JD_GUIDE_OUT)"]
fn film_hydrology() {
    let dir = tempfile::tempdir().unwrap();
    let server = world(dir.path());
    // The graph as the Editor built it (its video: hydrology-editor.mp4): noise → rivers → height
    // with the rivers mask published, and a murky, windy sea at 250 m.
    let rivers = ok(
        &server,
        "graph.splice",
        json!({ "layer": "height", "kind": "jd.hydrology.rivers@1", "params": {} }),
    )["id"]
        .clone();
    publish(&server, &rivers, "rivers", "rivers");
    let sea = add(
        &server,
        "jd.hydrology.sea_level@1",
        json!({ "level_m": 250.0, "visibility_m": 4.0, "tint": [0.12, 0.42, 0.36], "wind_speed_mps": 20.0 }),
    );
    connect(&server, &rivers, "out", &sea, "in");
    ok(&server, "graph.evaluate", json!({ "lod": 0 }));
    let mut h = filmed(server);
    ready(&mut h);
    settle(&mut h, |a| a.viewport_readout().contains(" · waves "));
    let mut f = Film::new("hydrology");
    f.shoot(&mut h, 18);
    // Colour by the rivers mask, then back to the height ramp.
    f.choose(&mut h, "colour", "rivers");
    f.wait(&mut h, 48, |a| a.viewport.overlay_on());
    f.shoot(&mut h, 36);
    f.choose(&mut h, "colour", "height ramp");
    f.shoot(&mut h, 12);
    // Scatter along the rivers.
    f.choose(&mut h, "Mask", "rivers");
    show(&mut h, "Place");
    f.click(&mut h, "Place");
    f.wait(&mut h, 72, |a| a.viewport.instance_count() > 0);
    f.shoot(&mut h, 24);
    // Down to the shore: the murky water and the gale's surf.
    for _ in 0..72 {
        let mut cam = h.state().viewport.camera;
        cam.radius *= 0.985;
        cam.phi += 0.003;
        cam.theta += 0.004;
        h.state_mut().viewport.set_camera(cam);
        f.shoot(&mut h, 1);
    }
    f.shoot(&mut h, 36);
    f.finish();
}

#[test]
#[ignore = "records the user guide's videos (JD_GUIDE_OUT)"]
fn film_desert() {
    let dir = tempfile::tempdir().unwrap();
    let server = world_of(dir.path(), 2048.0, 512);
    // The graph as the Editor built it (its video: desert-editor.mp4): noise → dunes → sinkholes
    // → height, the pits published as `sinkholes`.
    let noise = node(&server, "jd.noise.fbm@1");
    let height = node(&server, "jd.output.height@1");
    let dunes = add(&server, "jd.erosion.aeolian@1", json!({ "iterations": 60 }));
    let karst = add(
        &server,
        "jd.erosion.karst@1",
        json!({ "density_per_km2": 6, "max_slope_deg": 15 }),
    );
    connect(&server, &noise, "out", &dunes, "in");
    connect(&server, &dunes, "out", &karst, "in");
    connect(&server, &karst, "out", &height, "in");
    publish(&server, &karst, "sinkholes", "sinkholes");
    ok(&server, "graph.evaluate", json!({ "lod": 0 }));
    let mut h = filmed(server);
    ready(&mut h);
    let mut f = Film::new("desert");
    f.shoot(&mut h, 18);
    // The Desert plain preset fills the noise; Generate evaluates the graph on it: dunes, pits.
    f.choose(&mut h, "Noise preset", "Desert plain 0..40 m");
    f.shoot(&mut h, 12);
    let bakes = |a: &StudioApp| {
        a.log_lines()
            .filter(|l| l.text.starts_with("terrain.textures: ok"))
            .count()
    };
    let before = bakes(h.state());
    f.click(&mut h, "Generate terrain (⌘G)");
    // The full evaluation and its maps (the dunes pile sand above the 40 m plain).
    f.wait(&mut h, 120, |a| {
        a.layer() == Some("height") && bakes(a) > before
    });
    f.shoot(&mut h, 24);
    f.choose(&mut h, "colour", "sinkholes");
    f.wait(&mut h, 48, |a| a.viewport.overlay_on());
    for _ in 0..60 {
        let mut cam = h.state().viewport.camera;
        cam.radius *= 0.99;
        cam.theta += 0.01;
        h.state_mut().viewport.set_camera(cam);
        f.shoot(&mut h, 1);
    }
    f.shoot(&mut h, 24);
    f.finish();
}

#[test]
#[ignore = "writes the user guide's figures (JD_GUIDE_OUT)"]
fn guide_water() {
    // Waterfalls: a 400 m world rising 80 m to the north with one 40 m terrace cliff across its
    // middle; a spring on the high ground feeds a river (`+ rivers`: carved, with its water) south
    // over the cliff, where `+ falls` finds the fall and digs its pool — at the orbit's centre.
    let dir = tempfile::tempdir().unwrap();
    let server = world_of(dir.path(), 400.0, 256);
    let noise = node(&server, "jd.noise.fbm@1");
    ok(
        &server,
        "graph.set_param",
        json!({ "id": noise, "key": "height_range_m", "value": [0.0, 4.0] }),
    );
    for (kind, params) in [
        (
            "jd.shape.primitive@1",
            json!({ "shape": "ramp", "center_m": [200.0, 200.0], "size_m": [400.0, 400.0], "height_range_m": [0.0, 80.0] }),
        ),
        (
            "jd.filter.terrace@1",
            json!({ "step_m": 40.0, "softness": 0.05 }),
        ),
    ] {
        ok(
            &server,
            "graph.splice",
            json!({ "layer": "height", "kind": kind, "params": params }),
        );
    }
    let rivers = ok(
        &server,
        "graph.add_simulation",
        json!({ "which": "rivers" }),
    )["id"]
        .clone();
    for (key, value) in [
        ("threshold", json!(0.9)),
        ("depth_m", json!(3.0)),
        ("springs", json!([[200.0, 380.0]])),
        ("water_depth_m", json!(1.5)),
        ("water_width_m", json!(12.0)),
    ] {
        ok(
            &server,
            "graph.set_param",
            json!({ "id": rivers, "key": key, "value": value }),
        );
    }
    ok(&server, "graph.add_simulation", json!({ "which": "falls" }));
    ok(&server, "graph.evaluate", json!({ "lod": 0 }));
    let mut h = studio(server);
    ready(&mut h);
    settle(&mut h, |a| a.viewport.fall_count() > 0);
    show(&mut h, "+ falls");
    // From the south, looking up the river at the cliff; the orbit at the cliff's foot.
    let range = h.state().viewport.info().map_or([0.0, 0.0], |i| i.range_m);
    let mut cam = h.state().viewport.camera;
    (cam.theta, cam.centre_y) = (0.5, (range[0] + range[1]) / 2.0);
    h.state_mut().viewport.set_camera(cam);
    frame(&mut h, 0.8, 0.95);
    settle(&mut h, |_| true);
    shot(
        &mut h,
        "desktop-waterfalls",
        &[Callout("+ falls", ""), Callout("viewport: wgpu", "")],
    );
    let mut cam = h.state().viewport.camera;
    (cam.theta, cam.centre_y) = (0.3, 20.0);
    h.state_mut().viewport.set_camera(cam);
    frame(&mut h, 0.25, 1.15);
    settle(&mut h, |_| true);
    shot(&mut h, "desktop-waterfalls-close", &[]);
    // The Rivers section: the spring listed under its rivers node, Place arming the tool.
    show(&mut h, "Rivers 1 · 1 spring");
    h.query_all(by().role(Role::Button).label("Place springs of rivers 1"))
        .next()
        .unwrap()
        .click();
    h.run_steps(4);
    shot(
        &mut h,
        "desktop-rivers-springs",
        &[
            Callout("Add rivers", ""),
            Callout("Place springs of rivers 1", ""),
        ],
    );
    // Wetlands: rolling lowland, `+ wetland` — marsh in the wet flats, swamp around it.
    let dir = tempfile::tempdir().unwrap();
    let server = world(dir.path());
    let noise = node(&server, "jd.noise.fbm@1");
    for (key, value) in [
        ("height_range_m", json!([0.0, 60.0])),
        ("feature_size_m", json!(1600.0)),
    ] {
        ok(
            &server,
            "graph.set_param",
            json!({ "id": noise, "key": key, "value": value }),
        );
    }
    ok(
        &server,
        "graph.add_simulation",
        json!({ "which": "wetland" }),
    );
    ok(&server, "graph.evaluate", json!({ "lod": 0 }));
    let mut h = studio(server);
    ready(&mut h);
    settle(&mut h, |a| a.viewport.lake_cells() > 0);
    show(&mut h, "+ wetland");
    shot(
        &mut h,
        "desktop-wetland",
        &[Callout("+ wetland", ""), Callout("Material 1 mask", "")],
    );
    choose(&mut h, "colour", "wetland");
    settle(&mut h, |a| a.viewport.overlay_on());
    shot(&mut h, "desktop-wetland-mask", &[Callout("colour", "")]);
}

/// The Effects card on the world the engine checks use (`scripts/effects-world.sh`): sea, falls,
/// lava, wind and every effect on. Needs `cargo build -p jd-cli`.
#[test]
#[ignore = "writes documentation figures"]
fn guide_effects() {
    let dir = tempfile::tempdir().unwrap();
    let made = std::process::Command::new("bash")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scripts/effects-world.sh"
        ))
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    let server = Server::bind(jd_plugins::registry(), Context::default()).expect("bind");
    ok(
        &server,
        "project.open",
        json!({ "path": dir.path().join("World.jdproj") }),
    );
    let mut h = studio(Arc::new(server));
    // A still clock, so that the window comes to rest.
    h.state_mut().viewport.at_seconds = Some(8.0);
    settle(&mut h, |a| {
        a.viewport.info().is_some()
            && a.viewport.maps_px().is_some()
            && a.viewport.particle_count() > 0
    });
    frame(&mut h, 1.15, 1.2);
    show(&mut h, "Show");
    settle(&mut h, |_| true);
    // Its rows are too close for numbered callouts; their labels say it.
    shot(&mut h, "desktop-effects", &[]);
}

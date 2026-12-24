# SPDX-License-Identifier: MIT
"""Jenga Dunia effects in Unreal: `effects.json` (export_profile {profile: "unreal", effects: true})
as native, editable assets and actors. Run in the editor, on a level whose Landscape stands at the
location the profile's README gives:

    import jd_effects; jd_effects.build("/path/to/exports/unreal")

Every property is a scalar of the Material Parameter Collection MPC_JD_Effects, and what it drives:

- live, through the materials: the particles (one instanced-sprite actor per emitter kind, "JD mist"…,
  moved by their material from the clock alone), the decal "JD Ground" (settled dust, hidden sky, noise
  relief, light through the ground, flowing lava; it lands on a Landscape or a mesh), "JD Sea" and
  "JD Water" (waves, river flow, falling sheets and the holes in them);
- on native actors: "JD Sun" (source angle: soft shadows), "JD Haze" (height fog, volumetric), "JD Post"
  (exposure, bloom, vignette), "JD Mirror" (planar reflection of the sea). Edit those actors directly, or
  edit the collection and call jd_effects.apply() to push it to them, or do both at once with
  jd_effects.set_property("light_bloom", 0.4).

In the file u is east and v north from the south-west corner; the Landscape's frame is X east, Y south
from its north-west corner, in centimetres: X = 100·u, Y = 100·(extent − v), Z = 100·height.
"""

import json
import math
import os
import sys
import tempfile

import unreal

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jd_landscape_material  # noqa: E402

MEL = unreal.MaterialEditingLibrary
DEST = "/Game/JengaDunia/Effects"
KINDS = ("mist", "spray", "surf", "sand", "dust", "smoke")
AMOUNT = {"mist": "water_mist", "spray": "water_spray", "surf": "water_surf", "sand": "dust_sand", "dust": "dust_dust", "smoke": "smoke_amount"}
# Multipliers on a whole kind, as material parameters of its instance MI_JD_<kind>.
LEVERS = ("Size", "Speed", "Life", "Gravity", "Drag", "Wind", "Opacity")
DATA = ("vx", "vy", "vz", "r0", "r1", "opacity", "life", "burst", "born", "wx", "wy", "gravity", "drag", "rank")

NOISE = """struct JD {
 float hash(float3 p) { p = frac(p * 0.1031); p += dot(p, p.zyx + 31.32); return frac((p.x + p.y) * p.z); }
 float noise(float3 p) { float3 i = floor(p), f = frac(p); f = f * f * (3 - 2 * f);
  float4 a = float4(hash(i), hash(i + float3(1,0,0)), hash(i + float3(0,1,0)), hash(i + float3(1,1,0)));
  float4 b = float4(hash(i + float3(0,0,1)), hash(i + float3(1,0,1)), hash(i + float3(0,1,1)), hash(i + float3(1,1,1)));
  float4 c = lerp(a, b, f.z); float2 d = lerp(c.xy, c.zw, f.y); return lerp(d.x, d.y, f.x); }
 float fbm(float3 p) { return (noise(p) * 0.5 + noise(p * 2.03 + 11.7) * 0.25 + noise(p * 4.01 + 5.3) * 0.125) / 0.875; }
} jd;
"""


def _asset(name, cls, factory):
    path = f"{DEST}/{name}"
    if unreal.EditorAssetLibrary.does_asset_exist(path):
        asset = unreal.EditorAssetLibrary.load_asset(path)
        if isinstance(asset, unreal.Material):
            MEL.delete_all_material_expressions(asset)
        return asset
    return unreal.AssetToolsHelpers.get_asset_tools().create_asset(name, DEST, cls, factory)


def _save(asset):
    unreal.EditorAssetLibrary.save_loaded_asset(asset, only_if_is_dirty=False)


def _collection(doc, corner):
    mpc = _asset("MPC_JD_Effects", unreal.MaterialParameterCollection, unreal.MaterialParameterCollectionFactoryNew())
    ex, ey = doc["world_extent_m"]
    az, el = math.radians(doc["sun"]["azimuth_deg"]), math.radians(doc["sun"]["elevation_deg"])
    scalars = {f"{p['group']}_{p['key']}": p["value"] for p in doc["properties"]}
    scalars.update(lava_max_speed_mps=doc["lava"]["max_speed_mps"], river_max_speed_mps=doc["river"]["max_speed_mps"], sun_lux=10.0)
    vectors = {"tint_" + k: (*v, 1.0) for k, v in doc["tints"].items()}
    vectors.update({f"lava_color_{i}": (*c, 1.0) for i, c in enumerate(doc["lava"]["colors"])})
    vectors["sun_direction"] = (math.sin(az) * math.cos(el), -math.cos(az) * math.cos(el), math.sin(el), 0.0)
    vectors["world"] = (corner[0], corner[1], ex * 100, ey * 100)  # the Landscape's corner and size, cm

    def params(cls, kept, values, make):
        # Materials know a parameter by its hidden id: an earlier import's are kept, with new values.
        old = {str(p.get_editor_property("parameter_name")): p for p in mpc.get_editor_property(kept)}
        out = []
        for name, value in values.items():
            p = old.get(name) or cls()
            p.set_editor_property("parameter_name", name)
            p.set_editor_property("default_value", make(value))
            out.append(p)
        return out

    mpc.set_editor_property("scalar_parameters", params(unreal.CollectionScalarParameter, "scalar_parameters", scalars, float))
    mpc.set_editor_property("vector_parameters", params(unreal.CollectionVectorParameter, "vector_parameters", vectors, lambda v: unreal.LinearColor(*v)))
    _save(mpc)
    return mpc


class _Graph:
    """Builds a material around Custom HLSL nodes whose inputs are named expressions."""

    def __init__(self, material, mpc):
        self.material, self.mpc, self.y = material, mpc, 0

    def node(self, cls, **props):
        self.y += 90
        n = MEL.create_material_expression(self.material, cls, -900, self.y)
        for k, v in props.items():
            n.set_editor_property(k, v)
        return n

    def param(self, name):
        n = self.node(unreal.MaterialExpressionCollectionParameter, collection=self.mpc)
        n.set_editor_property("parameter_name", name)
        return n

    def lever(self, name):
        return self.node(unreal.MaterialExpressionScalarParameter, parameter_name=name, default_value=1.0)

    def texture(self, tex):
        return self.node(unreal.MaterialExpressionTextureObject, texture=tex, sampler_type=unreal.MaterialSamplerType.SAMPLERTYPE_LINEAR_COLOR)

    def custom(self, code, width, **inputs):
        n = self.node(unreal.MaterialExpressionCustom, code=code, output_type=getattr(unreal.CustomMaterialOutputType, f"CMOT_FLOAT{width}"))
        listed = []
        for name in inputs:
            i = unreal.CustomInput()
            i.set_editor_property("input_name", name)
            listed.append(i)
        n.set_editor_property("inputs", listed)
        for name, source in inputs.items():
            if not MEL.connect_material_expressions(source, "", n, name):
                raise RuntimeError(f"{self.material.get_name()}: could not connect {name}")
        return n

    def part(self, source, channels):
        n = self.node(unreal.MaterialExpressionComponentMask, **{c: c in channels for c in "rgba"})
        MEL.connect_material_expressions(source, "", n, "")
        return n

    def out(self, source, prop):
        if not MEL.connect_material_property(source, "", getattr(unreal.MaterialProperty, prop)):
            raise RuntimeError(f"{self.material.get_name()}: could not connect {prop}")

    def done(self):
        MEL.recompile_material(self.material)
        _save(self.material)
        return self.material


def _puff(mpc, kind, emitters, exported, reach_cm):
    """The particles' material: position by the closed form, a soft worn disc for the alpha map."""
    mat = _asset(f"M_JD_{kind}", unreal.Material, unreal.MaterialFactoryNew())
    for k, v in (("blend_mode", unreal.BlendMode.BLEND_TRANSLUCENT), ("two_sided", True), ("used_with_instanced_static_meshes", True), ("num_customized_u_vs", 2),
                 ("translucency_lighting_mode", unreal.TranslucencyLightingMode.TLM_VOLUMETRIC_NON_DIRECTIONAL), ("max_world_position_offset_displacement", reach_cm)):
        mat.set_editor_property(k, v)
    g = _Graph(mat, mpc)
    given = {name: g.node(unreal.MaterialExpressionPerInstanceCustomData, data_index=i) for i, name in enumerate(DATA)}
    given.update({"L" + n: g.lever(n) for n in LEVERS})
    given.update(T=g.node(unreal.MaterialExpressionTime), Amount=g.param(AMOUNT[kind]), UV=g.node(unreal.MaterialExpressionTextureCoordinate))
    clock = f"""float l = life * LLife; float period = max(l, burst); float age = frac(T / period + 1 - born) * period; float t = age / l;
float shown = (t < 1 && rank < Amount / {max(exported, 1e-6)}) ? 1 : 0;
"""
    g.out(g.custom(clock + """float k = max(drag * LDrag, 0.01); float eased = (1 - exp(-k * age)) / k;
float3 drift = float3(wx * LWind, wy * LWind, -9.81 * gravity * LGravity / k);
float3 moved = drift * age + (float3(vx, vy, vz) * LSpeed - drift) * eased;
float r = lerp(r0, r1, sqrt(saturate(t))) * LSize * shown; float2 q = UV * 2 - 1;
return 100 * (moved + (ResolvedView.ViewRight * q.x - ResolvedView.ViewUp * q.y) * r);""", 3, **given), "MP_WORLD_POSITION_OFFSET")
    g.out(given["UV"], "MP_CUSTOMIZED_U_VS0")
    fade = {k: given[k] for k in ("life", "burst", "born", "rank", "opacity", "LLife", "LOpacity", "T", "Amount")}
    g.out(g.custom(clock + "return float2(shown * opacity * LOpacity * min(1, t * 10) * min(1, 2 - 2 * saturate(t)), rank);", 2, **fade), "MP_CUSTOMIZED_U_VS1")
    alpha = g.custom(NOISE + """float2 p = UV * 2 - 1; float d2 = dot(p, p);
float wear = jd.fbm(float3(p * 1.7 + A.y * 57, A.y * 57));
return d2 < 1 ? saturate(A.x * (1 - d2) * smoothstep(0.42, 0.72, wear + 0.3 * (1 - d2) - 0.08)) : 0;""", 1, UV=given["UV"], A=g.node(unreal.MaterialExpressionTextureCoordinate, coordinate_index=1))
    soft = g.node(unreal.MaterialExpressionDepthFade, fade_distance_default=100.0)
    MEL.connect_material_expressions(alpha, "", soft, "Opacity")
    g.out(soft, "MP_OPACITY")
    # A dense column stands in its own shadow, which translucent lighting leaves out.
    shade = 0.45 if kind == "smoke" else 1.0
    g.out(g.node(unreal.MaterialExpressionConstant3Vector, constant=unreal.LinearColor(*(c * shade for c in emitters[0]["color"]), 1)), "MP_BASE_COLOR")
    g.out(g.node(unreal.MaterialExpressionConstant, r=1.0), "MP_ROUGHNESS")
    return g.done()


def _ground(doc, mpc, maps):
    """The decal: premixed colour and cover of dust and shade, a bent normal, and lava's light."""
    mat = _asset("M_JD_Ground", unreal.Material, unreal.MaterialFactoryNew())
    mat.set_editor_property("blend_mode", unreal.BlendMode.BLEND_TRANSLUCENT)  # first: a decal takes no other
    mat.set_editor_property("material_domain", unreal.MaterialDomain.MD_DEFERRED_DECAL)
    g = _Graph(mat, mpc)
    world = g.node(unreal.MaterialExpressionWorldPosition)
    base = {"W": world, "World": g.param("world"), "T": g.node(unreal.MaterialExpressionTime)}
    where = "float2 uv = (W.xy - World.xy) / World.zw; float2 m = (W.xy - World.xy) / 100; float3 n = normalize(cross(ddy(W), ddx(W))); n *= sign(n.z + 1e-6);\n"
    lava = ""
    if "lava" in maps:
        base.update(Lava=g.texture(maps["lava"]), Flow=g.param("lava_flow"), Top=g.param("lava_max_speed_mps"), Bubble=g.param("lava_bubble_m"), Crust=g.param("lava_crust"), Boil=g.param("lava_boil"))
        # The map's R, G are east and north; Y runs south.
        lava = """float4 f = Lava.SampleLevel(LavaSampler, uv, 0); float2 vel = (f.rg * 2 - 1) * float2(1, -1) * Top * Flow; float cycle = 8, plate = 1 / max(Bubble, 0.1);
vel *= min(1, 6 / (plate * cycle * max(length(vel), 1e-4)));
float2 ph = frac(float2(T / cycle, T / cycle + 0.5)), w = 1 - abs(2 * ph - 1); float s = plate * 0.35;
float k = jd.fbm(float3((m - vel * ph.x * cycle) * s, 0)) * w.x + jd.fbm(float3((m - vel * ph.y * cycle) * s, 7)) * w.y;
float cover = saturate(Crust * (1.6 - f.b)), edge = (k - 0.5) * 2.4 + 0.5; float lid = smoothstep(edge - 0.07, edge + 0.07, cover) * step(0.001, cover);
float hot = f.b * lerp(1, 0.12, lid) + Boil * smoothstep(0.7, 0.95, jd.noise(float3(m * plate, T * 0.8))) * f.b * 0.5; float wet = f.a;
"""
    dust = "float dust = 0;\n"
    if "dust" in maps:
        base.update(Dust=g.texture(maps["dust"]), Settle=g.param("dust_settle"))
        dust = "float dust = saturate(Dust.SampleLevel(DustSampler, uv, 0).r * Settle);\n"
    shade = "float shade = 0;\n"
    if "occlusion" in maps:
        base.update(Hidden=g.texture(maps["occlusion"]), Ao=g.param("light_ao"))
        shade = "float shade = Hidden.SampleLevel(HiddenSampler, uv, 0).r * Ao * 0.6;\n"
    head = NOISE + where + (lava or "float hot = 0, lid = 0, wet = 0;\n") + dust + shade
    surface = g.custom(head + """float a = dust + shade * (1 - dust); float3 c = DustTint.rgb * dust * (1 - shade) / max(a, 1e-4);
return lerp(float4(c, a), float4(0.03, 0.028, 0.026, 1), wet);""", 4, DustTint=g.param("tint_dust"), **base)
    g.out(g.part(surface, "rgb"), "MP_BASE_COLOR")
    # Relief: the noise's slope bends the normal, full on steep ground, a tenth on the flat; the
    # detail tiles' own depth (parallax) as finer grain. Opacity carries the colour, so the normal
    # shows where there is dust, shade or relief to show.
    relief = dict(W=world, Noise=g.param("surface_noise_m"), Across=g.param("surface_noise_size_m"), Grain=g.param("surface_parallax_m"))
    g.out(g.custom(NOISE + """float3 n = normalize(cross(ddy(W), ddx(W))); n *= sign(n.z + 1e-6); float3 p = W / 100; float e = 0.12;
float3 q = p / max(Across, 0.1); float h = jd.fbm(q); float3 g1 = float3(jd.fbm(q + float3(e,0,0)) - h, jd.fbm(q + float3(0,e,0)) - h, jd.fbm(q + float3(0,0,e)) - h) / e;
float g0 = jd.fbm(p); float3 g2 = float3(jd.fbm(p + float3(e,0,0)) - g0, jd.fbm(p + float3(0,e,0)) - g0, jd.fbm(p + float3(0,0,e)) - g0) / e;
float3 g = g1 * 2 * Noise / max(Across, 0.1) * lerp(0.1, 1, smoothstep(0.05, 0.6, 1 - n.z)) + g2 * Grain; g -= n * dot(g, n);
return normalize(n - g);""", 3, **relief), "MP_NORMAL")
    mat.set_editor_property("tangent_space_normal", False)
    g.out(g.custom("return max(S.a, saturate((Noise + Grain) * 2) * 0.35);", 1, S=surface, Noise=relief["Noise"], Grain=relief["Grain"]), "MP_OPACITY")
    g.out(g.node(unreal.MaterialExpressionConstant, r=0.95), "MP_ROUGHNESS")
    # Light: the melt's, and the sun's through thin crests. In the sun's own units, so exposure suits both.
    glow = dict(base, Glow=g.param("lava_glow"), Lux=g.param("sun_lux"), Sun=g.param("sun_direction"), Through=g.param("surface_subsurface"), Skin=g.param("tint_subsurface"))
    glow.update({f"C{i}": g.param(f"lava_color_{i}") for i in range(4)})
    g.out(g.custom(head + """float x = saturate(hot) * 3; float3 melt = x < 1 ? lerp(C0.rgb, C1.rgb, x) : x < 2 ? lerp(C1.rgb, C2.rgb, x - 1) : lerp(C2.rgb, C3.rgb, x - 2);
float lit = dot(n, Sun.xyz); float wrap = saturate((lit + 0.4) / 1.4) - saturate(lit);
return Lux * (melt * Glow * wet + Skin.rgb * Through * 0.12 * wrap * (1 - wet)) / 3.14159;""", 3, **glow), "MP_EMISSIVE_COLOR")
    return g.done()


def _water(doc, mpc, maps):
    """Sea, rivers and falls: waves carried by the river's flow map, streaks and holes on falling sheets."""
    mat = _asset("M_JD_Water", unreal.Material, unreal.MaterialFactoryNew())
    mat.set_editor_property("blend_mode", unreal.BlendMode.BLEND_MASKED)
    mat.set_editor_property("two_sided", True)
    mat.set_editor_property("tangent_space_normal", False)
    g = _Graph(mat, mpc)
    world, up, clock = g.node(unreal.MaterialExpressionWorldPosition), g.node(unreal.MaterialExpressionVertexNormalWS), g.node(unreal.MaterialExpressionTime)
    base = dict(W=world, N=up, T=clock, Flow=g.param("water_flow"))
    level = "float level = smoothstep(0.5, 0.85, abs(N.z)); float3 p = W / 100; float streak = jd.fbm(float3(p.xy * 1.3, p.z * 0.12 + T * Flow * 1.6));\n"
    g.out(g.custom(NOISE + level + "return lerp(float3(0.85, 0.9, 0.93) * (0.7 + 0.4 * streak), float3(0.02, 0.09, 0.12), level);", 3, **base), "MP_BASE_COLOR")
    g.out(g.custom(NOISE + level + "float hole = smoothstep(0.62 - 0.25 * Breakup, 0.72 - 0.2 * Breakup, streak); return lerp(1 - hole, 1, step(0.5, level));", 1, Breakup=g.param("water_breakup"), **base), "MP_OPACITY_MASK")
    g.out(g.custom("return 0.255 * Mirror;", 1, Mirror=g.param("water_reflection")), "MP_SPECULAR")
    g.out(g.custom("return lerp(0.8, 0.02 + Ripple, smoothstep(0.5, 0.85, abs(N.z)));", 1, N=up, Ripple=g.param("water_ripple")), "MP_ROUGHNESS")
    waves = dict(base, Ripple=g.param("water_ripple"))
    flow = "float2 vel = 0;\n"
    if "river" in maps:
        waves.update(River=g.texture(maps["river"]), Top=g.param("river_max_speed_mps"), World=g.param("world"))
        flow = "float4 f = River.SampleLevel(RiverSampler, (W.xy - World.xy) / World.zw, 0); float2 vel = (f.rg * 2 - 1) * float2(1, -1) * Top * Flow * f.a; vel *= min(1, 2 / max(length(vel), 1e-4));\n"
    g.out(g.custom(NOISE + level + flow + """float2 ph = frac(float2(T / 4, T / 4 + 0.5)), w = 1 - abs(2 * ph - 1); float2 slope = 0; float e = 0.4;
for (int i = 0; i < 2; i++) { float2 a = p.xy - vel * ph[i] * 4 + 17 * i; float h = jd.fbm(float3(a * 0.35, T * 0.5));
 slope += w[i] * float2(jd.fbm(float3((a + float2(e, 0)) * 0.35, T * 0.5)) - h, jd.fbm(float3((a + float2(0, e)) * 0.35, T * 0.5)) - h); }
float3 bent = normalize(float3(-slope * 6 * (0.2 + 10 * Ripple), 1)); return normalize(lerp(N * sign(N.z + 1e-4), bent, level));""", 3, **waves), "MP_NORMAL")
    return g.done()


def _actors():
    return unreal.get_editor_subsystem(unreal.EditorActorSubsystem)


def _spawn(cls, label, location=(0, 0, 0), rotation=None):
    """A fresh actor with our label; an earlier import's is replaced."""
    for old in _actors().get_all_level_actors():
        if old.get_actor_label() == label:
            _actors().destroy_actor(old)
    actor = _actors().spawn_actor_from_class(cls, unreal.Vector(*location), rotation or unreal.Rotator(0, 0, 0))
    actor.set_actor_label(label)
    return actor


def _find(label):
    return next((a for a in _actors().get_all_level_actors() if a.get_actor_label() == label), None)


def _unit(*key):
    """0..1 from the key: the same particles on every import (the Blender importer's hash)."""
    x = 0x9E3779B97F4A7C15
    for k in key:
        x = ((x ^ (k + 0x9E3779B9)) * 0xBF58476D1CE4E5B9) & 0xFFFFFFFFFFFFFFFF
        x ^= x >> 31
    return (x & 0xFFFFFFFF) / 0x100000000


def _launches(doc, emitters, most):
    """(position cm from the Landscape's corner, the DATA values) of every particle."""
    ey = doc["world_extent_m"][1]
    alive = [e["rate_per_s"] * max(e["life_s"], e["burst_s"]) for e in emitters]
    thin = min(1.0, most / max(sum(alive), 1.0))
    for k, (e, count) in enumerate(zip(emitters, alive)):
        n = max(1, round(count * thin))
        head, spread = math.radians(e["heading_deg"]), math.radians(e["spread_deg"])
        wave = _unit(k, 0x5EAF)
        for i in range(n * 3):  # up to three times the exported amount can be shown
            r = [_unit(k, i, c) for c in range(8)]
            a, b = (r[0] - 0.5) * e["box_m"][0], (r[1] - 0.5) * e["box_m"][1]
            u = e["at"][0] + a * math.cos(head) + b * math.sin(head)
            v = e["at"][1] - a * math.sin(head) + b * math.cos(head)
            lift = min(1.57, math.radians(e["elevation_deg"]) + (r[2] - 0.5) * 2 * spread)
            turn = head + (r[3] - 0.5) * 2 * spread
            s = e["speed_mps"][0] + (e["speed_mps"][1] - e["speed_mps"][0]) * r[4]
            born = (wave + 0.125 * r[6]) % 1.0 if e["burst_s"] > 0 else r[6]
            yield (100 * u, 100 * (ey - v), 100 * (e["at"][2] + r[5] * e["box_m"][2])), (
                s * math.cos(lift) * math.sin(turn), -s * math.cos(lift) * math.cos(turn), s * math.sin(lift),
                *e["radius_m"], e["opacity"], e["life_s"], e["burst_s"], born, e["wind_mps"][0], -e["wind_mps"][1], e["gravity"], e["drag_per_s"], (i + r[7]) / n)


def _particles(doc, mpc, kind, emitters, corner, most=6000):
    exported = next(p["value"] for p in doc["properties"] if f"{p['group']}_{p['key']}" == AMOUNT[kind])
    reach = max((e["speed_mps"][1] + math.hypot(*e["wind_mps"]) + abs(9.81 * e["gravity"] / max(e["drag_per_s"], 0.01))) * e["life_s"] + e["radius_m"][1] for e in emitters) * 100
    parent = _puff(mpc, kind, emitters, exported, reach)
    mat = _asset(f"MI_JD_{kind}", unreal.MaterialInstanceConstant, unreal.MaterialInstanceConstantFactoryNew())
    MEL.set_material_instance_parent(mat, parent)
    for name in LEVERS:
        MEL.set_material_instance_scalar_parameter_value(mat, name, 1.0)
    _save(mat)
    actor = _spawn(unreal.Actor, f"JD {kind}")
    subs = unreal.get_engine_subsystem(unreal.SubobjectDataSubsystem)
    handle, _ = subs.add_new_subobject(unreal.AddNewSubobjectParams(parent_handle=subs.k2_gather_subobject_data_for_instance(actor)[0], new_class=unreal.InstancedStaticMeshComponent))
    lib = unreal.SubobjectDataBlueprintFunctionLibrary
    ism = lib.get_object(lib.get_data(handle))
    ism.set_static_mesh(unreal.EditorAssetLibrary.load_asset("/Engine/BasicShapes/Plane"))
    ism.set_material(0, mat)
    ism.set_cast_shadow(False)
    ism.set_collision_enabled(unreal.CollisionEnabled.NO_COLLISION)
    ism.set_num_custom_data_floats(len(DATA))
    ism.set_editor_property("bounds_scale", 4.0)
    rows = list(_launches(doc, emitters, most))
    # Each instance is a speck at its launch: the material opens it into a sprite where the particle is.
    ism.add_instances([unreal.Transform(location=[p + c for p, c in zip(at, corner)], scale=[1e-4] * 3) for at, _ in rows], False, True)
    for i, (_, data) in enumerate(rows):
        for j, value in enumerate(data):
            ism.set_custom_data_value(i, j, value, False)
    ism.modify()
    return ism, rows


def _mesh(path):
    task = unreal.AssetImportTask()
    name = "SM_JD_" + os.path.splitext(os.path.basename(path))[0]
    for k, v in (("filename", path), ("destination_path", f"{DEST}/{name}"), ("destination_name", name), ("automated", True), ("replace_existing", True), ("save", False)):
        task.set_editor_property(k, v)
    unreal.AssetToolsHelpers.get_asset_tools().import_asset_tasks([task])
    found = [unreal.EditorAssetLibrary.load_asset(p) for p in task.get_editor_property("imported_object_paths") or []]
    mesh = next((m for m in found if m and m.get_class().get_name() == "StaticMesh"), None)
    if mesh is None:
        raise RuntimeError(f"Unreal made no StaticMesh from {path}")
    return mesh


def set_property(name, value):
    """Set one property (`"light_bloom"`, `"lava_flow"`…) and have everything follow."""
    mpc = unreal.EditorAssetLibrary.load_asset(f"{DEST}/MPC_JD_Effects")
    scalars = list(mpc.get_editor_property("scalar_parameters"))
    p = next((p for p in scalars if str(p.get_editor_property("parameter_name")) == name), None)
    if p is None:
        raise KeyError(name)
    p.set_editor_property("default_value", float(value))
    mpc.set_editor_property("scalar_parameters", scalars)
    _save(mpc)
    apply()


def apply():
    """Push MPC_JD_Effects to the actors that hold their own values: sun, fog, post, mirror."""
    mpc = unreal.EditorAssetLibrary.load_asset(f"{DEST}/MPC_JD_Effects")
    v = {str(p.get_editor_property("parameter_name")): p.get_editor_property("default_value") for p in mpc.get_editor_property("scalar_parameters")}
    tint = {str(p.get_editor_property("parameter_name")): p.get_editor_property("default_value") for p in mpc.get_editor_property("vector_parameters")}
    size = max(tint["world"].b, tint["world"].a) / 100
    sun, fog, post, mirror = (_find("JD " + n) for n in ("Sun", "Haze", "Post", "Mirror"))
    if sun:
        light = sun.get_component_by_class(unreal.DirectionalLightComponent)
        light.set_editor_property("light_source_angle", v["light_sun_angle_deg"])
        light.set_editor_property("intensity", v["sun_lux"])
        light.set_cast_shadows(v["light_shadows"] > 0)
        light.set_cast_volumetric_shadow(True)
    if fog:
        c = fog.get_component_by_class(unreal.ExponentialHeightFogComponent)
        # Unreal's fog falls by 2^(−density·cm/1000): per metre and base e that is 14.43 × ours.
        to = 10 / math.log(2)
        haze, storm = v["light_volumetric"] ** 2 * 3.912 / (2 * size), 3.912 / 1000 * v["dust_storm"] ** 2
        c.set_fog_density(to * (haze + storm))
        c.set_fog_height_falloff(to / v["light_volumetric_height_m"])
        c.set_editor_property("enable_volumetric_fog", True)
        c.set_editor_property("volumetric_fog_scattering_distribution", v["light_volumetric_anisotropy"])
        c.set_editor_property("volumetric_fog_distance", size * 100)
        share = storm / max(haze + storm, 1e-9)
        d = tint["tint_dust"]
        c.set_editor_property("volumetric_fog_albedo", unreal.Color(*(int(255 * (1 + (x - 1) * share)) for x in (d.r, d.g, d.b)), 255))
        fog.set_actor_hidden_in_game(haze + storm <= 0)
        c.set_visibility(haze + storm > 0)
    if post:
        s = post.get_editor_property("settings")
        for name, value in (("auto_exposure_bias", math.log2(max(v["light_exposure"], 0.01))), ("bloom_intensity", v["light_bloom"] * 2), ("bloom_threshold", v["light_bloom_threshold"]), ("vignette_intensity", v["light_vignette"])):
            s.set_editor_property("override_" + name, True)
            s.set_editor_property(name, value)
        post.set_editor_property("settings", s)
    if mirror:
        mirror.get_component_by_class(unreal.PlanarReflectionComponent).set_visibility(v["water_reflection"] > 0)
    return v


def build(profile, landscape_corner_cm=(0.0, 0.0, 0.0)):
    """Build the effects of a profile folder around a Landscape whose north-west corner (at height 0)
    is at `landscape_corner_cm`. Returns a summary; building again replaces the last effects."""
    with open(os.path.join(profile, "effects.json"), encoding="utf-8") as f:
        doc = json.load(f)
    if doc.get("format") != "jenga-dunia-effects/1":
        raise RuntimeError(f"not an effects export this script reads: {doc.get('format')}")
    # Every actor of an earlier build: this export may have no sea, no falls, no smoke.
    ours = {"JD " + name for name in ("Sun", "Haze", "Post", "Ground", "Water", "Sea", "Mirror", *KINDS)}
    for old in _actors().get_all_level_actors():
        if old.get_actor_label() in ours:
            _actors().destroy_actor(old)
    mpc = _collection(doc, landscape_corner_cm)
    ex, ey = (100 * e for e in doc["world_extent_m"])
    lo, hi = (100 * h for h in doc["height_range_m"])
    cx, cy, cz = landscape_corner_cm
    maps = {k: jd_landscape_material._import(os.path.join(profile, f), DEST, f"T_JD_{k}", "flow") for k, f in doc["maps"].items()}

    az, el = doc["sun"]["azimuth_deg"], doc["sun"]["elevation_deg"]
    # Travelling away from the sun: X east, Y south.
    yaw = math.degrees(math.atan2(math.cos(math.radians(az)), -math.sin(math.radians(az))))
    sun = _spawn(unreal.DirectionalLight, "JD Sun", (cx, cy, cz + hi + 10000), unreal.Rotator(roll=0, pitch=-el, yaw=yaw))
    sun.get_component_by_class(unreal.DirectionalLightComponent).set_mobility(unreal.ComponentMobility.MOVABLE)
    _spawn(unreal.ExponentialHeightFog, "JD Haze", (cx + ex / 2, cy + ey / 2, cz + lo))
    post = _spawn(unreal.PostProcessVolume, "JD Post", (cx, cy, cz))
    post.set_editor_property("unbound", True)

    ground = _spawn(unreal.DecalActor, "JD Ground", (cx + ex / 2, cy + ey / 2, cz + (lo + hi) / 2), unreal.Rotator(roll=0, pitch=-90, yaw=0))
    decal = ground.get_component_by_class(unreal.DecalComponent)
    decal.set_editor_property("decal_size", unreal.Vector((hi - lo) / 2 + 1000, ey / 2, ex / 2))
    decal.set_decal_material(_ground(doc, mpc, maps))
    decal.set_editor_property("fade_screen_size", 0.0)

    water = _water(doc, mpc, maps)
    made = []
    glb = os.path.join(profile, "water.glb")
    if os.path.exists(glb):
        river = _spawn(unreal.StaticMeshActor, "JD Water", (cx + ex / 2, cy + ey / 2, cz))
        river.static_mesh_component.set_static_mesh(_mesh(glb))
        made.append(river)
    notes = []
    if doc["sea_level_m"] is not None and doc["sea_level_m"] * 100 > lo:
        level = cz + 100 * doc["sea_level_m"]
        sea = _spawn(unreal.StaticMeshActor, "JD Sea", (cx + ex / 2, cy + ey / 2, level))
        sea.static_mesh_component.set_static_mesh(unreal.EditorAssetLibrary.load_asset("/Engine/BasicShapes/Plane"))
        sea.set_actor_scale3d(unreal.Vector(ex / 100, ey / 100, 1))
        made.append(sea)
        mirror = _spawn(unreal.PlanarReflection, "JD Mirror", (cx + ex / 2, cy + ey / 2, level + 1))
        mirror.set_actor_scale3d(unreal.Vector(ex / 400, ey / 400, 1))
        if not unreal.SystemLibrary.get_console_variable_bool_value("r.AllowGlobalClipPlane"):
            notes.append("planar reflections need Project Settings ▸ Rendering ▸ Support global clip plane for Planar Reflections (then restart); until then the sea reflects through Lumen or screen space")
    for actor in made:
        component = actor.static_mesh_component
        for i in range(component.get_num_materials()):
            component.set_material(i, water)
        component.set_editor_property("receives_decals", False)
    apply()
    particles = {}
    for kind in KINDS:
        emitters = [e for e in doc["emitters"] if e["kind"] == kind]
        if emitters:
            particles[kind] = _particles(doc, mpc, kind, emitters, landscape_corner_cm)
    for note in notes:
        unreal.log_warning("jd_effects: " + note)
    return {"doc": doc, "mpc": mpc, "particles": particles, "notes": notes}


def _shoot(doc, path):
    """Start a scene capture; call what it returns some frames later to write the picture."""
    ex, ey = (100 * e for e in doc["world_extent_m"])
    hi = 100 * doc["height_range_m"][1]
    target = unreal.RenderingLibrary.create_render_target2d(unreal.EditorLevelLibrary.get_editor_world(), 960, 600, unreal.TextureRenderTargetFormat.RTF_RGBA8_SRGB)
    at = unreal.Vector(-0.1 * ex, 1.3 * ey, hi + 0.3 * ex)
    look = unreal.MathLibrary.find_look_at_rotation(at, unreal.Vector(ex / 2, ey / 2, 0.3 * hi))
    actor = _spawn(unreal.SceneCapture2D, "JD Shot", (at.x, at.y, at.z), look)
    capture = actor.get_component_by_class(unreal.SceneCaptureComponent2D)
    for k, v in (("texture_target", target), ("capture_source", unreal.SceneCaptureSource.SCS_FINAL_TONE_CURVE_HDR), ("fov_angle", 60.0), ("always_persist_rendering_state", True), ("capture_every_frame", True)):
        capture.set_editor_property(k, v)

    def finish():
        capture.capture_scene()
        unreal.RenderingLibrary.export_render_target(unreal.EditorLevelLibrary.get_editor_world(), target, os.path.dirname(path), os.path.basename(path))
        _actors().destroy_actor(actor)

    return finish


def check():
    """scripts/unreal-import-check.sh --effects: build, read everything back, compile, take a picture."""
    import time
    import traceback

    profile, out = os.environ["JD_PROFILE"], os.environ["JD_OUT"]
    report = {"ok": False, "engine": unreal.SystemLibrary.get_engine_version()}

    def write():
        with open(out, "w", encoding="utf-8") as f:
            json.dump(report, f, indent=2)
        unreal.SystemLibrary.quit_editor()

    try:
        terrain = os.environ.get("JD_TERRAIN")
        unreal.get_editor_subsystem(unreal.LevelEditorSubsystem).new_level(f"{DEST}/L_JD_Check{int(time.time())}")
        built = build(profile)
        doc = built["doc"]
        ex, ey = (100 * e for e in doc["world_extent_m"])
        if terrain:  # stands in for the Landscape, which Unreal's Python cannot make
            ground = _spawn(unreal.StaticMeshActor, "JD Terrain", (ex / 2, ey / 2, 0))
            ground.static_mesh_component.set_static_mesh(_mesh(terrain))
        _spawn(unreal.SkyAtmosphere, "JD Sky")
        sky = _spawn(unreal.SkyLight, "JD Skylight").get_component_by_class(unreal.SkyLightComponent)
        sky.set_mobility(unreal.ComponentMobility.MOVABLE)
        sky.set_editor_property("real_time_capture", True)
        have = {str(p.get_editor_property("parameter_name")): p.get_editor_property("default_value") for p in built["mpc"].get_editor_property("scalar_parameters")}
        for p in doc["properties"]:
            key = f"{p['group']}_{p['key']}"
            assert abs(have[key] - p["value"]) <= 1e-5 * max(1, abs(p["value"])), key
        report["properties"] = len(doc["properties"])
        report["particles"] = {}
        for kind, (ism, rows) in built["particles"].items():
            assert ism.get_instance_count() == len(rows), kind
            t = ism.get_instance_transform(len(rows) - 1, True)
            assert math.dist((t.translation.x, t.translation.y, t.translation.z), rows[-1][0]) < 1, kind
            data = ism.get_editor_property("per_instance_sm_custom_data")
            assert len(data) == len(rows) * len(DATA) and all(abs(a - b) < 1e-3 * max(1, abs(b)) for a, b in zip(data[-len(DATA):], rows[-1][1])), kind
            report["particles"][kind] = len(rows) // 3
        # The light travels away from the sun; the collection's edits reach the actors.
        f = _find("JD Sun").get_actor_forward_vector()
        az, el = math.degrees(math.atan2(-f.x, f.y)) % 360, math.degrees(math.asin(-f.z))
        assert abs(az - doc["sun"]["azimuth_deg"]) < 0.01 and abs(el - doc["sun"]["elevation_deg"]) < 0.01, (az, el)
        light = _find("JD Sun").get_component_by_class(unreal.DirectionalLightComponent)
        set_property("light_sun_angle_deg", 4.0)
        assert abs(light.get_editor_property("light_source_angle") - 4) < 1e-4, light.get_editor_property("light_source_angle")
        set_property("light_sun_angle_deg", have["light_sun_angle_deg"])
        report["notes"] = built["notes"]
        report["pixel_instructions"] = {}
        for name in ["Ground", "Water", *built["particles"]]:
            mat = unreal.EditorAssetLibrary.load_asset(f"{DEST}/M_JD_{name}")
            n = MEL.get_statistics(mat).get_editor_property("num_pixel_shader_instructions")
            report["pixel_instructions"][name] = n
            assert n > 0, f"M_JD_{name} did not compile (see the log's LogMaterial lines)"
    except Exception:
        report["error"] = traceback.format_exc()
        write()
        return
    picture = os.path.join(profile, "jd-unreal-effects.png")
    finish = _shoot(doc, picture)
    ticks = {"n": 0}

    def tick(_):
        ticks["n"] += 1
        if ticks["n"] < 90:  # let textures stream, the sky light capture and the shaders land
            return
        unreal.unregister_slate_post_tick_callback(handle)
        try:
            finish()
            # Built again from an export without sea, falls or particles: none of the old ones stay.
            with tempfile.TemporaryDirectory() as bare:
                with open(os.path.join(bare, "effects.json"), "w", encoding="utf-8") as f:
                    json.dump({**doc, "emitters": [], "sea_level_m": None, "maps": {}}, f)
                build(bare)
            left = {a.get_actor_label() for a in _actors().get_all_level_actors()} & {"JD Water", "JD Sea", "JD Mirror", *("JD " + k for k in KINDS)}
            assert not left, f"still there after a build without them: {left}"
            report["picture"], report["ok"] = picture, True
        except Exception:
            report["error"] = traceback.format_exc()
        write()

    handle = unreal.register_slate_post_tick_callback(tick)


if os.environ.get("JD_EFFECTS_CHECK"):
    check()

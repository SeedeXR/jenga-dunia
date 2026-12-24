# Jenga Dunia effects in Maya: `effects.json` (from `effects.export`) as native, editable nodes. MIT.
#
#   import jd_effects; control = jd_effects.import_effects("/path/effects.json", terrain=["JD_World"])
#
# One transform, `JD_Effects`, carries every property as a ranged attribute (Channel Box). Everything
# else is connected to it, so changing a value changes the scene: the sun's angle and shadows, Viewport
# 2.0's fog and bloom, the ground's material (dust, hidden sky, subsurface, displacement, flowing lava),
# the water, and one particle object per emitter kind. The particles' positions follow from the time
# alone (a closed form in their expression), so scrubbing works and nothing needs a cache.
#
# In the file u is east and v north from the south-west corner; Maya is y-up in centimetres with the
# terrain centred on the origin: x = 100·(u − extent/2), y = 100·z, z = 100·(extent/2 − v).
import json
import math
import os
import re
import struct
import sys
import tempfile
import zlib

KINDS = ("mist", "spray", "surf", "sand", "dust", "smoke")
AMOUNT = {"mist": "water_mist", "spray": "water_spray", "surf": "water_surf", "sand": "dust_sand", "dust": "dust_dust", "smoke": "smoke_amount"}
# Properties with nothing in Maya to drive (its fog is even with height; the viewport has no vignette).
UNUSED = ("light_vignette", "light_volumetric_height_m", "light_volumetric_anisotropy")
LEVERS = ("Size", "Speed", "Life", "Gravity", "Drag", "Wind", "Opacity")

PARTICLE = """vector $look = jdLook; vector $launch = jdLaunch; vector $air = jdAir;
float $life = $launch.x * jdLife; float $period = max($life, $launch.y);
float $c = time / $period + 1 - $launch.z; float $age = ($c - floor($c)) * $period;
float $t = $age / $life; float $k = max(jdDragPP * jdDrag, 0.01);
vector $drift = <<$air.x * jdWind, -9.81 * $air.y * jdGravity / $k, $air.z * jdWind>>;
float $eased = (1 - exp(-$k * $age)) / $k;
position = jdAt + 100 * ($drift * $age + (jdVelocity * jdSpeed - $drift) * $eased);
float $r = $look.x + ($look.y - $look.x) * sqrt(min($t, 1));
int $shown = ($t < 1) && (jdRank < CONTROL.AMOUNT / EXPORTED);
spriteScaleXPP = spriteScaleYPP = $shown * 200 * $r * jdSize;
opacityPP = $shown * $look.z * jdOpacity * min(1, $t * 10) * min(1, 2 - 2 * min($t, 1));"""


def _cmds():
    import maya.cmds as cmds

    return cmds


def _node(kind, name, **attrs):
    """A shading node: `attr=value`, or `attr="node.plug"` to connect."""
    cmds = _cmds()
    how = "asTexture" if kind in ("file", "fractal", "ramp", "noise", "solidFractal") else "asShader" if kind in ("standardSurface", "lambert", "displacementShader") else "asUtility"
    node = cmds.shadingNode(kind, name="JD_" + name, **{how: True})
    for attr, value in attrs.items():
        _set(f"{node}.{attr.replace('__', '.')}", value)
    return node


def _set(plug, value):
    cmds = _cmds()
    if isinstance(value, str):
        cmds.connectAttr(value, plug, force=True)
    elif isinstance(value, (tuple, list)):
        cmds.setAttr(plug, *value, type="double3" if len(value) == 3 else "double2")
    else:
        cmds.setAttr(plug, value)


def _sum(name, a, b, op=1):
    """a + b (or a − b with op=2)."""
    node = _node("plusMinusAverage", name, operation=op)
    for i, v in enumerate((a, b)):
        _set(f"{node}.input1D[{i}]", v)
    return node + ".output1D"


def _mul(name, a, b):
    return _node("multiplyDivide", name, input1X=a, input2X=b) + ".outputX"


def _expression(name, text):
    return _cmds().expression(name="JD_" + name, string=text, alwaysEvaluate=False)


def _control(doc, folder):
    cmds = _cmds()
    control = cmds.createNode("transform", name="JD_Effects")
    for p in doc["properties"]:
        key = f"{p['group']}_{p['key']}"
        note = " [set by the export]" if p["baked"] else " [unused in Maya]" if key in UNUSED else ""
        unit = f" ({p['unit']})" if p["unit"] else ""
        cmds.addAttr(control, longName=key, niceName=p["label"] + unit + note, attributeType="double", minValue=p["min"], maxValue=p["max"], defaultValue=p["default"])
        cmds.setAttr(f"{control}.{key}", p["value"], keyable=not note, channelBox=not note)
    for name, rgb in doc["tints"].items():
        cmds.addAttr(control, longName="tint_" + name, attributeType="float3", usedAsColor=True)
        for c in "RGB":
            cmds.addAttr(control, longName=f"tint_{name}{c}", attributeType="float", parent="tint_" + name)
        cmds.setAttr(f"{control}.tint_{name}", *rgb, type="float3")
    # What the expressions below work out for the shading nodes.
    for name in ("lavaPhaseA", "lavaPhaseB", "lavaWeightA", "lavaWeightB", "riverPhaseA", "riverPhaseB", "riverWeightA", "riverWeightB"):
        cmds.addAttr(control, longName=name, attributeType="double", hidden=True)
    cmds.addAttr(control, longName="jdEffects", dataType="string")
    cmds.setAttr(control + ".jdEffects", os.path.join(folder, "effects.json"), type="string")
    return control


def _light(doc, control):
    cmds = _cmds()
    shape = cmds.directionalLight(name="JD_Sun", intensity=1.5)
    sun = cmds.listRelatives(shape, parent=True)[0]
    # A light shines along −z; the sun stands `azimuth` clockwise from north (−z).
    cmds.setAttr(sun + ".rotate", -doc["sun"]["elevation_deg"], 180 - doc["sun"]["azimuth_deg"], 0, type="double3")
    cmds.parent(sun, control)
    size = max(doc["world_extent_m"])
    angle = f"{shape}.aiAngle = $a;" if cmds.attributeQuery("aiAngle", node=shape, exists=True) else ""
    _expression("Light", f"""float $a = {control}.light_sun_angle_deg; {shape}.lightAngle = $a; {angle}
{shape}.useDepthMapShadows = {shape}.useRayTraceShadows = {control}.light_shadows > 0;
{shape}.intensity = 1.5 * {control}.light_exposure;""")
    cmds.setAttr(shape + ".dmapResolution", 4096)
    cmds.setAttr(shape + ".shadowRays", 16)
    hw = "hardwareRenderingGlobals"
    cmds.setAttr(hw + ".hwFogFalloff", 1)  # exponential
    cmds.setAttr(hw + ".hwFogAlpha", 1)
    # The core's haze_extinction and storm_extinction, per centimetre.
    _expression("Air", f"""float $h = {control}.light_volumetric * {control}.light_volumetric * 3.912 / {2 * size};
float $s = 3.912 / 1000 * {control}.dust_storm * {control}.dust_storm; float $k = $h + $s; float $d = $s / max($k, 1e-9);
{hw}.hwFogEnable = $k > 0; {hw}.hwFogDensity = $k / 100;
{hw}.hwFogColorR = 0.6 + (({control}.tint_dustR) - 0.6) * $d; {hw}.hwFogColorG = 0.7 + (({control}.tint_dustG) - 0.7) * $d; {hw}.hwFogColorB = 0.82 + (({control}.tint_dustB) - 0.82) * $d;
{hw}.bloomEnable = {control}.light_bloom > 0; {hw}.bloomAmount = {control}.light_bloom; {hw}.bloomThreshold = min({control}.light_bloom_threshold, 1);""")
    return sun


def _map(folder, file, name):
    """A linear map over the whole world, read through the terrain's own UVs."""
    cmds = _cmds()
    tex = _node("file", name)
    cmds.setAttr(tex + ".ignoreColorSpaceFileRules", True)
    cmds.setAttr(tex + ".colorSpace", "Raw", type="string")
    cmds.setAttr(tex + ".fileTextureName", os.path.join(folder, file), type="string")
    place = _node("place2dTexture", name + "Place")
    _set(tex + ".uvCoord", place + ".outUV")
    _set(tex + ".uvFilterSize", place + ".outUvFilterSize")
    return tex


def _advected(control, name, flow, top_mps, amount, extent, repeat):
    """Noise carried along the flow map `flow`: two copies, each fading out as it starts over."""
    period = 8.0
    _expression(name + "Clock", f"""float $c = time / {period}; float $a = $c - floor($c); float $b = $c + 0.5; $b = $b - floor($b);
{control}.{name}PhaseA = -$a * {period} * {top_mps} * {control}.{amount}; {control}.{name}PhaseB = -$b * {period} * {top_mps} * {control}.{amount};
{control}.{name}WeightA = 1 - abs(2 * $a - 1); {control}.{name}WeightB = 1 - abs(2 * $b - 1);""")
    # 0.5 + 0.5·v / top → −1..1, then world shares.
    way = _node("multiplyDivide", name + "Way", input2=(2 / extent[0], 2 / extent[1], 0))
    centred = _node("plusMinusAverage", name + "Centred", operation=2)
    for i, v in enumerate(("outColor", None)):
        for axis, c in (("x", "R"), ("y", "G")):
            _set(f"{centred}.input2D[{i}].input2D{axis}", f"{flow}.{v}{c}" if v else 0.5)
    _set(way + ".input1X", centred + ".output2Dx")
    _set(way + ".input1Y", centred + ".output2Dy")
    uv = _node("place2dTexture", name + "UV")
    out = []
    for half in "AB":
        shift = _node("multiplyDivide", name + "Shift" + half, input1=way + ".output", input2X=f"{control}.{name}Phase{half}", input2Y=f"{control}.{name}Phase{half}")
        moved = _node("plusMinusAverage", name + "Moved" + half)
        for axis, c, s in (("x", "outU", "outputX"), ("y", "outV", "outputY")):
            _set(f"{moved}.input2D[0].input2D{axis}", f"{uv}.{c}")
            _set(f"{moved}.input2D[1].input2D{axis}", f"{shift}.{s}")
        scaled = _node("multiplyDivide", name + "Scaled" + half, input1X=moved + ".output2Dx", input1Y=moved + ".output2Dy", input2X=repeat, input2Y=repeat)
        noise = _node("fractal", name + "Noise" + half, uCoord=scaled + ".outputX", vCoord=scaled + ".outputY", alphaIsLuminance=1, ratio=0.5)
        out.append(_mul(name + "Part" + half, noise + ".outAlpha", f"{control}.{name}Weight{half}"))
    return _sum(name + "Pattern", *out)


def _ground(doc, folder, control, terrain):
    """The terrain's material: what it showed before, under dust, hidden sky and lava."""
    cmds = _cmds()
    meshes = [s for t in terrain for s in (cmds.listRelatives(t, allDescendents=True, type="mesh", fullPath=True) or [])]
    if not meshes:
        return None
    ex, ey = doc["world_extent_m"]
    size = max(ex, ey)
    base = (0.45, 0.42, 0.38)
    for sg in set(cmds.listConnections(meshes, type="shadingEngine") or []):
        for shader in cmds.listConnections(sg + ".surfaceShader") or []:
            for plug in ("baseColor", "color"):
                if cmds.attributeQuery(plug, node=shader, exists=True):
                    source = cmds.listConnections(f"{shader}.{plug}", plugs=True, source=True, destination=False)
                    base = source[0] if source else cmds.getAttr(f"{shader}.{plug}")[0]
                    break
    mat = _node("standardSurface", "Ground", specular=0.15, specularRoughness=0.8, base=1.0)
    if "occlusion" in doc["maps"]:
        hidden = _map(folder, doc["maps"]["occlusion"], "Occlusion")
        share = _mul("OcclusionShare", _mul("OcclusionAmount", hidden + ".outColorR", f"{control}.light_ao"), 0.6)
        base = _node("blendColors", "Occluded", blender=share, color1=(0, 0, 0), color2=base) + ".output"
    if "dust" in doc["maps"]:
        dust = _map(folder, doc["maps"]["dust"], "Settled")
        share = _mul("SettledAmount", dust + ".outColorR", f"{control}.dust_settle")
        base = _node("blendColors", "Dusted", blender=share, color1=control + ".tint_dust", color2=base) + ".output"
    _set(mat + ".baseColor", base)
    _set(mat + ".subsurface", control + ".surface_subsurface")
    _set(mat + ".subsurfaceColor", control + ".tint_subsurface")
    cmds.setAttr(mat + ".subsurfaceScale", 200)
    sg = cmds.sets(renderable=True, noSurfaceShader=True, empty=True, name="JD_GroundSG")
    _set(sg + ".surfaceShader", mat + ".outColor")
    # Relief: the noise property's bumps, and grain a metre wide for the detail tiles' own depth.
    bumps = []
    for name, metres, across in (("Relief", "surface_noise_m", None), ("Grain", "surface_parallax_m", size)):
        place = _node("place2dTexture", name + "Place")
        if across:
            _set(place + ".repeatUV", (across, across))
        else:
            _expression("ReliefSize", f"{place}.repeatU = {place}.repeatV = {size} / max({control}.surface_noise_size_m, 0.1);")
        noise = _node("fractal", name, uvCoord=place + ".outUV", alphaIsLuminance=1, ratio=0.5)
        height = _mul(name + "Height", _sum(name + "Centred", noise + ".outAlpha", 0.5, op=2), 200.0)
        bumps.append(_mul(name + "Metres", height, f"{control}.{metres}"))
    relief = _node("displacementShader", "Displacement", displacement=_sum("ReliefSum", *bumps))
    _set(sg + ".displacementShader", relief + ".displacement")
    if "lava" in doc["maps"]:
        _lava(doc, folder, control, mat, (ex, ey))
    cmds.sets(meshes, edit=True, forceElement=sg)
    return mat


def _lava(doc, folder, control, mat, extent):
    flow = _map(folder, doc["maps"]["lava"], "Lava")
    heat, size = flow + ".outColorB", max(extent)
    plates = _node("multiplyDivide", "Plates", operation=2, input1X=size * 0.05, input2X=control + ".lava_bubble_m") + ".outputX"
    pattern = _advected(control, "lava", flow, doc["lava"]["max_speed_mps"], "lava_flow", extent, plates)
    # Crust floats as plates, more of it the cooler the melt: lid = (cover − plate) / 0.14 + 0.5.
    cover = _mul("Cover", control + ".lava_crust", _sum("Coolness", 1.6, heat, op=2))
    plate = _sum("Plate", _mul("PlateGain", pattern, 2.4), 0.7, op=2)
    lid = _node("remapValue", "Lid", inputValue=_sum("LidEdge", cover, plate, op=2), inputMin=-0.07, inputMax=0.07) + ".outValue"
    open_melt = _node("remapValue", "Melt", inputValue=lid, outputMin=1.0, outputMax=0.12) + ".outValue"
    # Bubbles: a cell noise that churns with the clock.
    place = _node("place2dTexture", "BoilPlace")
    boil = _node("noise", "Boil", uvCoord=place + ".outUV", noiseType=3, alphaIsLuminance=1)
    _expression("BoilClock", f"{boil}.time = time * 0.6; {place}.repeatU = {place}.repeatV = {size / 4} / max({control}.lava_bubble_m, 0.1);")
    burst = _node("remapValue", "Burst", inputValue=boil + ".outAlpha", inputMin=0.6, inputMax=0.95, outputMax=0.5) + ".outValue"
    hot = _mul("Hot", heat, _sum("Heat", open_melt, _mul("Bubbles", burst, control + ".lava_boil")))
    ramp = _node("ramp", "Glow", type=0, interpolation=1, vCoord=hot, uCoord=0.5)
    colors = doc["lava"]["colors"]
    peak = max(max(c) for c in colors) or 1.0
    for i, c in enumerate(colors):
        _set(f"{ramp}.colorEntryList[{i}].position", i / 3)
        _set(f"{ramp}.colorEntryList[{i}].color", tuple(v / peak for v in c))
    _set(mat + ".emissionColor", ramp + ".outColor")
    _set(mat + ".emission", _mul("Emission", _mul("Wet", flow + ".outAlpha", peak), control + ".lava_glow"))


def _water(doc, folder, control, water):
    """The sea (made here), and the bridge's rivers, lakes and falls."""
    cmds = _cmds()
    ex, ey = doc["world_extent_m"]
    meshes = [s for t in water for s in (cmds.listRelatives(t, allDescendents=True, type="mesh", fullPath=True) or [])]
    if doc["sea_level_m"] is not None and doc["sea_level_m"] > doc["height_range_m"][0]:
        sea = cmds.polyPlane(name="JD_Sea", width=ex * 100, height=ey * 100, subdivisionsX=1, subdivisionsY=1, constructionHistory=False)[0]
        cmds.setAttr(sea + ".translateY", doc["sea_level_m"] * 100)
        cmds.parent(sea, control)
        meshes += cmds.listRelatives(sea, shapes=True, fullPath=True)
    if not meshes:
        return []

    def surface(name, **attrs):
        mat = _node("standardSurface", name, specularIOR=1.333, **attrs)
        sg = cmds.sets(renderable=True, noSurfaceShader=True, empty=True, name=f"JD_{name}SG")
        _set(sg + ".surfaceShader", mat + ".outColor")
        _set(mat + ".specular", control + ".water_reflection")
        _set(mat + ".specularRoughness", _sum(name + "Rough", control + ".water_ripple", 0.02))
        return mat, sg

    level, level_sg = surface("Water", baseColor=(0.02, 0.09, 0.12), base=1.0, opacity=(0.85, 0.85, 0.85))
    if "river" in doc["maps"]:
        waves = _advected(control, "river", _map(folder, doc["maps"]["river"], "River"), doc["river"]["max_speed_mps"], "water_flow", (ex, ey), max(ex, ey) / 6)
        bump = _node("bump2d", "Waves", bumpValue=waves)
        _expression("WaveHeight", f"{bump}.bumpDepth = 200 * {control}.water_ripple;")
        _set(level + ".normalCamera", bump + ".outNormal")
    cmds.sets(meshes, edit=True, forceElement=level_sg)
    # Falling sheets: the steep faces, white, in streaks that run down and part (their alpha map).
    steep = []
    for mesh in meshes:
        for line in cmds.polyInfo(mesh, faceNormals=True) or []:
            face, x, y, z = re.match(r"FACE_NORMAL\s+(\d+):\s+(\S+)\s+(\S+)\s+(\S+)", line).groups()
            x, y, z = float(x), float(y), float(z)  # not unit length
            if abs(y) < 0.5 * math.hypot(x, y, z):
                steep.append(f"{mesh}.f[{face}]")
    if steep:
        falls, falls_sg = surface("Falls", baseColor=(0.85, 0.9, 0.93), base=1.0)
        place = cmds.shadingNode("place3dTexture", asUtility=True, name="JD_FallsPlace")
        cmds.setAttr(place + ".scale", 150, 1600, 150, type="double3")
        cmds.parent(place, control)
        streak = _node("solidFractal", "Streaks", alphaIsLuminance=1, placementMatrix=place + ".worldInverseMatrix[0]")
        holes = _node("remapValue", "Holes", inputValue=streak + ".outAlpha", outputMin=1.0, outputMax=0.0)
        _expression("FallsClock", f"""{place}.translateY = -time * {control}.water_flow * 1300;
{holes}.inputMin = 0.62 - 0.25 * {control}.water_breakup; {holes}.inputMax = 0.72 - 0.2 * {control}.water_breakup;""")
        for c in "RGB":
            _set(f"{falls}.opacity{c}", holes + ".outValue")
        cmds.sets(steep, edit=True, forceElement=falls_sg)
    return meshes


def _puff(path, n=64):
    """The sprites' alpha map: a soft disc worn by a little noise, as a PNG."""
    rows = bytearray()
    for y in range(n):
        rows.append(0)
        for x in range(n):
            u, v = (x + 0.5) / n * 2 - 1, (y + 0.5) / n * 2 - 1
            wear = 0.5 + 0.25 * math.sin(5.1 * u + 2.3 * math.sin(4.3 * v)) + 0.25 * math.sin(6.7 * v + 1.9 * math.sin(3.7 * u))
            a = max(0.0, 1 - u * u - v * v) ** 1.5 * (0.55 + 0.45 * wear)
            rows += bytes((255, 255, 255, int(255 * a)))

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    with open(path, "wb") as fh:
        fh.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(bytes(rows))) + chunk(b"IEND", b""))
    return path


def _unit(*key):
    """0..1 from the key: the same particles on every import (the Blender importer's hash)."""
    x = 0x9E3779B97F4A7C15
    for k in key:
        x = ((x ^ (k + 0x9E3779B9)) * 0xBF58476D1CE4E5B9) & 0xFFFFFFFFFFFFFFFF
        x ^= x >> 31
    return (x & 0xFFFFFFFF) / 0x100000000


def _launches(doc, emitters, most):
    """Every particle's launch: (at cm, velocity m/s, (r0, r1, opacity), (life, burst, born), (wind x, gravity, wind z), drag, rank)."""
    ex, ey = doc["world_extent_m"]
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
            yield (
                (100 * (u - ex / 2), 100 * (e["at"][2] + r[5] * e["box_m"][2]), 100 * (ey / 2 - v)),
                (s * math.cos(lift) * math.sin(turn), s * math.sin(lift), -s * math.cos(lift) * math.cos(turn)),
                (*e["radius_m"], e["opacity"]),
                (e["life_s"], e["burst_s"], (wave + 0.125 * r[6]) % 1.0 if e["burst_s"] > 0 else r[6]),
                (e["wind_mps"][0], e["gravity"], -e["wind_mps"][1]),
                e["drag_per_s"],
                (i + r[7]) / n,
            )


def _particles(doc, kind, emitters, control, sprite, most=2000):
    # `most` ponytail: the expression runs per particle on the CPU; raise it for final renders.
    import maya.OpenMaya as om
    import maya.OpenMayaFX as fx

    cmds = _cmds()
    rows = list(_launches(doc, emitters, most))
    transform, shape = cmds.particle(position=[r[0] for r in rows], name="JD_" + kind)
    for name in ("jdAt", "jdVelocity", "jdLook", "jdLaunch", "jdAir"):
        cmds.addAttr(shape, longName=name + "0", dataType="vectorArray")
        cmds.addAttr(shape, longName=name, dataType="vectorArray")
    for name in ("jdDragPP", "jdRank", "opacityPP", "spriteScaleXPP", "spriteScaleYPP"):
        cmds.addAttr(shape, longName=name + "0", dataType="doubleArray")
        cmds.addAttr(shape, longName=name, dataType="doubleArray")
    for name in LEVERS:
        cmds.addAttr(shape, longName="jd" + name, niceName=f"{name} ×", attributeType="double", defaultValue=1, softMinValue=0, softMaxValue=5, keyable=True)
    path = om.MDagPath()
    picked = om.MSelectionList()
    picked.add(shape)
    picked.getDagPath(0, path)
    system = fx.MFnParticleSystem(path)
    for column, name in enumerate(("jdAt", "jdVelocity", "jdLook", "jdLaunch", "jdAir")):
        values = om.MVectorArray()
        for r in rows:
            values.append(om.MVector(*r[column]))
        system.setPerParticleAttribute(name, values)
    for column, name in ((5, "jdDragPP"), (6, "jdRank")):
        values = om.MDoubleArray()
        for r in rows:
            values.append(r[column])
        system.setPerParticleAttribute(name, values)
    cmds.saveInitialState(shape)
    cmds.setAttr(shape + ".particleRenderType", 5)  # sprites
    cmds.setAttr(shape + ".startFrame", -100000)
    text = PARTICLE.replace("CONTROL", control).replace("AMOUNT", AMOUNT[kind]).replace("EXPORTED", str(max(cmds.getAttr(f"{control}.{AMOUNT[kind]}"), 1e-6)))
    cmds.dynExpression(shape, string=text, creation=True)
    cmds.dynExpression(shape, string=text, runtimeAfterDynamics=True)
    mat = _node("lambert", kind, color=tuple(emitters[0]["color"]), diffuse=1.0, translucence=0.5)
    tex = _node("file", kind + "Sprite")
    cmds.setAttr(tex + ".fileTextureName", sprite, type="string")
    _set(mat + ".transparency", tex + ".outTransparency")
    sg = cmds.sets(renderable=True, noSurfaceShader=True, empty=True, name=f"JD_{kind}SG")
    _set(sg + ".surfaceShader", mat + ".outColor")
    cmds.sets(shape, edit=True, forceElement=sg)
    cmds.parent(transform, control)
    return shape


def _clear():
    """Undo the last import: its nodes gone, and every mesh back on the material it had."""
    cmds = _cmds()
    if not cmds.objExists("JD_EffectsRecord"):
        return
    record = json.loads(cmds.getAttr("JD_EffectsRecord.notes"))
    for uuid, sg in record["materials"].items():
        for mesh in cmds.ls(uuid, long=True):
            cmds.sets(mesh, edit=True, forceElement=sg if cmds.objExists(sg) else "initialShadingGroup")
    for uuid in record["nodes"]:
        for node in cmds.ls(uuid, long=True):
            cmds.delete(node)
    if cmds.objExists("JD_EffectsRecord"):
        cmds.delete("JD_EffectsRecord")


def import_effects(path, terrain=(), water=()):
    """Build the effects of `path` (an `effects.json`) around the imported `terrain` and `water`
    transforms. Returns the control's name; importing again replaces the last effects."""
    cmds = _cmds()
    with open(path, encoding="utf-8") as fh:
        doc = json.load(fh)
    if doc.get("format") != "jenga-dunia-effects/1":
        raise RuntimeError(f"not an effects export this script reads: {doc.get('format')}")
    folder = os.path.dirname(os.path.abspath(path))
    _clear()
    before = set(cmds.ls(uuid=True))
    meshes = [s for t in (*terrain, *water) for s in cmds.listRelatives(t, allDescendents=True, type="mesh", fullPath=True) or []]
    materials = {cmds.ls(m, uuid=True)[0]: (cmds.listConnections(m, type="shadingEngine") or ["initialShadingGroup"])[0] for m in meshes}
    control = _control(doc, folder)
    _light(doc, control)
    _ground(doc, folder, control, terrain)
    _water(doc, folder, control, water)
    sprite = _puff(os.path.join(folder, "jd_puff.png"))
    for kind in KINDS:
        emitters = [e for e in doc["emitters"] if e["kind"] == kind]
        if emitters:
            _particles(doc, kind, emitters, control, sprite)
    record = cmds.createNode("network", name="JD_EffectsRecord", skipSelect=True)
    cmds.addAttr(record, longName="notes", dataType="string")
    cmds.setAttr(record + ".notes", json.dumps({"nodes": [u for u in cmds.ls(uuid=True) if u not in before], "materials": materials}), type="string")
    cmds.select(control)
    return control


def _check(argv):
    """Headless: mayapy jd_effects.py <jd> <project> [picture.png] — import, compare every particle
    with the closed form worked out here, change values and see the scene follow, render."""
    import maya.standalone

    maya.standalone.initialize(name="python")
    import maya.cmds as cmds

    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import jd_maya

    rep = {"ok": False, "maya": cmds.about(version=True), "particles": {}}
    try:
        cmds.currentUnit(time="film")
        # The maps go into Maya's project: here a scratch one, not the user's.
        cmds.workspace(tempfile.mkdtemp(prefix="jd-maya-check-"), openWorkspace=True)
        terrain, _ = jd_maya.import_project(argv[1], jd=argv[0])
        control = "JD_Effects"
        # Again on the same ground: the last effects are replaced, not laid over.
        count = len(cmds.ls("JD_*"))
        water = cmds.ls("JD_*_water", transforms=True)
        jd_effects_path = cmds.getAttr(control + ".jdEffects")
        import_effects(jd_effects_path, [terrain], water)
        again = len(cmds.ls("JD_*"))
        assert again == count, f"{again} JD_ nodes after importing again, {count} before"
        assert "sourceimages" in jd_effects_path and cmds.getAttr("hardwareRenderingGlobals.hwFogEnable")
        with open(cmds.getAttr(control + ".jdEffects"), encoding="utf-8") as fh:
            doc = json.load(fh)
        for p in doc["properties"]:
            key = f"{p['group']}_{p['key']}"
            assert abs(cmds.getAttr(f"{control}.{key}") - p["value"]) < 1e-6 and cmds.addAttr(f"{control}.{key}", query=True, maxValue=True) == p["max"], key
            used = cmds.listConnections(f"{control}.{key}", source=False) or any(key == AMOUNT[k] for k in KINDS)
            assert used or p["baked"] or key in UNUSED, f"{key} drives nothing"
        cmds.currentTime(240)
        now = 240 / 24.0
        ex, ey = doc["world_extent_m"]
        for kind in KINDS:
            emitters = [e for e in doc["emitters"] if e["kind"] == kind]
            if not emitters:
                continue
            shape = cmds.listRelatives("JD_" + kind, shapes=True)[0]
            at = cmds.getParticleAttr(shape, attribute="position", array=True)
            size = cmds.getParticleAttr(shape, attribute="spriteScaleXPP", array=True)
            rows = list(_launches(doc, emitters, 2000))
            assert len(at) == 3 * len(rows), (kind, len(at), len(rows))
            shown = 0
            for i, (p0, v0, look, (life, burst, born), (wx, g, wz), k, rank) in enumerate(rows):
                period = max(life, burst)
                c = now / period + 1 - born
                age = (c - math.floor(c)) * period
                k = max(k, 0.01)
                drift = (wx, -9.81 * g / k, wz)
                eased = (1 - math.exp(-k * age)) / k
                want = [p + 100 * (d * age + (v - d) * eased) for p, v, d in zip(p0, v0, drift)]
                miss = math.dist(want, at[3 * i : 3 * i + 3])
                assert miss < 1.0, f"{kind} particle {i} is {miss:.1f} cm from its path"
                shown += size[i] > 0
            assert shown, f"no {kind} shows"
            rep["particles"][kind] = shown
        # The light's +z axis points at the sun: east x, up y, north −z.
        m = cmds.xform("JD_Sun", query=True, matrix=True, worldSpace=True)
        az, el = math.degrees(math.atan2(m[8], -m[10])) % 360, math.degrees(math.asin(m[9]))
        assert abs(az - doc["sun"]["azimuth_deg"]) < 0.01 and abs(el - doc["sun"]["elevation_deg"]) < 0.01, (az, el)
        # Editing: half the sand is about half the sprites; the sun's angle and the fog follow.
        cmds.setAttr(control + ".dust_sand", cmds.getAttr(control + ".dust_sand") / 2)
        cmds.setAttr(control + ".light_sun_angle_deg", 4)
        cmds.currentTime(241)
        cmds.currentTime(240)
        half = sum(s > 0 for s in cmds.getParticleAttr(cmds.listRelatives("JD_sand", shapes=True)[0], attribute="spriteScaleXPP", array=True))
        assert 0.35 < half / rep["particles"]["sand"] < 0.65, half
        assert abs(cmds.getAttr(cmds.listRelatives("JD_Sun", shapes=True)[0] + ".lightAngle") - 4) < 1e-6
        assert cmds.getAttr("hardwareRenderingGlobals.hwFogEnable")
        cmds.setAttr(control + ".dust_sand", cmds.getAttr(control + ".dust_sand") * 2)
        cmds.currentTime(241)
        if len(argv) > 2:
            cam = cmds.camera(farClipPlane=1e7, nearClipPlane=100)[0]
            cmds.setAttr(cam + ".translate", -0.6 * ex * 100, 52000, 0.8 * ey * 100, type="double3")
            aim = cmds.spaceLocator()[0]
            cmds.setAttr(aim + ".translateY", 9000)
            cmds.aimConstraint(aim, cam, aimVector=(0, 0, -1))
            for i, c in enumerate((0.45, 0.6, 0.8)):
                cmds.setAttr(cam + ".backgroundColor" + "RGB"[i], c)
            cmds.ambientLight(intensity=0.35)
            cmds.workspace(os.path.dirname(os.path.abspath(argv[2])), openWorkspace=True)
            cmds.setAttr("defaultRenderGlobals.imageFormat", 32)
            shot = cmds.ogsRender(camera=cam, width=960, height=600, currentFrame=True)
            os.replace(shot, argv[2])
        rep["ok"] = True
    except Exception as e:  # noqa: BLE001 — the report carries the error
        import traceback

        rep["error"] = f"{type(e).__name__}: {e}"
        rep["trace"] = traceback.format_exc()[-900:]
    print("JD_MAYA_EFFECTS " + json.dumps(rep))
    return rep["ok"]


if __name__ == "__main__":
    sys.stdout.flush()
    ok = _check(sys.argv[1:])
    sys.stdout.flush()
    os._exit(0 if ok else 1)

# SPDX-License-Identifier: GPL-3.0-or-later
"""Jenga Dunia effects in Blender: `effects.json` (from `effects.export`) as native, editable objects.

One empty, `JD Effects`, carries every property of the effects as a custom property with its range,
unit and help (Object Properties ▸ Custom Properties). Drivers tie the scene to it, so changing a
property there changes the sun's size, the haze, the materials and the particles at once:

- the sun lamp (its angle gives soft shadows), the haze and dust-storm volume;
- the terrain material's subsurface, noise displacement, settled dust and flowing lava;
- one object per emitter kind (mist, spray, surf, sand, dust, smoke) whose geometry nodes place each
  particle from the scene's time alone: no simulation, no cache, the same frame every render.

Positions in the file are u east, v north from the world's south-west corner; the imported terrain is
centred on the origin with x east, y north, z up, so x = u − extent/2 and y = v − extent/2.
"""

import json
import math
import os

import bpy

KINDS = ("mist", "spray", "surf", "sand", "dust", "smoke")
# The property that sets how much of each kind there is.
AMOUNT = {"mist": "water_mist", "spray": "water_spray", "surf": "water_surf", "sand": "dust_sand", "dust": "dust_dust", "smoke": "smoke_amount"}

BAKED = ". Worked into the export: change it in Jenga Dunia and import again, or edit the JD particle objects"


def _drive(target, path, control, expression, index=-1, **variables):
    """Drive `target.path` by `expression` over the control's properties (`name=property`)."""
    where = (path, index) if index >= 0 else (path,)
    target.driver_remove(*where)
    curve = target.driver_add(*where)
    driver = curve.driver
    driver.type = "SCRIPTED"
    for name, prop in variables.items():
        var = driver.variables.new()
        var.name = name
        var.targets[0].id = control
        var.targets[0].data_path = f'["{prop}"]'
    driver.expression = expression


class _Nodes:
    """Short-hand for building a node tree: `n(type, input=value-or-socket, …)` returns the node."""

    def __init__(self, tree):
        self.tree, self.x = tree, 0

    def __call__(self, kind, *inputs, props=None, **named):
        node = self.tree.nodes.new(kind)
        self.x += 180
        node.location = (self.x, 0)
        for key, value in (props or {}).items():
            setattr(node, key, value)
        for key, value in [*enumerate(inputs), *((k.replace("_", " "), v) for k, v in named.items())]:
            if value is None:
                continue
            socket = node.inputs[key]
            if isinstance(value, bpy.types.NodeSocket):
                self.tree.links.new(value, socket)
            else:
                socket.default_value = value
        return node

    def math(self, op, *inputs):
        return self("ShaderNodeMath", *inputs, props={"operation": op}).outputs[0]

    def vec(self, op, *inputs):
        node = self("ShaderNodeVectorMath", *inputs[:2], props={"operation": op})
        if op == "SCALE":
            node.inputs["Scale"].default_value = 1.0
            if isinstance(inputs[2], bpy.types.NodeSocket):
                self.tree.links.new(inputs[2], node.inputs["Scale"])
            else:
                node.inputs["Scale"].default_value = inputs[2]
        return node.outputs["Value" if op in ("LENGTH", "DOT_PRODUCT", "DISTANCE") else "Vector"]


def _control(doc, collection, folder):
    """The empty holding every property."""
    obj = bpy.data.objects.new("JD Effects", None)
    obj.empty_display_type = "SPHERE"
    collection.objects.link(obj)
    for p in doc["properties"]:
        key = f"{p['group']}_{p['key']}"
        obj[key] = float(p["value"])
        unit = f" ({p['unit']})" if p["unit"] else ""
        obj.id_properties_ui(key).update(
            min=p["min"], max=p["max"], soft_min=p["min"], soft_max=p["max"], default=p["default"], step=max(p["step"], 1e-3), description=f"{p['label']}{unit}: {p['help']}{BAKED if p['baked'] else ''}"
        )
    for name, rgb in doc["tints"].items():
        obj[f"tint_{name}"] = [float(c) for c in rgb]
        obj.id_properties_ui(f"tint_{name}").update(subtype="COLOR", min=0.0, max=1.0, description=f"Colour of {name} (linear)")
    obj["jd_effects"] = os.path.join(folder, "effects.json")
    return obj


def _sun(doc, collection, control):
    data = bpy.data.lights.new("JD Sun", "SUN")
    data.energy = 4.0
    obj = bpy.data.objects.new("JD Sun", data)
    az, el = math.radians(doc["sun"]["azimuth_deg"]), math.radians(doc["sun"]["elevation_deg"])
    # A lamp shines along its −Z; the sun stands at azimuth clockwise from north (+Y).
    obj.rotation_euler = (math.pi / 2 - el, 0.0, math.pi - az)
    collection.objects.link(obj)
    _drive(data, "angle", control, "radians(a)", a="light_sun_angle_deg")
    _drive(data, "use_shadow", control, "s > 0", s="light_shadows")
    return obj


def _haze(doc, collection, control):
    """A box of air over the world: haze thinning with height, and the storm's dust."""
    ex, ey = doc["world_extent_m"]
    low, high = doc["height_range_m"]
    size = max(ex, ey)
    top = high + max(size * 0.5, 4.0 * control["light_volumetric_height_m"])
    mesh = bpy.data.meshes.new("JD Haze")
    x, y = ex / 2, ey / 2
    v = [(sx * x, sy * y, z) for z in (low - 1.0, top) for sx, sy in ((-1, -1), (1, -1), (1, 1), (-1, 1))]
    mesh.from_pydata(v, [], [(3, 2, 1, 0), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)])
    obj = bpy.data.objects.new("JD Haze", mesh)
    obj.display_type = "BOUNDS"
    collection.objects.link(obj)
    mat = bpy.data.materials.new("JD Haze")
    mat.use_nodes = True
    tree = mat.node_tree
    tree.nodes.clear()
    n = _Nodes(tree)
    z = n("ShaderNodeSeparateXYZ", n("ShaderNodeNewGeometry").outputs["Position"]).outputs["Z"]
    scale = n("ShaderNodeValue").outputs[0]
    haze = n("ShaderNodeValue").outputs[0]
    storm = n("ShaderNodeValue").outputs[0]
    # The extinctions of the core's `haze_extinction` and `storm_extinction`.
    _drive(scale, "default_value", control, "h", h="light_volumetric_height_m")
    _drive(haze, "default_value", control, f"v * v * 3.912 / {2.0 * size}", v="light_volumetric")
    _drive(storm, "default_value", control, "3.912 / 1000 * s * s", s="dust_storm")
    fall = n.math("EXPONENT", n.math("DIVIDE", n.math("SUBTRACT", low, z), scale))
    clean = n("ShaderNodeVolumeScatter", Color=(1, 1, 1, 1), Density=n.math("MULTIPLY", haze, fall))
    _drive(clean.inputs["Anisotropy"], "default_value", control, "g", g="light_volumetric_anisotropy")
    dust = n("ShaderNodeVolumeScatter", Density=n.math("MULTIPLY", storm, fall), Anisotropy=0.5)
    for i in range(3):
        _drive(dust.inputs["Color"], "default_value", control, f"c[{i}]", i, c="tint_dust")
    both = n("ShaderNodeAddShader", clean.outputs[0], dust.outputs[0])
    n("ShaderNodeOutputMaterial", Volume=both.outputs[0])
    mesh.materials.append(mat)
    _drive(obj, "hide_render", control, "v <= 0 and s <= 0", v="light_volumetric", s="dust_storm")
    _drive(obj, "hide_viewport", control, "v <= 0 and s <= 0", v="light_volumetric", s="dust_storm")
    return obj


def _image(folder, name):
    # Read anew (an export to the same folder changes it) and kept in the .blend (the bridge's folder
    # is a temporary one).
    image = bpy.data.images.load(os.path.join(folder, name), check_existing=False)
    image.colorspace_settings.name = "Non-Color"
    image.pack()
    return image


def _map(n, folder, name, uv):
    node = n("ShaderNodeTexImage", uv)
    node.image = _image(folder, name)
    node.extension = "EXTEND"
    return node


def _advected(n, uv_m, velocity, period, sample):
    """Two copies of a pattern carried along `velocity` (m/s), each fading out as it restarts: the
    flow-map trick (Vlachos 2010). `sample(position)` returns a value socket."""
    clock = n("ShaderNodeValue").outputs[0]
    fps = bpy.context.scene.render
    curve = clock.driver_add("default_value")
    curve.driver.expression = f"frame * {fps.fps_base / fps.fps / period}"
    out = []
    for shift in (0.0, 0.5):
        phase = n.math("FRACT", n.math("ADD", clock, shift))
        moved = n.vec("SUBTRACT", uv_m, n.vec("SCALE", velocity, None, n.math("MULTIPLY", phase, period)))
        weight = n.math("SUBTRACT", 1.0, n.math("ABSOLUTE", n.math("SUBTRACT", n.math("MULTIPLY", phase, 2.0), 1.0)))
        out.append((sample(moved), weight))
    (a, wa), (b, wb) = out
    return n.math("ADD", n.math("MULTIPLY", a, wa), n.math("MULTIPLY", b, wb))


def _ground(doc, folder, terrain, control):
    """Add the surface effects to the terrain's own materials, behind whatever they already show."""
    ex, ey = doc["world_extent_m"]
    done = []
    for mat in {slot.material for o in terrain for slot in o.material_slots if slot.material}:
        tree = mat.node_tree
        bsdf = next((x for x in tree.nodes if x.type == "BSDF_PRINCIPLED"), None)
        output = next((x for x in tree.nodes if x.type == "OUTPUT_MATERIAL" and x.is_active_output), None)
        if bsdf is None or output is None:
            continue
        n = _Nodes(tree)
        n.x = -2400
        world = n("ShaderNodeNewGeometry").outputs["Position"]
        uv = n("ShaderNodeVectorMath", world, (1 / ex, 1 / ey, 0.0), (0.5, 0.5, 0.0), props={"operation": "MULTIPLY_ADD"}).outputs[0]

        def under(socket):
            """What feeds `socket` now: its link, or its value."""
            return socket.links[0].from_socket if socket.is_linked else tuple(socket.default_value) if hasattr(socket.default_value, "__len__") else socket.default_value

        def mixed(factor):
            """Base Color ▸ a mix by `factor`; returns the mix's other colour input."""
            mix = n("ShaderNodeMix", props={"data_type": "RGBA"})
            tree.links.new(factor, mix.inputs["Factor"])
            first, second = (s for s in mix.inputs if s.type == "RGBA")
            color = under(bsdf.inputs["Base Color"])
            if isinstance(color, bpy.types.NodeSocket):
                tree.links.new(color, first)
            else:
                first.default_value = color
            tree.links.new(next(s for s in mix.outputs if s.type == "RGBA"), bsdf.inputs["Base Color"])
            return second

        if "occlusion" in doc["maps"]:
            hidden = n("ShaderNodeMath", _map(n, folder, doc["maps"]["occlusion"], uv).outputs["Color"], 0.0, props={"operation": "MULTIPLY", "use_clamp": True})
            _drive(hidden.inputs[1], "default_value", control, "0.6 * a", a="light_ao")
            mixed(hidden.outputs[0]).default_value = (0, 0, 0, 1)
        if "dust" in doc["maps"]:
            amount = n("ShaderNodeMath", _map(n, folder, doc["maps"]["dust"], uv).outputs["Color"], 0.0, props={"operation": "MULTIPLY", "use_clamp": True})
            _drive(amount.inputs[1], "default_value", control, "s", s="dust_settle")
            over = mixed(amount.outputs[0])
            for i in range(3):
                _drive(over, "default_value", control, f"c[{i}]", i, c="tint_dust")
        # Light inside the ground, a couple of metres deep at terrain scale.
        _drive(bsdf.inputs["Subsurface Weight"], "default_value", control, "s", s="surface_subsurface")
        bsdf.inputs["Subsurface Scale"].default_value = 2.0
        for i in range(3):
            _drive(bsdf.inputs["Subsurface Radius"], "default_value", control, f"c[{i}]", i, c="tint_subsurface")
        # Noise relief: full on steep ground, a tenth on the flat (the viewport's rule).
        noise = n("ShaderNodeTexNoise", Vector=world, Detail=4.0)
        _drive(noise.inputs["Scale"], "default_value", control, "1 / max(s, 0.1)", s="surface_noise_size_m")
        up = n("ShaderNodeSeparateXYZ", n("ShaderNodeNewGeometry").outputs["Normal"]).outputs["Z"]
        steep = n("ShaderNodeMapRange", n.math("SUBTRACT", 1.0, up), 0.05, 0.6, 0.1, 1.0).outputs[0]
        coarse = n.math("MULTIPLY", n.math("SUBTRACT", noise.outputs[0], 0.5), steep)
        # The terrain mesh carries no detail tiles: grain a metre wide stands in for their relief.
        grain = n.math("SUBTRACT", n("ShaderNodeTexNoise", Vector=world, Scale=1.0, Detail=6.0).outputs[0], 0.5)
        heights = []
        for shape, prop in ((coarse, "surface_noise_m"), (grain, "surface_parallax_m")):
            height = n("ShaderNodeMath", shape, 0.0, props={"operation": "MULTIPLY"})
            _drive(height.inputs[1], "default_value", control, "2 * m", m=prop)
            heights.append(height.outputs[0])
        relief = n("ShaderNodeDisplacement", n.math("ADD", *heights), 0.0, 1.0)
        if not output.inputs["Displacement"].is_linked:
            tree.links.new(relief.outputs[0], output.inputs["Displacement"])
            mat.displacement_method = "BOTH"
            mat.max_vertex_displacement = 7.0
        if "lava" in doc["maps"]:
            _lava(n, doc, folder, control, bsdf, uv, world)
        done.append(mat)
    return done


def _lava(n, doc, folder, control, bsdf, uv, world):
    """Molten lava on the terrain: a glowing body's colour by its heat, crust carried by the flow."""
    tree = n.tree
    texel = _map(n, folder, doc["maps"]["lava"], uv)
    rgb = n("ShaderNodeSeparateColor", texel.outputs["Color"])
    heat, wet = rgb.outputs["Blue"], texel.outputs["Alpha"]
    top = doc["lava"]["max_speed_mps"]
    speed = n("ShaderNodeValue").outputs[0]
    _drive(speed, "default_value", control, f"f * {top}", f="lava_flow")
    half = n("ShaderNodeCombineXYZ", n.math("MULTIPLY_ADD", rgb.outputs["Red"], 2.0, -1.0), n.math("MULTIPLY_ADD", rgb.outputs["Green"], 2.0, -1.0), 0.0)
    velocity = n.vec("SCALE", half.outputs[0], None, speed)
    plate = n("ShaderNodeValue").outputs[0]
    _drive(plate, "default_value", control, "0.35 / max(b, 0.1)", b="lava_bubble_m")

    def crust(position):
        node = n("ShaderNodeTexNoise", Vector=position, Detail=4.0)
        tree.links.new(plate, node.inputs["Scale"])
        return node.outputs[0]

    pattern = _advected(n, world, velocity, 8.0, crust)
    cover = n("ShaderNodeValue").outputs[0]
    _drive(cover, "default_value", control, "c", c="lava_crust")
    # More crust the cooler it is; it floats as plates with sharp edges.
    lid = n("ShaderNodeMapRange", n.math("SUBTRACT", n.math("MULTIPLY", cover, n.math("SUBTRACT", 1.6, heat)), n.math("MULTIPLY_ADD", pattern, 2.4, -0.7)), -0.07, 0.07, 0.0, 1.0).outputs[0]
    boil = n("ShaderNodeTexVoronoi", Vector=world, props={"voronoi_dimensions": "4D"})
    tree.links.new(n.math("DIVIDE", plate, 0.35), boil.inputs["Scale"])
    second = boil.inputs["W"].driver_add("default_value").driver
    second.expression = f"frame * {bpy.context.scene.render.fps_base / bpy.context.scene.render.fps * 0.6}"
    bubbles = n("ShaderNodeValue").outputs[0]
    _drive(bubbles, "default_value", control, "b", b="lava_boil")
    burst = n.math("MULTIPLY", n.math("MULTIPLY", bubbles, n("ShaderNodeMapRange", boil.outputs["Distance"], 0.0, 0.35, 0.35, 0.0).outputs[0]), heat)
    hot = n.math("ADD", n.math("MULTIPLY", heat, n("ShaderNodeMapRange", lid, 0.0, 1.0, 1.0, 0.12).outputs[0]), burst)
    ramp = n("ShaderNodeValToRGB", hot)
    colors = doc["lava"]["colors"]
    while len(ramp.color_ramp.elements) < 4:
        ramp.color_ramp.elements.new(0.5)
    # A ramp holds 0..1, so the light above 1 goes to the strength.
    peak = max(max(c) for c in colors) or 1.0
    for k, (element, c) in enumerate(zip(ramp.color_ramp.elements, colors)):
        element.position = k / 3
        element.color = (*(v / peak for v in c), 1.0)
    tree.links.new(ramp.outputs["Color"], bsdf.inputs["Emission Color"])
    glow = n("ShaderNodeValue").outputs[0]
    _drive(glow, "default_value", control, f"g * {peak}", g="lava_glow")
    tree.links.new(n.math("MULTIPLY", glow, wet), bsdf.inputs["Emission Strength"])


def _sea(doc, collection):
    """The sea: a sheet at its level over the whole world (None without one)."""
    if doc["sea_level_m"] is None or doc["sea_level_m"] <= doc["height_range_m"][0]:
        return None
    x, y, z = doc["world_extent_m"][0] / 2, doc["world_extent_m"][1] / 2, doc["sea_level_m"]
    mesh = bpy.data.meshes.new("JD Sea")
    mesh.from_pydata([(-x, -y, z), (x, -y, z), (x, y, z), (-x, y, z)], [], [(0, 1, 2, 3)])
    mat = bpy.data.materials.new("JD Sea")
    mat.use_nodes = True
    bsdf = next(x for x in mat.node_tree.nodes if x.type == "BSDF_PRINCIPLED")
    bsdf.inputs["Base Color"].default_value = (0.02, 0.09, 0.12, 1)
    bsdf.inputs["Alpha"].default_value = 0.85
    mesh.materials.append(mat)
    obj = bpy.data.objects.new("JD Sea", mesh)
    collection.objects.link(obj)
    return obj


def _water(control, objects):
    """The bridge's water and falls: a mirror with waves, streaming where it falls."""
    for obj in objects:
        for slot in obj.material_slots:
            tree = slot.material.node_tree if slot.material else None
            bsdf = next((x for x in tree.nodes if x.type == "BSDF_PRINCIPLED"), None) if tree else None
            if bsdf is None:
                continue
            n = _Nodes(tree)
            n.x = -1600
            bsdf.inputs["IOR"].default_value = 1.333
            _drive(bsdf.inputs["Specular IOR Level"], "default_value", control, "0.5 * r", r="water_reflection")
            _drive(bsdf.inputs["Roughness"], "default_value", control, "0.02 + r", r="water_ripple")
            seconds = bpy.context.scene.render.fps_base / bpy.context.scene.render.fps
            # Falling water moves down the sheet, level water ripples in place.
            move = n("ShaderNodeCombineXYZ", 0.0, 0.0, 0.0)
            _drive(move.inputs["Z"], "default_value", control, f"frame * {seconds} * f * 12", f="water_flow")
            world = n("ShaderNodeVectorMath", n("ShaderNodeNewGeometry").outputs["Position"], move.outputs[0], props={"operation": "ADD"}).outputs[0]
            wave = n("ShaderNodeTexNoise", Vector=n.vec("MULTIPLY", world, (1.0, 1.0, 0.15)), Scale=0.8, Detail=4.0)
            bump = n("ShaderNodeBump", Height=wave.outputs[0], Distance=1.0)
            _drive(bump.inputs["Strength"], "default_value", control, "min(1, 10 * r)", r="water_ripple")
            tree.links.new(bump.outputs[0], bsdf.inputs["Normal"])
            # The falls' alpha map: holes open where the sheet is steep, wider with `breakup`.
            up = n("ShaderNodeSeparateXYZ", n("ShaderNodeNewGeometry").outputs["True Normal"]).outputs["Z"]
            sheet = n("ShaderNodeMapRange", n.math("ABSOLUTE", up), 0.3, 0.7, 1.0, 0.0).outputs[0]
            streak = n("ShaderNodeTexNoise", Vector=n.vec("MULTIPLY", world, (1.5, 1.5, 0.12)), Detail=3.0)
            holes = n("ShaderNodeMapRange", streak.outputs[0], 0.0, 0.0, 1.0, 0.0)
            _drive(holes.inputs[1], "default_value", control, "0.62 - 0.25 * b", b="water_breakup")
            _drive(holes.inputs[2], "default_value", control, "0.72 - 0.2 * b", b="water_breakup")
            keep = n.math("SUBTRACT", 1.0, n.math("MULTIPLY", sheet, n.math("SUBTRACT", 1.0, holes.outputs[0])))
            alpha = bsdf.inputs["Alpha"].default_value
            tree.links.new(n.math("MULTIPLY", keep, alpha), bsdf.inputs["Alpha"])


def _puff_material(kind, emitters):
    """A soft ball: denser at its middle, worn by noise, a sprite's alpha map."""
    mat = bpy.data.materials.new(f"JD {kind}")
    mat.use_nodes = True
    tree = mat.node_tree
    tree.nodes.clear()
    n = _Nodes(tree)
    facing = n("ShaderNodeLayerWeight", Blend=0.5).outputs["Facing"]
    body = n.math("POWER", n.math("SUBTRACT", 1.0, facing), 2.0)
    wear = n("ShaderNodeTexNoise", Vector=n("ShaderNodeTexCoord").outputs["Object"], Scale=1.7, Detail=3.0).outputs[0]
    fade = n("ShaderNodeAttribute", props={"attribute_type": "INSTANCER", "attribute_name": "jd_alpha"}).outputs["Fac"]
    alpha = n.math("MULTIPLY", n.math("MULTIPLY", body, n("ShaderNodeMapRange", wear, 0.35, 0.65, 0.2, 1.0).outputs[0]), fade)
    color = (*emitters[0]["color"], 1.0)
    lit = n("ShaderNodeBsdfDiffuse", Color=color)
    through = n("ShaderNodeBsdfTranslucent", Color=color)
    both = n("ShaderNodeMixShader", 0.5, lit.outputs[0], through.outputs[0])
    mix = n("ShaderNodeMixShader", alpha, n("ShaderNodeBsdfTransparent").outputs[0], both.outputs[0])
    n("ShaderNodeOutputMaterial", Surface=mix.outputs[0])
    mat.surface_render_method = "BLENDED"
    return mat


def _particle_group():
    """Geometry nodes placing one emitter kind's particles from the clock.

    Each vertex of the object is a particle carrying where and how it is launched; a particle under
    gravity, drag and wind has a closed-form path, so nothing is simulated or cached."""
    name = "JD Particles"
    if name in bpy.data.node_groups:
        return bpy.data.node_groups[name]
    tree = bpy.data.node_groups.new(name, "GeometryNodeTree")
    face = tree.interface
    face.new_socket("Geometry", in_out="INPUT", socket_type="NodeSocketGeometry")
    for label, default, low, high, tip in (
        ("Amount", 1.0, 0.0, 3.0, "Share of the particles shown, as a multiple of the exported look"),
        ("Size", 1.0, 0.0, 10.0, "Sprite size"),
        ("Speed", 1.0, 0.0, 10.0, "Launch speed"),
        ("Life", 1.0, 0.05, 10.0, "How long a particle lasts"),
        ("Gravity", 1.0, -10.0, 10.0, "Weight felt"),
        ("Drag", 1.0, 0.0, 10.0, "How quickly the air takes a particle along"),
        ("Wind", 1.0, -10.0, 10.0, "Wind carrying the particles"),
        ("Opacity", 1.0, 0.0, 10.0, "Opacity"),
    ):
        s = face.new_socket(label, in_out="INPUT", socket_type="NodeSocketFloat")
        s.default_value, s.min_value, s.max_value, s.description = default, low, high, f"{tip}, × the exported value"
    face.new_socket("Material", in_out="INPUT", socket_type="NodeSocketMaterial")
    face.new_socket("Geometry", in_out="OUTPUT", socket_type="NodeSocketGeometry")
    n = _Nodes(tree)
    gin = n("NodeGroupInput")

    def attr(name, kind="FLOAT"):
        return n("GeometryNodeInputNamedAttribute", props={"data_type": kind}, Name=name).outputs[0]

    look, launch, air, velocity = attr("jd_look", "FLOAT_VECTOR"), attr("jd_launch", "FLOAT_VECTOR"), attr("jd_air", "FLOAT_VECTOR"), attr("jd_velocity", "FLOAT_VECTOR")
    look, launch, air = (n("ShaderNodeSeparateXYZ", v).outputs for v in (look, launch, air))
    life = n.math("MULTIPLY", launch[0], gin.outputs["Life"])
    period = n.math("MAXIMUM", life, launch[1])
    clock = n.math("SUBTRACT", n.math("DIVIDE", n("GeometryNodeInputSceneTime").outputs["Seconds"], period), launch[2])
    age = n.math("MULTIPLY", n.math("FRACT", clock), period)
    t = n.math("DIVIDE", age, life)
    drag = n.math("MAXIMUM", n.math("MULTIPLY", attr("jd_drag"), gin.outputs["Drag"]), 0.01)
    fall = n.math("DIVIDE", n.math("MULTIPLY", n.math("MULTIPLY", air[2], gin.outputs["Gravity"]), -9.81), drag)
    wind = n("ShaderNodeCombineXYZ", n.math("MULTIPLY", air[0], gin.outputs["Wind"]), n.math("MULTIPLY", air[1], gin.outputs["Wind"]), fall).outputs[0]
    launched = n.vec("SCALE", velocity, None, gin.outputs["Speed"])
    # dv/dt = drag·(wind − v) + gravity, solved.
    eased = n.math("DIVIDE", n.math("SUBTRACT", 1.0, n.math("EXPONENT", n.math("MULTIPLY", n.math("MULTIPLY", drag, age), -1.0))), drag)
    moved = n.vec("ADD", n.vec("SCALE", wind, None, age), n.vec("SCALE", n.vec("SUBTRACT", launched, wind), None, eased))
    placed = n("GeometryNodeSetPosition", Geometry=gin.outputs["Geometry"], Offset=moved).outputs[0]
    into = n("ShaderNodeMapRange", t, 0.0, 0.1, 0.0, 1.0).outputs[0]
    out = n("ShaderNodeMapRange", t, 0.5, 1.0, 1.0, 0.0).outputs[0]
    alpha = n.math("MULTIPLY", n.math("MULTIPLY", n.math("MULTIPLY", into, out), look[2]), gin.outputs["Opacity"])
    placed = n("GeometryNodeStoreNamedAttribute", Geometry=placed, Name="jd_alpha", Value=alpha, props={"data_type": "FLOAT"}).outputs[0]
    radius = n.math("ADD", look[0], n.math("MULTIPLY", n.math("SUBTRACT", look[1], look[0]), n.math("SQRT", n("ShaderNodeClamp", t).outputs[0])))
    # Alive now, and among the share shown.
    alive = n("FunctionNodeBooleanMath", n.math("LESS_THAN", t, 1.0), n.math("LESS_THAN", attr("jd_rank"), gin.outputs["Amount"]), props={"operation": "AND"}).outputs[0]
    ball = n("GeometryNodeMeshIcoSphere", Radius=1.0, Subdivisions=2).outputs["Mesh"]
    ball = n("GeometryNodeSetShadeSmooth", Geometry=ball).outputs[0]
    shown = n("GeometryNodeSetMaterial", Geometry=ball, Material=gin.outputs["Material"]).outputs[0]
    points = n("GeometryNodeInstanceOnPoints", Points=placed, Selection=alive, Instance=shown, Scale=n.math("MULTIPLY", radius, gin.outputs["Size"]))
    n("NodeGroupOutput", Geometry=points.outputs[0])
    return tree


def _unit(*key):
    """0..1 from the key: the same particles on every import."""
    x = 0x9E3779B97F4A7C15
    for k in key:
        x = ((x ^ (k + 0x9E3779B9)) * 0xBF58476D1CE4E5B9) & 0xFFFFFFFFFFFFFFFF
        x ^= x >> 31
    return (x & 0xFFFFFFFF) / 0x100000000


def _particles(doc, kind, emitters, collection, control, most=6000):
    """One object for `kind`: a vertex per particle with its launch as attributes."""
    ex, ey = doc["world_extent_m"]
    alive = [e["rate_per_s"] * max(e["life_s"], e["burst_s"]) for e in emitters]
    thin = min(1.0, most / max(sum(alive), 1.0))
    points, velocity, look, launch, air, drag, rank = [], [], [], [], [], [], []
    for k, (e, count) in enumerate(zip(emitters, alive)):
        n = max(1, round(count * thin))
        head, spread = math.radians(e["heading_deg"]), math.radians(e["spread_deg"])
        wave = _unit(k, 0x5EAF)
        # Three times the exported look can be shown; the ranks below 1 are its share.
        for i in range(n * 3):
            r = [_unit(k, i, c) for c in range(8)]
            a, b = (r[0] - 0.5) * e["box_m"][0], (r[1] - 0.5) * e["box_m"][1]
            points.append((e["at"][0] - ex / 2 + a * math.cos(head) + b * math.sin(head), e["at"][1] - ey / 2 - a * math.sin(head) + b * math.cos(head), e["at"][2] + r[5] * e["box_m"][2]))
            lift = min(1.57, math.radians(e["elevation_deg"]) + (r[2] - 0.5) * 2 * spread)
            turn = head + (r[3] - 0.5) * 2 * spread
            v = e["speed_mps"][0] + (e["speed_mps"][1] - e["speed_mps"][0]) * r[4]
            velocity.append((v * math.cos(lift) * math.sin(turn), v * math.cos(lift) * math.cos(turn), v * math.sin(lift)))
            look.append((e["radius_m"][0], e["radius_m"][1], e["opacity"]))
            born = (wave + 0.125 * r[6]) % 1.0 if e["burst_s"] > 0 else r[6]
            launch.append((e["life_s"], e["burst_s"], born))
            air.append((*e["wind_mps"], e["gravity"]))
            drag.append(e["drag_per_s"])
            rank.append((i + r[7]) / n)
    mesh = bpy.data.meshes.new(f"JD {kind}")
    mesh.from_pydata(points, [], [])
    for name, values, dims in (("jd_velocity", velocity, 3), ("jd_look", look, 3), ("jd_launch", launch, 3), ("jd_air", air, 3), ("jd_drag", drag, 1), ("jd_rank", rank, 1)):
        layer = mesh.attributes.new(name, "FLOAT_VECTOR" if dims == 3 else "FLOAT", "POINT")
        flat = [c for v in values for c in v] if dims == 3 else values
        layer.data.foreach_set("vector" if dims == 3 else "value", flat)
    obj = bpy.data.objects.new(f"JD {kind}", mesh)
    collection.objects.link(obj)
    modifier = obj.modifiers.new("JD Particles", "NODES")
    modifier.node_group = _particle_group()
    ids = {item.name: item.identifier for item in modifier.node_group.interface.items_tree if item.item_type == "SOCKET" and item.in_out == "INPUT"}
    material = _puff_material(kind, emitters)
    if hasattr(modifier, "properties"):  # Blender 5.3's typed inputs; before, custom properties
        inputs = modifier.properties.inputs
        getattr(inputs, ids["Material"]).value = material
        amount = getattr(inputs, ids["Amount"]).path_from_id("value")
    else:
        modifier[ids["Material"]] = material
        amount = f'modifiers["JD Particles"]["{ids["Amount"]}"]'
    # The control's amount over the exported one; the rest is this object's own to change.
    exported = max(control[AMOUNT[kind]], 1e-6)
    _drive(obj, amount, control, f"a / {exported}", a=AMOUNT[kind])
    return obj


def _render(scene, control):
    """Exposure, bloom and vignette as the compositor's, soft shadows and reflections on."""
    eevee = scene.eevee
    eevee.use_shadows = True
    eevee.use_raytracing = True
    eevee.use_volumetric_shadows = True
    size = max(o.dimensions.length for o in scene.objects) if scene.objects else 1000.0
    eevee.volumetric_end = max(eevee.volumetric_end, size * 2)
    _drive(scene.view_settings, "exposure", control, "log(max(e, 0.01), 2)", e="light_exposure")
    # Before Blender 5 the compositor is another one: no bloom or vignette there. A compositor of the
    # user's own is left alone.
    if not hasattr(scene, "compositing_node_group"):
        return
    last = scene.compositing_node_group
    if last and not last.name.startswith("JD Post"):
        return
    if last:
        bpy.data.node_groups.remove(last)
    tree = bpy.data.node_groups.new("JD Post", "CompositorNodeTree")
    tree.interface.new_socket("Image", in_out="OUTPUT", socket_type="NodeSocketColor")
    n = _Nodes(tree)
    image = n("CompositorNodeRLayers").outputs["Image"]
    glare = n("CompositorNodeGlare", image)
    glare.inputs["Type"].default_value = "Bloom"
    _drive(glare.inputs["Strength"], "default_value", control, "b", b="light_bloom")
    _drive(glare.inputs["Threshold"], "default_value", control, "t", t="light_bloom_threshold")
    # The corners darken by the viewport's rule.
    at = n.vec("SUBTRACT", n("CompositorNodeImageCoordinates", image).outputs["Normalized"], (0.5, 0.5, 0.0))
    corner = n("ShaderNodeMath", n("ShaderNodeMapRange", n.vec("LENGTH", at), 0.35, 0.9, 0.0, 1.0, props={"interpolation_type": "SMOOTHSTEP"}).outputs[0], 0.0, props={"operation": "MULTIPLY"})
    _drive(corner.inputs[1], "default_value", control, "v", v="light_vignette")
    shaded = n("ShaderNodeVectorMath", glare.outputs["Image"], props={"operation": "SCALE"})
    tree.links.new(n.math("SUBTRACT", 1.0, corner.outputs[0]), shaded.inputs["Scale"])
    n("NodeGroupOutput", shaded.outputs[0])
    scene.compositing_node_group = tree


def _clear(scene):
    """Undo the last import: its objects gone, and every material back to the one it was made from."""
    for obj in list(scene.objects):
        if "jd_effects_part" in obj:
            bpy.data.objects.remove(obj, do_unlink=True)
            continue
        for slot in obj.material_slots:
            if slot.material and slot.material.get("jd_effects_base"):
                slot.material = slot.material["jd_effects_base"]
    for mat in [m for m in bpy.data.materials if m.get("jd_effects_base") and not m.users]:
        bpy.data.materials.remove(mat)
    old = bpy.data.collections.get("JD Effects")
    if old and not old.all_objects:
        bpy.data.collections.remove(old)


def _own_materials(objects):
    """Give the objects copies of their materials to build on; `_clear` puts the originals back."""
    copies = {}
    for slot in (s for o in objects for s in o.material_slots if s.material):
        base = slot.material
        if base not in copies:
            copies[base] = base.copy()
            copies[base]["jd_effects_base"] = base
        slot.material = copies[base]


def import_effects(context, path, terrain=(), water=(), collection=None):
    """Build the effects of `path` (an `effects.json`). `terrain` and `water` are the bridge's imported
    objects, whose materials take the surface effects. Returns the control and what was made; importing
    again replaces the last effects."""
    with open(path, encoding="utf-8") as fh:
        doc = json.load(fh)
    if doc.get("format") != "jenga-dunia-effects/1":
        raise RuntimeError(f"not an effects export this add-on reads: {doc.get('format')}")
    folder = os.path.dirname(os.path.abspath(path))
    _clear(context.scene)
    _own_materials([*terrain, *water])
    if collection is None:
        collection = bpy.data.collections.new("JD Effects")
        context.scene.collection.children.link(collection)
    control = _control(doc, collection, folder)
    made = {"control": control, "sun": _sun(doc, collection, control), "haze": _haze(doc, collection, control)}
    made["materials"] = _ground(doc, folder, terrain, control)
    sea = _sea(doc, collection)
    _water(control, [*water, *([sea] if sea else [])])
    made["particles"] = {}
    for kind in KINDS:
        emitters = [e for e in doc["emitters"] if e["kind"] == kind]
        if emitters:
            made["particles"][kind] = _particles(doc, kind, emitters, collection, control)
    for obj in (control, made["sun"], made["haze"], sea, *made["particles"].values()):
        if obj:
            obj["jd_effects_part"] = True
    _render(context.scene, control)
    context.view_layer.update()
    return control, made

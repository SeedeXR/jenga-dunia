# SPDX-License-Identifier: MIT
"""Build a Landscape material for a Jenga Dunia Unreal profile, inside the Unreal editor.

    Tools ▸ Execute Python Script… → this file, with JD_PROFILE set to the profile folder, or
    import jd_landscape_material; jd_landscape_material.build("/path/to/exports/unreal")

It reads the profile's materials.json and imports each layer's packed tiles — detail_<name>_albedo_height
(RGB colour, A height), detail_<name>_normal (OpenGL, flipped to Unreal's DirectX on import) and
detail_<name>_orm (R ambient occlusion, G roughness, B metallic) — then builds M_JD_Landscape: one
LandscapeLayerBlend per channel (base colour, normal, roughness, ambient occlusion), every layer
height-blended (LB_HeightBlend) on its tile's A, sampled through LandscapeLayerCoords at the layer's
tile_m; layers without tiles blend their flat colour and roughness. Multiply layers (tint, wetness:
`"blend": "multiply"`) are not blended: each is a LandscapeLayerSample of its own Non Weight-Blended
layer (import multiply_<name>.png onto it) that multiplies the blended colour by lerp(1, its colour)
and the roughness by lerp(1, its roughness). Assign the material to the
Landscape: its Paint panel lists the layers by these names — create each layer's info there
(+ ▸ Weight-Blended Layer; Unreal 5.8's Python cannot name a LandscapeLayerInfoObject, its LayerName is
read-only) and import weight_<layer>.png onto it.
"""

import json
import os

import unreal

MEL = unreal.MaterialEditingLibrary


def _import(path, dest, name, kind):
    task = unreal.AssetImportTask()
    for k, v in (("filename", path), ("destination_path", dest), ("destination_name", name),
                 ("automated", True), ("replace_existing", True), ("save", False)):
        task.set_editor_property(k, v)
    unreal.AssetToolsHelpers.get_asset_tools().import_asset_tasks([task])
    tex = unreal.EditorAssetLibrary.load_asset(f"{dest}/{name}")
    if tex is None:
        raise RuntimeError(f"no texture imported from {path}")
    if kind == "normal":
        tex.set_editor_property("compression_settings", unreal.TextureCompressionSettings.TC_NORMALMAP)
        tex.set_editor_property("srgb", False)
        tex.set_editor_property("flip_green_channel", True)  # ours are OpenGL (+Y), Unreal's DirectX
    elif kind == "masks":
        tex.set_editor_property("compression_settings", unreal.TextureCompressionSettings.TC_MASKS)
        tex.set_editor_property("srgb", False)
    elif kind == "flow":  # a water flow map: vectors, so linear and uncompressed, clamped
        tex.set_editor_property("compression_settings", unreal.TextureCompressionSettings.TC_VECTOR_DISPLACEMENTMAP)
        tex.set_editor_property("srgb", False)
        tex.set_editor_property("address_x", unreal.TextureAddress.TA_CLAMP)
        tex.set_editor_property("address_y", unreal.TextureAddress.TA_CLAMP)
    # Saved with its settings: an unsaved texture is gone in the next session and the material,
    # saved, would reference nothing (found by compiling it in a fresh session).
    unreal.EditorAssetLibrary.save_loaded_asset(tex, only_if_is_dirty=False)
    return tex


def _sample(mat, tex, coords, x, y, sampler):
    s = MEL.create_material_expression(mat, unreal.MaterialExpressionTextureSample, x, y)
    s.set_editor_property("texture", tex)
    s.set_editor_property("sampler_type", sampler)
    MEL.connect_material_expressions(coords, "", s, "UVs")
    return s


def _vnoise(p, out):
    """HLSL value noise of float2 `p` into float `out` (0..1): the viewport's `vnoise`/`hash21`."""
    code = f"float2 {out}_i = floor({p}); float2 {out}_f = frac({p}); float2 {out}_s = {out}_f * {out}_f * (3.0 - 2.0 * {out}_f);\n"
    for k, o in enumerate(("0, 0", "1, 0", "0, 1", "1, 1")):
        q = f"{out}_q{k}"
        code += (f"float2 {q} = frac(({out}_i + float2({o})) * float2(123.34, 456.21)); {q} += dot({q}, {q} + 45.32);"
                 f" float {out}_h{k} = frac({q}.x * {q}.y);\n")
    return code + f"float {out} = lerp(lerp({out}_h0, {out}_h1, {out}_s.x), lerp({out}_h2, {out}_h3, {out}_s.x), {out}_s.y);\n"


def _tiled_sample(mat, tex, coords, x, y, kind, tiling, tile_m):
    """A tile sample that hides its repetition — the viewport's algorithm as a Custom HLSL node:
    `detile` blends two copies offset by slow noise (Inigo Quilez, technique 3), `cliff` projects
    the tile from the sides on steep ground (tri-planar, world cm; colour and ORM only — a side-
    projected normal tile would need its axes turned to the face, so normals stay top-down),
    `macro_variation` varies the colour over `macro_m` metres. Same noise as the viewport; where
    the blotches land follows each one's UV and world origin. Returns (node, output) giving float4
    (normals unpacked to XYZ)."""
    detile, macro = float(tiling.get("detile", 0)), float(tiling.get("macro_variation", 0))
    cliff = bool(tiling.get("cliff", False)) and kind != "normal"
    sampler = {"colour": unreal.MaterialSamplerType.SAMPLERTYPE_COLOR, "normal": unreal.MaterialSamplerType.SAMPLERTYPE_NORMAL,
               "masks": unreal.MaterialSamplerType.SAMPLERTYPE_MASKS}[kind]
    if detile <= 0 and not cliff and (macro <= 0 or kind != "colour"):
        return _sample(mat, tex, coords, x, y, sampler), ""
    code = "float2 uv = UV; float2 gx = ddx(uv); float2 gy = ddy(uv);\nfloat4 c = Tex.SampleGrad(TexSampler, uv, gx, gy);\n"
    if detile > 0:
        code += _vnoise("uv * 1.3", "k") + (
            "float l = k * 8.0; float ia = floor(l); float fr = l - ia;\n"
            f"float4 a = Tex.SampleGrad(TexSampler, uv + sin(float2(3.0, 7.0) * ia) * {detile}, gx, gy);\n"
            f"float4 b = Tex.SampleGrad(TexSampler, uv + sin(float2(3.0, 7.0) * (ia + 1.0)) * {detile}, gx, gy);\n"
            "float3 d = a.rgb - b.rgb; c = lerp(a, b, smoothstep(0.2, 0.8, fr - 0.1 * (d.x + d.y + d.z)));\n")
    if cliff:
        cm = float(tile_m) * 100.0
        code += (f"float3 n = normalize(N); float steep = 1.0 - smoothstep(0.55, 0.8, abs(n.z));\n"
                 f"float2 px = W.yz / {cm}; float2 py = W.xz / {cm};\n"
                 "float4 sx = Tex.SampleGrad(TexSampler, px, ddx(px), ddy(px)); float4 sy = Tex.SampleGrad(TexSampler, py, ddx(py), ddy(py));\n"
                 "float wx = abs(n.x) / (abs(n.x) + abs(n.y) + 1e-5); c = lerp(c, lerp(sy, sx, wx), steep);\n")
    if kind == "normal":
        code += "float2 nxy = c.xy * 2.0 - 1.0; c = float4(nxy, sqrt(saturate(1.0 - dot(nxy, nxy))), 1.0);\n"
    if kind == "colour" and macro > 0:
        size_cm = (float(tiling.get("macro_m", 0)) or 50.0 * float(tile_m)) * 100.0
        code += _vnoise(f"W.xy / {size_cm}", "v1") + _vnoise(f"W.xy / {size_cm} * 2.3 + 17.0", "v2") + (
            f"c.rgb *= lerp(1.0, 0.75 + 0.5 * (v1 * 0.65 + v2 * 0.35), {macro});\n")
    code += "return c;"
    custom = MEL.create_material_expression(mat, unreal.MaterialExpressionCustom, x, y)
    custom.set_editor_property("code", code)
    custom.set_editor_property("output_type", unreal.CustomMaterialOutputType.CMOT_FLOAT4)
    names = ["Tex", "UV", "W", "N"]
    inputs = []
    for n in names:
        ci = unreal.CustomInput()
        ci.set_editor_property("input_name", n)
        inputs.append(ci)
    custom.set_editor_property("inputs", inputs)
    obj = MEL.create_material_expression(mat, unreal.MaterialExpressionTextureObject, x - 350, y)
    obj.set_editor_property("texture", tex)
    obj.set_editor_property("sampler_type", sampler)
    MEL.connect_material_expressions(obj, "", custom, "Tex")
    MEL.connect_material_expressions(coords, "", custom, "UV")
    MEL.connect_material_expressions(MEL.create_material_expression(mat, unreal.MaterialExpressionWorldPosition, x - 350, y + 100), "", custom, "W")
    MEL.connect_material_expressions(MEL.create_material_expression(mat, unreal.MaterialExpressionVertexNormalWS, x - 350, y + 200), "", custom, "N")
    return custom, ""


def _channel(mat, node, out, ch, x, y):
    """One channel of a float4 node output (a ComponentMask)."""
    m = MEL.create_material_expression(mat, unreal.MaterialExpressionComponentMask, x, y)
    for c in "rgba":
        m.set_editor_property(c, c == ch)
    MEL.connect_material_expressions(node, out, m, "")
    return m, ""


def _const(mat, cls, x, y, **props):
    e = MEL.create_material_expression(mat, cls, x, y)
    for k, v in props.items():
        e.set_editor_property(k, v)
    return e


def build(profile, dest="/Game/JengaDunia/Landscape"):
    """Import the tiles and (re)build M_JD_Landscape; returns a summary dict."""
    meta = json.load(open(os.path.join(profile, "materials.json")))
    side = json.load(open(os.path.join(profile, "heightmap.png.jd-height.json")))
    cell_m = float(min(side.get("spacing_m") or [1.0, 1.0]))
    layers = [m for m in meta.get("layers", []) if m.get("weightmap")]
    if not layers:
        raise RuntimeError("materials.json has no masked layers: nothing to blend")
    tools = unreal.AssetToolsHelpers.get_asset_tools()
    # Rebuilt in place: a Landscape that already uses M_JD_Landscape keeps it.
    if unreal.EditorAssetLibrary.does_asset_exist(f"{dest}/M_JD_Landscape"):
        mat = unreal.EditorAssetLibrary.load_asset(f"{dest}/M_JD_Landscape")
        MEL.delete_all_material_expressions(mat)
    else:
        mat = tools.create_asset("M_JD_Landscape", dest, unreal.Material, unreal.MaterialFactoryNew())
    blends = {}
    for i, (key, prop) in enumerate((("colour", unreal.MaterialProperty.MP_BASE_COLOR),
                                     ("normal", unreal.MaterialProperty.MP_NORMAL),
                                     ("roughness", unreal.MaterialProperty.MP_ROUGHNESS),
                                     ("ao", unreal.MaterialProperty.MP_AMBIENT_OCCLUSION))):
        b = MEL.create_material_expression(mat, unreal.MaterialExpressionLandscapeLayerBlend, -300, i * 300)
        inputs = []
        for m in layers:
            li = unreal.LayerBlendInput()
            li.set_editor_property("layer_name", _layer(m))
            li.set_editor_property("blend_type", unreal.LandscapeLayerBlendType.LB_HEIGHT_BLEND)
            li.set_editor_property("preview_weight", 1.0 / len(layers))
            inputs.append(li)
        b.set_editor_property("layers", inputs)
        blends[key] = (b, prop)
    summary = {"material": mat.get_path_name(), "layers": [], "textures": 0}
    for k, m in enumerate(layers):
        name, y = _layer(m), k * 900
        textured = all(m.get(f) for f in ("detail_albedo_height", "detail_normal", "detail_orm"))
        if textured:
            coords = _const(mat, unreal.MaterialExpressionLandscapeLayerCoords, -1300, y,
                            mapping_scale=float(m.get("tile_m", 4.0)) / cell_m)
            tex = {
                kind: _import(os.path.join(profile, m[f]), dest, f"T_{name}_{kind}", kind)
                for f, kind in (("detail_albedo_height", "colour"), ("detail_normal", "normal"), ("detail_orm", "masks"))
            }
            summary["textures"] += 3
            tiling, tile_m = m.get("tiling") or {}, float(m.get("tile_m", 4.0))
            ah = _tiled_sample(mat, tex["colour"], coords, -900, y, "colour", tiling, tile_m)
            nm = _tiled_sample(mat, tex["normal"], coords, -900, y + 300, "normal", tiling, tile_m)
            orm = _tiled_sample(mat, tex["masks"], coords, -900, y + 600, "masks", tiling, tile_m)
            # A Custom node gives float4 (output ""): its channels through ComponentMasks; a plain
            # TextureSample has named outputs.
            custom = lambda smp: isinstance(smp[0], unreal.MaterialExpressionCustom)
            pick = lambda smp, ch, name, dy: _channel(mat, *smp, ch, -600, y + dy) if custom(smp) else (smp[0], name)
            summary["custom_nodes"] = summary.get("custom_nodes", 0) + sum(map(custom, (ah, nm, orm)))
            src = {"colour": ah if custom(ah) else (ah[0], "RGB"), "normal": nm if custom(nm) else (nm[0], "RGB"),
                   "roughness": pick(orm, "g", "G", 600), "ao": pick(orm, "r", "R", 700)}
            height = pick(ah, "a", "A", 100)
        else:
            lin = [c ** 2.2 for c in m.get("albedo_srgb", [0.5, 0.5, 0.5])]
            col = _const(mat, unreal.MaterialExpressionConstant3Vector, -900, y,
                         constant=unreal.LinearColor(lin[0], lin[1], lin[2], 1.0))
            nrm = _const(mat, unreal.MaterialExpressionConstant3Vector, -900, y + 150, constant=unreal.LinearColor(0, 0, 1, 1))
            rough = _const(mat, unreal.MaterialExpressionConstant, -900, y + 300, r=float(m.get("roughness", 0.8)))
            one = _const(mat, unreal.MaterialExpressionConstant, -900, y + 450, r=1.0)
            src = {"colour": (col, ""), "normal": (nrm, ""), "roughness": (rough, ""), "ao": (one, "")}
            height = (_const(mat, unreal.MaterialExpressionConstant, -900, y + 600, r=0.5), "")
        for key, (b, _) in blends.items():
            node, out = src[key]
            MEL.connect_material_expressions(node, out, b, f"Layer {name}")
            MEL.connect_material_expressions(height[0], height[1], b, f"Height {name}")
        summary["layers"].append({"name": name, "textured": textured, "blend": "LB_HeightBlend"})
    # Multiply layers on top of the blend: out × lerp(1, factor, the layer's weight).
    mults = [m for m in meta.get("layers", []) if m.get("blend") == "multiply"]
    for key, (b, prop) in blends.items():
        out = b
        for j, m in enumerate(mults if key in ("colour", "roughness") else []):
            x, y = 200 + 450 * j, (0 if key == "colour" else 600)
            # Unmasked (no multiply_map): everywhere, weight 1.
            sample = (_const(mat, unreal.MaterialExpressionLandscapeLayerSample, x, y + 150,
                             parameter_name=m["name"], preview_weight=0.0) if m.get("multiply_map")
                      else _const(mat, unreal.MaterialExpressionConstant, x, y + 150, r=1.0))
            factor = ([c ** 2.2 for c in m["albedo_srgb"]] if key == "colour" else [float(m["roughness"])] * 3)
            f = _const(mat, unreal.MaterialExpressionConstant3Vector, x, y + 250,
                       constant=unreal.LinearColor(factor[0], factor[1], factor[2], 1.0))
            one = _const(mat, unreal.MaterialExpressionConstant, x, y + 350, r=1.0)
            lerp = MEL.create_material_expression(mat, unreal.MaterialExpressionLinearInterpolate, x + 150, y + 200)
            MEL.connect_material_expressions(one, "", lerp, "A")
            MEL.connect_material_expressions(f, "", lerp, "B")
            MEL.connect_material_expressions(sample, "", lerp, "Alpha")
            mul = MEL.create_material_expression(mat, unreal.MaterialExpressionMultiply, x + 300, y)
            MEL.connect_material_expressions(out, "", mul, "A")
            MEL.connect_material_expressions(lerp, "", mul, "B")
            if key == "roughness":  # a scalar output: one channel of the vector product
                mul = _channel(mat, mul, "", "r", x + 400, y)[0]
            out = mul
        MEL.connect_material_property(out, "", prop)
    summary["multiply_layers"] = [m["name"] for m in mults]
    MEL.recompile_material(mat)
    unreal.EditorAssetLibrary.save_loaded_asset(mat)
    return summary


def _layer(m):
    """The landscape layer name of a materials.json entry: its weightmap's name without weight_ / .png."""
    w = os.path.splitext(m["weightmap"])[0]
    return w[len("weight_"):] if w.startswith("weight_") else w


if __name__ == "__main__" and os.environ.get("JD_PROFILE") and not os.environ.get("JD_OUT"):
    unreal.log("JD_LANDSCAPE_MATERIAL " + json.dumps(build(os.environ["JD_PROFILE"])))

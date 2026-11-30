"""Compile M_JD_Landscape for this machine's shader platform and add the result to the report.

Run by scripts/unreal-import-check.sh as a second pass with a real RHI (-RenderOffscreen): the
first pass runs under -NullRHI, where no shader compiles. JD_OUT is the report to update.
"""
import json, os, traceback
import unreal

OUT = os.environ["JD_OUT"]
report = json.load(open(OUT)) if os.path.exists(OUT) else {}
try:
    mat = unreal.EditorAssetLibrary.load_asset("/Game/JengaDunia/Landscape/M_JD_Landscape")
    if mat is None:
        raise RuntimeError("M_JD_Landscape not found (the first pass builds it)")
    mel = unreal.MaterialEditingLibrary
    mel.recompile_material(mat)
    st = mel.get_statistics(mat)
    n = st.get_editor_property("num_pixel_shader_instructions")
    report.setdefault("landscape_material", {})["compiled_pixel_shader_instructions"] = n
    report["landscape_material"]["texture_samples"] = st.get_editor_property("num_pixel_texture_samples")
    if not n:
        report["ok"] = False
        report.setdefault("notes", []).append("M_JD_Landscape failed to compile for this platform (see the log's LogMaterial lines)")
except Exception:
    report["ok"] = False
    report["compile_error"] = traceback.format_exc()
json.dump(report, open(OUT, "w"), indent=2)

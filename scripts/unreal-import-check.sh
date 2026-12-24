#!/usr/bin/env bash
# Import a Jenga Dunia export into a scratch Unreal project headlessly and print Unreal's own
# report. Usage: scripts/unreal-import-check.sh <unreal profile dir>
#        scripts/unreal-import-check.sh --mesh <terrain.glb|terrain.fbx>
#        scripts/unreal-import-check.sh --mimea <plants.json>   (the Mimea plugin's add-on; MIMEA_UNREAL = Mimea's integrations/unreal)
#        scripts/unreal-import-check.sh --effects <unreal profile dir> [terrain.glb]   (effects.json: jd_effects.py, and a picture)
# Needs an Unreal Engine 5 install (UNREAL env = the UnrealEditor-Cmd binary, else the newest under
# /Users/Shared/Epic Games). The scratch project is a Blueprint-only .uproject written here with
# the engine's default plugins off (DisableEnginePluginsByDefault: only Python + Interchange load,
# ~11 s a run instead of ~18 s). The very first launch of a freshly installed engine on a machine
# takes minutes (macOS validates and pages in the engine's ~1200 binaries on first load, not a
# shader warm-up: measured 627 module loads at ~0.4 s each, 0 shader jobs); every run after that,
# in any project, takes seconds. The script runs through -ExecutePythonScript (full editor,
# unattended): the pythonscript commandlet asserts inside the asset importers, and
# -NoShaderCompile aborts the editor (NotNull assert). Exit 1 on failure.
set -euo pipefail
MODE=profile
if [ "${1:-}" = "--mesh" ]; then MODE=mesh; MESH="$(cd "$(dirname "$2")" && pwd)/$(basename "$2")"; shift 2
elif [ "${1:-}" = "--mimea" ]; then MODE=mimea; MESH="$(cd "$(dirname "$2")" && pwd)/$(basename "$2")"; shift 2
elif [ "${1:-}" = "--effects" ]; then MODE=effects; DIR="$(cd "$2" && pwd)"; TERRAIN="${3:+$(cd "$(dirname "$3")" && pwd)/$(basename "$3")}"
else DIR="$(cd "$1" && pwd)"; fi
UNREAL="${UNREAL:-$(ls -d "/Users/Shared/Epic Games"/UE_*/Engine/Binaries/Mac/UnrealEditor-Cmd 2>/dev/null | sort -V | tail -1)}"
[ -x "$UNREAL" ] || { echo "no Unreal editor found (set UNREAL)"; exit 2; }
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PROJ="${JD_UNREAL_PROJECT:-$ROOT/target/scratch/UnrealJD}"
VER="$(python3 -c "import json;print(json.load(open('$(dirname "$(dirname "$(dirname "$(dirname "$UNREAL")")")")/Build/Build.version'))['MajorVersion'], end='.')" 2>/dev/null || echo 5.)$(python3 -c "import json;print(json.load(open('$(dirname "$(dirname "$(dirname "$(dirname "$UNREAL")")")")/Build/Build.version'))['MinorVersion'])" 2>/dev/null || echo 8)"
mkdir -p "$PROJ/Content" "$PROJ/Saved"
cat > "$PROJ/UnrealJD.uproject" <<JSON
{ "FileVersion": 3, "EngineAssociation": "$VER", "Category": "", "Description": "Jenga Dunia import check", "DisableEnginePluginsByDefault": true,
  "Plugins": [ { "Name": "PythonScriptPlugin", "Enabled": true }, { "Name": "Interchange", "Enabled": true }, { "Name": "InterchangeEditor", "Enabled": true }, { "Name": "EditorScriptingUtilities", "Enabled": true } ] }
JSON
LOG="$PROJ.log"
set +e
if [ "$MODE" = mimea ]; then
  # Mimea vegetation through Mimea's importer (jd_mimea.verify): every instance against its row.
  # A real RHI: Mimea compiles its flow materials as it imports.
  REPORT="$MESH.jd-unreal-mimea.json"; rm -f "$REPORT"
  JD_MIMEA="$MESH" JD_MIMEA_VERIFY=1 JD_OUT="$REPORT" /usr/bin/time -l "$UNREAL" "$PROJ/UnrealJD.uproject" -ExecutePythonScript="$ROOT/plugins/mimea/unreal/jd_mimea.py" -unattended -nop4 -nosplash -RenderOffscreen -stdout > "$LOG" 2>&1
elif [ "$MODE" = effects ]; then
  # A real RHI: the materials compile and the scene is drawn (jd-unreal-effects.png). -ExecCmds, not
  # -ExecutePythonScript, which quits as the script returns: the picture needs some frames; the script quits.
  REPORT="$DIR/jd-unreal-effects.json"; rm -f "$REPORT" "$DIR/jd-unreal-effects.png"
  JD_EFFECTS_CHECK=1 UE_PYTHONPATH="$ROOT/integrations/unreal" JD_PROFILE="$DIR" JD_TERRAIN="$TERRAIN" JD_OUT="$REPORT" "$UNREAL" "$PROJ/UnrealJD.uproject" -ExecCmds="py import jd_effects" -unattended -nop4 -nosplash -RenderOffscreen -stdout > "$LOG" 2>&1
elif [ "$MODE" = mesh ]; then
  REPORT="$MESH.jd-unreal-import.json"; rm -f "$REPORT"
  JD_MESH="$MESH" JD_OUT="$REPORT" "$UNREAL" "$PROJ/UnrealJD.uproject" -ExecutePythonScript="$ROOT/integrations/unreal/jd_import_check.py" -unattended -nop4 -nosplash -NullRHI -stdout > "$LOG" 2>&1
else
  REPORT="$DIR/jd-unreal-import.json"; rm -f "$REPORT"
  JD_PROFILE="$DIR" JD_OUT="$REPORT" "$UNREAL" "$PROJ/UnrealJD.uproject" -ExecutePythonScript="$ROOT/integrations/unreal/jd_import_check.py" -unattended -nop4 -nosplash -NullRHI -stdout > "$LOG" 2>&1
  # Second pass with a real RHI: the landscape material must compile (NullRHI compiles nothing).
  if [ -f "$DIR/materials.json" ] && grep -q '"weightmap": "weight_' "$DIR/materials.json"; then
    JD_OUT="$REPORT" "$UNREAL" "$PROJ/UnrealJD.uproject" -ExecutePythonScript="$ROOT/integrations/unreal/jd_material_compile_check.py" -unattended -nop4 -nosplash -RenderOffscreen -stdout >> "$LOG" 2>&1
  fi
fi
CODE=$?
set -e
if [ -f "$REPORT" ]; then cat "$REPORT"; python3 -c "import json,sys; sys.exit(0 if json.load(open('$REPORT')).get('ok') else 1)"; else echo "no report written; log tail:"; grep -E 'LogPython|Error' "$LOG" | tail -20; exit 1; fi

#!/usr/bin/env bash
# Import a `terrain.export_profile` Unity directory into a scratch Unity project headlessly and
# print Unity's own report. Usage: scripts/unity-import-check.sh <profile dir> [extent_x,extent_z]
#        scripts/unity-import-check.sh --fbx <file.fbx>      # run our FBX through Unity's importer instead
#        scripts/unity-import-check.sh --urp <profile dir> [extent]  # in a URP project (Terrain Lit, height blend)
#        scripts/unity-import-check.sh --mimea <plants.json> [profile dir] [--gameobjects]
#            # Mimea vegetation through Mimea's importer (MIMEA_UNITY = Mimea's integrations/unity), on the
#            # profile's terrain when given: every plant against its row and the terrain under it
# Needs a Unity editor (UNITY env or the newest under /Applications/Unity/Hub/Editor). Exit 1 on failure.
set -euo pipefail
MODE=profile; URP=
if [ "${1:-}" = "--urp" ]; then URP=1; shift; fi
if [ "${1:-}" = "--fbx" ]; then MODE=fbx; FBX="$(cd "$(dirname "$2")" && pwd)/$(basename "$2")"; shift 2
elif [ "${1:-}" = "--mimea" ]; then
  MODE=mimea; PLANTS="$(cd "$(dirname "$2")" && pwd)/$(basename "$2")"; DIR=""; GO=""
  for a in "${@:3}"; do if [ "$a" = --gameobjects ]; then GO=1; else DIR="$(cd "$a" && pwd)"; fi; done
  EXTENT=""
  [ -d "${MIMEA_UNITY:-}" ] || { echo "--mimea needs MIMEA_UNITY = Mimea's integrations/unity folder" >&2; exit 2; }
else DIR="$(cd "$1" && pwd)"; EXTENT="${2:-}"; fi
UNITY="${UNITY:-$(ls -d /Applications/Unity/Hub/Editor/*/Unity.app/Contents/MacOS/Unity 2>/dev/null | sort -V | tail -1)}"
[ -x "$UNITY" ] || { echo "no Unity editor found (set UNITY)"; exit 2; }
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PROJ="${JD_UNITY_PROJECT:-$ROOT/target/scratch/UnityJD${URP:+-URP}}"
LOG="$PROJ.log"
if [ ! -d "$PROJ/Assets" ]; then
  "$UNITY" -batchmode -nographics -quit -logFile "$LOG" -createProject "$PROJ"
fi
if [ -n "$URP" ] && ! grep -q render-pipelines.universal "$PROJ/Packages/manifest.json"; then
  # URP ships with the editor (BuiltInPackages): no download.
  V=$(python3 -c "import json,sys;print(json.load(open(sys.argv[1]))['version'])" "$(dirname "$(dirname "$UNITY")")/Resources/PackageManager/BuiltInPackages/com.unity.render-pipelines.universal/package.json")
  python3 -c "import json,sys;p=sys.argv[1];m=json.load(open(p));m['dependencies']['com.unity.render-pipelines.universal']=sys.argv[2];json.dump(m,open(p,'w'),indent=2)" "$PROJ/Packages/manifest.json" "$V"
fi
if [ "$MODE" != fbx ] && [ -n "${DIR:-}" ] && [ -f "$DIR/nav.json" ] && ! grep -q com.unity.ai.navigation "$PROJ/Packages/manifest.json"; then
  # The AI Navigation package ships with the editor as a tarball: no download.
  TGZ=$(ls "$(dirname "$(dirname "$UNITY")")"/Resources/PackageManager/Editor/com.unity.ai.navigation-*.tgz 2>/dev/null | sort -V | tail -1)
  [ -n "$TGZ" ] || { echo "nav.json needs com.unity.ai.navigation, and this editor does not bundle it: add it in the Package Manager" >&2; exit 1; }
  python3 -c "import json,sys;p=sys.argv[1];m=json.load(open(p));m['dependencies']['com.unity.ai.navigation']='file:'+sys.argv[2];json.dump(m,open(p,'w'),indent=2)" "$PROJ/Packages/manifest.json" "$TGZ"
fi
rm -rf "$PROJ/Assets/JengaDunia"
mkdir -p "$PROJ/Assets/Editor"
cp "$ROOT"/integrations/unity/Editor/*.cs "$PROJ/Assets/Editor/"
rm -rf "$PROJ/Assets/JengaDuniaRuntime"; mkdir -p "$PROJ/Assets/JengaDuniaRuntime"
cp -R "$ROOT/integrations/unity/Runtime" "$ROOT/integrations/unity/Shaders" "$PROJ/Assets/JengaDuniaRuntime/"
rm -f "$PROJ/Assets/Editor/JengaDuniaMimea.cs"
if [ "$MODE" = mimea ]; then cp "$ROOT/plugins/mimea/unity/Editor/JengaDuniaMimea.cs" "$PROJ/Assets/Editor/"; fi  # the Mimea plugin's add-on
rm -rf "$PROJ/Assets/Mimea" "$PROJ/Assets/JDMimea"
if [ "$MODE" = mimea ]; then
  # Mimea's scripts (Editor stays an Editor folder) and the plants with their weather and assets.
  mkdir -p "$PROJ/Assets/Mimea" "$PROJ/Assets/JDMimea"
  cp -R "$MIMEA_UNITY/Editor" "$MIMEA_UNITY/Runtime" "$MIMEA_UNITY/Shaders" "$PROJ/Assets/Mimea/"
  STEM="$(basename "$PLANTS" .json)"; SRC="$(dirname "$PLANTS")"
  ASSETS="$(python3 -c "import json,sys;print(json.load(open(sys.argv[1]))['assets_dir'])" "$PLANTS")"
  cp "$PLANTS" "$PROJ/Assets/JDMimea/"
  [ -f "$SRC/${STEM}_weather.json" ] && cp "$SRC/${STEM}_weather.json" "$PROJ/Assets/JDMimea/"
  cp -R "$SRC/$ASSETS" "$PROJ/Assets/JDMimea/"
fi
set +e
if [ "$MODE" = mimea ]; then
  SCENE=""
  if [ -n "$DIR" ]; then
    "$UNITY" -batchmode -nographics -quit -logFile "$LOG" -projectPath "$PROJ" -executeMethod JengaDunia.Import.Run -jdDir "$DIR" || { echo "terrain import failed"; cat "$DIR/jd-unity-import.json" 2>/dev/null; exit 1; }
    SCENE="Assets/JengaDunia/Terrain.unity"
  fi
  REPORT="$PROJ/Assets/JDMimea/$(basename "$PLANTS").jd-unity-mimea.json"; rm -f "$REPORT"
  /usr/bin/time -l "$UNITY" -batchmode -quit -logFile "$LOG" -projectPath "$PROJ" -executeMethod JengaDunia.Mimea.Check -jdMimea "Assets/JDMimea/$(basename "$PLANTS")" ${SCENE:+-jdScene "$SCENE"} ${GO:+-jdGameObjects 1} 2> "$LOG.time"
  CODE=$?; grep -E " real|maximum resident" "$LOG.time" || true
elif [ "$MODE" = fbx ]; then
  rm -f "$FBX.jd-unity-import.json"
  "$UNITY" -batchmode -nographics -quit -logFile "$LOG" -projectPath "$PROJ" -executeMethod JengaDunia.Import.Fbx -jdFbx "$FBX"
  CODE=$?; REPORT="$FBX.jd-unity-import.json"
else
  rm -f "$DIR/jd-unity-import.json"
  # Effects need the GPU: their shaders compile and a picture of them is taken (jd-unity-effects.png).
  SHOT=""; [ -f "$DIR/effects.json" ] && SHOT="$DIR/jd-unity-effects.png"
  # shellcheck disable=SC2046
  "$UNITY" -batchmode $([ -n "$SHOT" ] || echo -nographics) -quit -logFile "$LOG" -projectPath "$PROJ" -executeMethod JengaDunia.Import.Run -jdDir "$DIR" ${EXTENT:+-jdExtent "$EXTENT"} ${URP:+-jdUrp 1} ${SHOT:+-jdShot "$SHOT"}
  CODE=$?; REPORT="$DIR/jd-unity-import.json"
fi
set -e
if [ -f "$REPORT" ]; then cat "$REPORT"; else echo "no report written; log tail:"; tail -30 "$LOG"; fi
exit $CODE

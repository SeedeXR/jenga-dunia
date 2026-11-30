#!/usr/bin/env bash
# Import a `terrain.export_profile` Unity directory into a scratch Unity project headlessly and
# print Unity's own report. Usage: scripts/unity-import-check.sh <profile dir> [extent_x,extent_z]
#        scripts/unity-import-check.sh --fbx <file.fbx>      # run our FBX through Unity's importer instead
#        scripts/unity-import-check.sh --urp <profile dir> [extent]  # in a URP project (Terrain Lit, height blend)
# Needs a Unity editor (UNITY env or the newest under /Applications/Unity/Hub/Editor). Exit 1 on failure.
set -euo pipefail
MODE=profile; URP=
if [ "${1:-}" = "--urp" ]; then URP=1; shift; fi
if [ "${1:-}" = "--fbx" ]; then MODE=fbx; FBX="$(cd "$(dirname "$2")" && pwd)/$(basename "$2")"; shift 2; else DIR="$(cd "$1" && pwd)"; EXTENT="${2:-}"; fi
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
if [ "$MODE" != fbx ] && [ -f "$DIR/nav.json" ] && ! grep -q com.unity.ai.navigation "$PROJ/Packages/manifest.json"; then
  # The AI Navigation package ships with the editor as a tarball: no download.
  TGZ=$(ls "$(dirname "$(dirname "$UNITY")")"/Resources/PackageManager/Editor/com.unity.ai.navigation-*.tgz 2>/dev/null | sort -V | tail -1)
  [ -n "$TGZ" ] || { echo "nav.json needs com.unity.ai.navigation, and this editor does not bundle it: add it in the Package Manager" >&2; exit 1; }
  python3 -c "import json,sys;p=sys.argv[1];m=json.load(open(p));m['dependencies']['com.unity.ai.navigation']='file:'+sys.argv[2];json.dump(m,open(p,'w'),indent=2)" "$PROJ/Packages/manifest.json" "$TGZ"
fi
rm -rf "$PROJ/Assets/JengaDunia"
mkdir -p "$PROJ/Assets/Editor"
cp "$ROOT/integrations/unity/Editor/JengaDuniaImport.cs" "$PROJ/Assets/Editor/"
set +e
if [ "$MODE" = fbx ]; then
  rm -f "$FBX.jd-unity-import.json"
  "$UNITY" -batchmode -nographics -quit -logFile "$LOG" -projectPath "$PROJ" -executeMethod JengaDunia.Import.Fbx -jdFbx "$FBX"
  CODE=$?; REPORT="$FBX.jd-unity-import.json"
else
  rm -f "$DIR/jd-unity-import.json"
  "$UNITY" -batchmode -nographics -quit -logFile "$LOG" -projectPath "$PROJ" -executeMethod JengaDunia.Import.Run -jdDir "$DIR" ${EXTENT:+-jdExtent "$EXTENT"} ${URP:+-jdUrp 1}
  CODE=$?; REPORT="$DIR/jd-unity-import.json"
fi
set -e
if [ -f "$REPORT" ]; then cat "$REPORT"; else echo "no report written; log tail:"; tail -30 "$LOG"; fi
exit $CODE

#!/usr/bin/env bash
# A small world with everything the effects need — sea, river, waterfalls, lava, a strong wind — and
# every effect on, exported for the engine checks (scripts/*-effects-check.sh).
# Usage: scripts/effects-world.sh <out dir>   → <out>/World.jdproj and <out>/unity, <out>/unreal
set -euo pipefail
cd "$(dirname "$0")/.."
JD="${JD_BIN:-target/debug/jd}"
OUT="$(mkdir -p "$1" && cd "$1" && pwd)"
P="$OUT/World.jdproj"
SAVE=--save
# The op's own line of the envelopes printed (open, the op, save); a failed one stops the script.
op() {
  "$JD" --json op "$1" --project "$P" $SAVE --params "$2" | python3 -c '
import json, sys
last = [json.loads(l) for l in sys.stdin if l.strip()]
r = next((e for e in last if e["op"] == sys.argv[1]), last[-1])
if r["status"] != "ok": sys.exit(f"{sys.argv[1]}: {r}")
print(json.dumps(r))' "$1"
}
id() { python3 -c 'import json,sys; print(json.load(sys.stdin)["result"]["id"])'; }
rm -rf "$P"
"$JD" --json op project.create --params "{\"path\":\"$P\",\"name\":\"World\",\"world\":{\"resolution_px\":[128,128],\"extent_m\":[1024,1024],\"tile_size\":128,\"halo\":0,\"origin\":[0,0],\"seed\":7,\"wind\":{\"azimuth_deg\":270,\"speed_mps\":14}}}" >/dev/null
nodes=$(op graph.list '{}')
kind() { python3 -c 'import json,sys; print(next(n["id"] for n in json.loads(sys.argv[1])["result"]["nodes"] if n["kind"].startswith(sys.argv[2])))' "$nodes" "$1"; }
noise=$(kind jd.noise); height=$(kind jd.output)
op graph.set_param "{\"id\":\"$noise\",\"key\":\"height_range_m\",\"value\":[-60,260]}" >/dev/null
add() { op graph.add_node "{\"kind\":\"$1\",\"params\":$2}" | id; }
wire() { op graph.connect "{\"from\":\"$1\",\"from_port\":\"$2\",\"to\":\"$3\",\"to_port\":\"$4\"}" >/dev/null; }
rivers=$(add jd.hydrology.rivers@1 '{"threshold":0.4}')
falls=$(add jd.hydrology.waterfalls@1 '{"min_drop_m":4,"min_gradient":0.3}')
lava=$(add jd.volcanic.lava@1 '{"eruption_s":240,"duration_s":300,"vent_rate_m3_s":120}')
sea=$(add jd.hydrology.sea_level@1 '{"level_m":0}')
water=$(add jd.output.height@1 '{"layer":"river_water"}')
wire "$noise" out "$rivers" in; wire "$rivers" out "$falls" in; wire "$rivers" rivers "$falls" rivers
wire "$falls" out "$lava" in; wire "$lava" out "$height" in; wire "$lava" out "$sea" in
wire "$rivers" water "$water" in
op graph.evaluate '{}' >/dev/null
op project.set_look '{"materials":[{"mask":null,"albedo":[0.62,0.5,0.36],"roughness":0.9,"detail":{"tile_m":24,"bump":0.6,"contrast":0.5,"seed":3}}],
  "sun":{"azimuth_deg":230,"elevation_deg":28},
  "effects":{"light":{"shadows":1,"sun_angle_deg":1.5,"ao":0.8,"volumetric":0.4,"bloom":0.3},
  "surface":{"parallax_m":0.4,"noise_m":1.5,"noise_size_m":10,"subsurface":0.3},
  "water":{"reflection":1,"flow":1,"mist":1,"spray":1,"surf":1},
  "lava":{"flow":1,"boil":0.7,"glow":2},"dust":{"sand":1,"dust":0.5,"settle":0.5,"storm":0.1},"smoke":{"amount":1}}}' >/dev/null
SAVE= # one at a time: a project has one opener
for e in unity unreal; do
  op terrain.export_profile "{\"profile\":\"$e\",\"dir\":\"$OUT/$e\",\"water\":true,\"effects\":true,\"materials\":[{\"mask\":null,\"albedo\":[0.62,0.5,0.36],\"roughness\":0.9,\"detail\":{\"tile_m\":24,\"bump\":0.6,\"contrast\":0.5,\"seed\":3}}]}" \
    | python3 -c 'import json,sys; r=json.load(sys.stdin); print(r["status"], r.get("error") or r["result"]["files"], [w["message"][:120] for w in r.get("warnings",[])])'
done
op terrain.export_mesh "{\"path\":\"$OUT/terrain.glb\"}" >/dev/null # stands in for the Landscape in Unreal
[ -f "$OUT/unity/effects.json" ] && [ -f "$OUT/unreal/effects.json" ]
python3 -c 'import json,collections,sys; d=json.load(open(sys.argv[1])); print(dict(collections.Counter(e["kind"] for e in d["emitters"])), d["maps"], "falls", len(d["falls"]), "sea", d["sea_level_m"])' "$OUT/unity/effects.json"

import { expect, test } from "@playwright/test";
import { chmodSync, existsSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { cleanWorkspace, connectCore, coreOp, createProject, evaluateAndWait, fitView, installBridge, layerStats, logCount, selectNode, wire } from "./bridge";

/** Mimea vegetation on a coast built in the Editor: the terrain lowered under the sea from the
 *  inspector, the sea-level node added from the graph panel and its depth, exposure and current
 *  wired by hand into published layers, a walkable mask beside them — then `terrain.mimea` (Studio's
 *  "Plant with Mimea") on that world through the same core, with a stand-in `mimea` that answers
 *  `info` the way the real one does: oaks on land, seagrass in its depth band, every plant with its
 *  local wind and water. */
test.describe("Mimea planting on a coast built in the Editor", () => {
  let ws: string;
  test.beforeEach(() => {
    ws = mkdtempSync(path.join(tmpdir(), "jd-e2e-mimea-"));
  });
  test.afterEach(() => cleanWorkspace(ws));

  test("sea level and its layers from the graph panel, then plants by habitat", async ({ page }) => {
    test.setTimeout(240_000);
    // A stand-in `mimea`: `info` gives seagrass a 2–30 m sea habitat, oak land; a variant run
    // writes `<name>.glb` where it is told, as the real binary does.
    const fake = path.join(ws, "mimea");
    writeFileSync(
      fake,
      `#!/bin/sh
if [ "$1" = info ]; then
  case "$2" in *seagrass*) echo '{"name":"seagrass","seed":4,"habitat":{"medium":"water","depth_m":[2,30]}}';;
  *) echo '{"name":"oak","seed":9,"habitat":{"medium":"air"}}';; esac
  exit 0
fi
while [ $# -gt 0 ]; do case "$1" in -n) n=$2; shift;; -o) o=$2; shift;; esac; shift; done
echo glb > "$o/$n.glb"; echo '{}'
`,
    );
    chmodSync(fake, 0o755);
    // The core finds it through MIMEA_BIN: a request cannot name the program to run.
    const core = await connectCore(ws, { MIMEA_BIN: fake });
    await installBridge(page, core);
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(String(e)));
    await createProject(core, path.join(ws, "Coast.jdproj"), 1024, 128);
    await page.goto("/?autosave=0");
    await expect(page.locator("header")).toContainText("World — 128²");
    await evaluateAndWait(page, "generate");
    const inspector = page.getByTestId("graph-inspector");
    const panel = page.getByTestId("graph-panel");
    const node = (kind: string) => panel.locator(".react-flow__node", { hasText: kind });
    const field = (name: string) => inspector.locator("label").filter({ has: page.locator("span", { hasText: new RegExp(`^${name}$`) }) }).locator("input");
    const setParam = async (n: ReturnType<typeof node>, name: string, value: string) => {
      await fitView(page, n);
      await selectNode(n);
      const before = await logCount(page, "graph.set_param: ok");
      await field(name).fill(value);
      await field(name).blur();
      await expect.poll(() => logCount(page, "graph.set_param: ok")).toBeGreaterThan(before);
    };
    // The noise dips 120 m below the sea: a coast.
    await setParam(node("jd.noise.fbm@1"), "height_range_m", "-120,180");
    for (const kind of ["jd.hydrology.sea_level@1", "jd.mask.walkable@1"]) {
      await page.getByTestId("graph-kind").selectOption(kind);
      await page.getByTestId("graph-add").click();
      await expect(node(kind)).toHaveCount(1);
    }
    // Four published layers: depth, exposure, current and the mask.
    const outs = panel.locator(".react-flow__node", { hasText: "jd.output.height@1" });
    const names = ["depth", "exposure", "current", "mask"];
    for (const [i, name] of names.entries()) {
      await page.getByTestId("graph-kind").selectOption("jd.output.height@1");
      await page.getByTestId("graph-add").click();
      await expect(outs).toHaveCount(2 + i);
      await setParam(outs.last(), "layer", name);
    }
    const out = (name: string) => panel.locator(".react-flow__node", { hasText: "jd.output.height@1" }).filter({ hasText: name });
    await fitView(page, node("jd.hydrology.sea_level@1"));
    await wire(page, node("jd.noise.fbm@1"), node("jd.hydrology.sea_level@1"));
    await wire(page, node("jd.noise.fbm@1"), node("jd.mask.walkable@1"), "out", "in");
    for (const port of ["depth", "exposure", "current"]) await wire(page, node("jd.hydrology.sea_level@1"), out(port), port);
    await wire(page, node("jd.mask.walkable@1"), out("mask"));
    await evaluateAndWait(page, "graph-evaluate", 120_000);
    const depth = await layerStats(core, "depth");
    expect(depth.max).toBeGreaterThan(20); // open sea deep enough for the seagrass band
    expect((await layerStats(core, "mask")).max).toBe(1);

    for (const p of ["oak", "seagrass"]) writeFileSync(path.join(ws, `${p}.species`), "{}");
    const r = (await coreOp(core, "terrain.mimea", {
      mask: "mask", path: "veg/coast.json", spacing_m: 16, seed: 1, presets_dir: ws,
      species: [{ preset: "oak", variants: 2 }, { preset: "seagrass" }],
      sea: { depth: "depth", exposure: "exposure", current: "current", fetch_km: 20 },
    })) as { count: number; dropped: number; variants: string[]; assets_dir: string; sea: { depth_m: number } | null };
    expect(r.variants).toEqual(["oak_v0", "oak_v1", "seagrass_v0", "seagrass_v1", "seagrass_v2"]);
    for (const v of r.variants) expect(existsSync(path.join(r.assets_dir, `${v}.glb`))).toBe(true);
    const file = JSON.parse(readFileSync(path.join(ws, "Coast.jdproj/exports/veg/coast.json"), "utf8")) as { instances: number[][]; world_extent_m: number[] };
    expect(file.world_extent_m).toEqual([1024, 1024]);
    expect(file.instances.length).toBe(r.count);
    const oaks = file.instances.filter((row) => row[0] < 2);
    const grass = file.instances.filter((row) => row[0] >= 2);
    expect(oaks.length).toBeGreaterThan(50);
    expect(grass.length).toBeGreaterThan(50);
    // Oaks on land (no water), seagrass under the sea (below 0 m, with water), wind everywhere.
    expect(oaks.every((row) => row[8] === 0)).toBe(true);
    expect(grass.every((row) => row[2] < 0 && row[8] > 0)).toBe(true);
    expect(file.instances.every((row) => row[6] > 0.4 && row[6] < 1.6)).toBe(true);
    expect(r.sea!.depth_m).toBeGreaterThanOrEqual(2);
    const weather = JSON.parse(readFileSync(path.join(ws, "Coast.jdproj/exports/veg/coast_weather.json"), "utf8"));
    expect(weather.format).toBe("mimea-weather");
    expect(weather.wind.toward_deg).toBe(0); // the world's westerly, blowing toward +x
    // Every edit landed (a live preview refused while two new outputs still published `height` is the
    // preview's own guard, not an edit failing).
    for (const op of ["graph.add_node", "graph.set_param", "graph.connect"]) await expect(page.getByTestId("log")).not.toContainText(`${op}: E_`);
    expect(errors).toEqual([]);
  });
});

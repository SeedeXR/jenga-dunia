import { expect, test } from "@playwright/test";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { cleanWorkspace, connectCore, createProject, evaluateAndWait, fitView, installBridge, layerStats, logCount, selectNode, wire } from "./bridge";

/** The 2026-11-30 nodes (World Machine / Gaea study) driven through the Editor's own UI against the
 *  real core: spliced from the layer stack, their required params typed in the inspector, side
 *  nodes added from the graph panel and wired by hand, every evaluation ok. */
test.describe("new terrain nodes against the real core", () => {
  let ws: string;
  test.beforeEach(() => {
    ws = mkdtempSync(path.join(tmpdir(), "jd-e2e-new-"));
  });
  test.afterEach(() => cleanWorkspace(ws));

  test("heal, seamless, bomber, glacier from the stack; sunlight, wet ground, walkable, match from the graph", async ({ page }) => {
    test.setTimeout(240_000);
    const core = await connectCore(ws);
    await installBridge(page, core);
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(String(e)));
    await createProject(core, path.join(ws, "New.jdproj"), 1024, 128);
    await page.goto("/?autosave=0");
    await expect(page.locator("header")).toContainText("World — 128²");
    await evaluateAndWait(page, "generate");
    const chain = page.getByTestId("layer-chain").locator("li");
    const inspector = page.getByTestId("graph-inspector");
    const node = (kind: string) => page.getByTestId("graph-panel").locator(".react-flow__node", { hasText: kind });
    // The field whose name is exactly `name` ("years" is not "erosion_years").
    const field = (name: string) => inspector.locator("label").filter({ has: page.locator("span", { hasText: new RegExp(`^${name}$`) }) }).locator("input");
    // A new ok evaluation after the click (evaluateAndWait counts them). Not "no error ever in the
    // log": a live preview may run between two edits and be refused on purpose (CI saw the
    // second Height output, still publishing `height`, refused before its layer was renamed).
    const evaluated = () => evaluateAndWait(page, "graph-evaluate", 90_000);
    // Type params one field at a time, each confirmed by its own journaled set_param.
    const typeParams = async (kind: string, values: [string, string][]) => {
      await fitView(page, node(kind));
      await selectNode(node(kind));
      await expect(inspector).toContainText(kind);
      for (const [name, value] of values) {
        const before = await logCount(page, "graph.set_param: ok");
        await field(name).fill(value);
        await field(name).blur();
        await expect.poll(() => logCount(page, "graph.set_param: ok")).toBeGreaterThan(before);
      }
    };

    // Filters with defaults: spliced from the stack's "+", evaluated as they are.
    for (const [i, kind] of ["jd.filter.heal@1", "jd.filter.seamless@1"].entries()) {
      await page.getByTestId("layer-add-kind").selectOption(kind);
      await page.getByTestId("layer-add").click();
      await expect(chain).toHaveCount(2 + i);
      await evaluated();
    }

    // Bomber and glacier from the stack too (their params have defaults, so they evaluate as
    // added); then tuned from the inspector.
    await page.getByTestId("layer-add-kind").selectOption("jd.shape.bomber@1");
    await page.getByTestId("layer-add").click();
    await expect(chain).toHaveCount(4);
    await evaluated();
    await typeParams("jd.shape.bomber@1", [["count", "6"], ["size_m", "60,120"], ["height_m", "5,20"]]);
    await evaluated();
    await page.getByTestId("layer-add-kind").selectOption("jd.erosion.glacier@1");
    await page.getByTestId("layer-add").click();
    await expect(chain).toHaveCount(5);
    await evaluated(); // no snow line set: the top 30 % of the terrain gathers ice
    await typeParams("jd.erosion.glacier@1", [["ela_m", "40"], ["years", "50"]]);
    await evaluated();

    // Side nodes from the graph panel, each with its inspector; sunlight wired by hand from the
    // glacier into its own published layer.
    for (const kind of ["jd.analysis.sunlight@1", "jd.hydrology.wet_ground@1", "jd.mask.walkable@1", "jd.filter.match@1"]) {
      await page.getByTestId("graph-kind").selectOption(kind);
      await page.getByTestId("graph-add").click();
      await expect(node(kind)).toHaveCount(1);
    }
    await typeParams("jd.analysis.sunlight@1", [["days", "30"]]);
    await typeParams("jd.mask.walkable@1", [["max_slope_deg", "35"]]);
    await expect(inspector).toContainText("max_slope_deg");
    // The match node offers its mode as a choice.
    await selectNode(node("jd.filter.match@1"));
    await expect(inspector.locator("select")).toContainText("histogram");
    // The unwired side nodes would hold the evaluation up: wet ground, walkable, match go again.
    for (const kind of ["jd.hydrology.wet_ground@1", "jd.mask.walkable@1", "jd.filter.match@1"]) {
      await fitView(page, node(kind));
      await selectNode(node(kind));
      await page.getByTestId("graph-remove").click();
      await expect(node(kind)).toHaveCount(0);
    }
    await page.getByTestId("graph-kind").selectOption("jd.output.height@1");
    await page.getByTestId("graph-add").click();
    const outs = page.getByTestId("graph-panel").locator(".react-flow__node", { hasText: "jd.output.height@1" });
    await expect(outs).toHaveCount(2);
    const sunOut = outs.last();
    await fitView(page, sunOut);
    await selectNode(sunOut);
    const layer = inspector.locator("label", { hasText: "layer" }).locator("input");
    await layer.fill("sun");
    await layer.blur();
    await expect(page.getByTestId("log")).toContainText("graph.set_param: ok");
    await fitView(page, node("jd.analysis.sunlight@1"));
    await wire(page, node("jd.erosion.glacier@1"), node("jd.analysis.sunlight@1"));
    await wire(page, node("jd.analysis.sunlight@1"), sunOut);
    await evaluated();
    // Every kind that had required params (nothing to add them with) is added from the menu now.
    for (const kind of ["jd.filter.inflate@1", "jd.filter.action@1", "jd.mask.class@1", "jd.math.curve@1", "jd.pattern@1", "jd.input.heightmap@1", "jd.shape.polygon@1", "jd.shape.primitive@1", "jd.shape.stamp@1"]) {
      const before = await logCount(page, "graph.add_node: ok");
      await page.getByTestId("graph-kind").selectOption(kind);
      await page.getByTestId("graph-add").click();
      await expect.poll(() => logCount(page, "graph.add_node: ok")).toBeGreaterThan(before);
      await expect(node(kind)).toHaveCount(1);
      // Out again: an unwired side node (a file node with no file) must not linger in later evaluations.
      await fitView(page, node(kind));
      await selectNode(node(kind));
      await page.getByTestId("graph-remove").click();
      await expect(node(kind)).toHaveCount(0);
    }
    await expect(page.getByTestId("log")).not.toContainText("graph.add_node: E_");
    // The published sunlight layer is real data, relative to flat open ground: never negative,
    // above 1 on slopes facing the sun, not flat.
    const stats = await layerStats(core, "sun");
    expect(stats.min).toBeGreaterThanOrEqual(0);
    expect(stats.max).toBeGreaterThan(1);
    expect(stats.max).toBeLessThan(10); // 3.05 measured: a January sun is low, so a steep slope facing it gets ~3× flat ground
    expect(errors).toEqual([]);
  });
});

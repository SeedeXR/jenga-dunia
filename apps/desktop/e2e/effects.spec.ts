import { expect, test } from "@playwright/test";
import { existsSync, mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { cleanWorkspace, connectCore, coreOp, createProject, evaluateAndWait, installBridge } from "./bridge";

type Dust = { sand: number };
type Preset = { name: string; effects: { dust: Dust } };

/** Effects on a world built in the Editor: the look set, the emitters planned from the evaluated
 *  terrain, the export written — and the Editor still works on the same core afterwards. */
test.describe("Effects through the Editor's core", () => {
  let ws: string;
  test.beforeEach(() => {
    ws = mkdtempSync(path.join(tmpdir(), "jd-e2e-fx-"));
  });
  test.afterEach(() => cleanWorkspace(ws));

  test("set, planned, exported and kept", async ({ page }) => {
    const core = await connectCore(ws);
    await installBridge(page, core);
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(String(e)));
    const project = path.join(ws, "Dunes.jdproj");
    await createProject(core, project, 1024, 128);
    await page.goto("/?autosave=0");
    await evaluateAndWait(page, "generate");

    const { fields, presets } = (await coreOp(core, "effects.fields")) as { fields: unknown[]; presets: Preset[] };
    expect(fields.length).toBeGreaterThan(40);
    const desert = presets.find((p) => p.name === "desert_wind")!;
    // Strong enough wind for the grains, whatever the world's own.
    await coreOp(core, "project.set_look", { effects: { ...desert.effects, dust: { ...desert.effects.dust, gust: 3 } } });
    const plan = (await coreOp(core, "effects.plan")) as { emitters: { kind: string }[] };
    const kinds = new Set(plan.emitters.map((e) => e.kind));
    expect(kinds).toContain("sand");

    const made = (await coreOp(core, "effects.export", { dir: "fx" })) as { dir: string };
    const doc = JSON.parse(readFileSync(path.join(made.dir, "effects.json"), "utf8"));
    expect(doc.format).toBe("jenga-dunia-effects/1");
    expect(doc.properties).toHaveLength(fields.length);
    expect(doc.emitters).toHaveLength(plan.emitters.length);
    for (const file of Object.values(doc.maps) as string[]) expect(existsSync(path.join(made.dir, file))).toBe(true);

    // The Editor goes on: another evaluation, and the look is still there.
    await evaluateAndWait(page, "generate");
    const info = (await coreOp(core, "project.info")) as { look: { effects: { dust: Dust } } };
    expect(info.look.effects.dust.sand).toBe(desert.effects.dust.sand);
    expect(errors).toEqual([]);
  });
});

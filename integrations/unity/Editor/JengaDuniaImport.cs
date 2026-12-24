// Jenga Dunia → Unity Terrain, headless. Rebuilds a Terrain from a `terrain.export_profile`
// directory (heightmap.r16 + sidecar, weight_<name>.png, materials.json, trees_unity.json) and
// writes `jd-unity-import.json` next to it with what Unity actually got — the verification the
// README's manual steps describe, run by `scripts/unity-import-check.sh`:
//   Unity -batchmode -nographics -quit -projectPath <proj> -executeMethod JengaDunia.Import.Run -jdDir <dir> [-jdExtent 5120,5120]
// MIT, like the rest of the repository.
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using UnityEditor;
using UnityEngine;

namespace JengaDunia
{
    public static class Import
    {
        [Serializable] class Sidecar { public int[] size_px; public float[] range_m; public bool flip_y; public double[] spacing_m; }
        [Serializable] class MaterialLayer { public string name; public string weightmap; public float[] albedo_srgb; public float roughness; public string detail_albedo; public string detail_normal; public string detail_mask; public float tile_m; public string blend; }
        [Serializable] class Materials { public MaterialLayer[] layers; }
        [Serializable] class TreeInst { public float x, y, z, nx, nz, yaw_deg, scale; public float[] up; }
        [Serializable] class Trees { public int count; public TreeInst[] instances; }
        [Serializable] class TreeSide { public string model; public int lods; public float cull_m; public bool cast_shadows = true; }
        [Serializable] class NavBox { public float[] min_m; public float[] max_m; }
        [Serializable] class NavDoc { public float max_slope_deg; public NavBox[] boxes; }
        [Serializable] class CaveEntrance { public float u, v, z; public string kind; public bool underwater; }
        [Serializable] class CaveList { public CaveEntrance[] entrances; }
        [Serializable] class WaterDoc { public float[] probe; public string[] layers; }
        [Serializable] class OverlayDoc { public float[] probe; public float lift_m; }
        [Serializable] class RegionDoc { public string file; public float[] world_extent_m; public bool centred; public float[] region_centre_m; public float[] probe_sw, probe_ne; }
        [Serializable] class Report
        {
            public string unity, dir; public bool tree_casts_shadows; public int heightmap_resolution, source_px, alphamap_layers, trees, tree_lods, holes, caves, cave_triangles, water_triangles, mask_maps; public string pipeline, terrain_shader, tree_model; public float tree_distance; public int nav_volumes, navmesh_triangles, nav_probes, nav_probes_open_before, nav_probes_blocked; public float nav_agent_slope; public int nav_agent_types; public bool height_blend; public float cave_entrance_max_dist_m, water_probe_dist_m; public int[] water_flow_px; public float[] water_flow_at_probe; public int road_triangles, cliff_triangles, cliff_vertices_under_terrain; public float road_probe_dist_m, road_ground_gap_m, cliff_probe_dist_m; public string effects; public int region_meshes, region_centred_meshes, region_probes_checked; public float region_probe_max_dist_m;
            public float[] terrain_size, sampled_height_min_max; public string[] layers; public float mean_height; public float[] layer_mean_height; public string[] layer_detail; public float[] layer_tile_m; public List<string> warnings = new List<string>(); public bool ok;
        }

        /// nav.json → one NavMeshModifierVolume (area 1, Not Walkable) per blocked box under JD_Nav, then
        /// a NavMeshSurface on the terrain builds the navmesh and the box centres are probed: none
        /// should lie on it. The AI Navigation package (com.unity.ai.navigation) provides both
        /// components; they are found by name so the importer compiles without it.
        static void Navigation(string dir, GameObject terrain, float baseY, Report report)
        {
            var path = Path.Combine(dir, "nav.json");
            if (!File.Exists(path)) return;
            var doc = JsonUtility.FromJson<NavDoc>(File.ReadAllText(path));
            var volumeType = Type.GetType("Unity.AI.Navigation.NavMeshModifierVolume, Unity.AI.Navigation");
            var surfaceType = Type.GetType("Unity.AI.Navigation.NavMeshSurface, Unity.AI.Navigation");
            if (volumeType == null || surfaceType == null)
            {
                report.warnings.Add("nav.json: the AI Navigation package (com.unity.ai.navigation) is not installed — no NavMeshModifierVolumes placed");
                return;
            }
            // The file's slope as an agent type of its own (the default agent's other sizes), which the
            // surface builds for — the project's default agent is left alone.
            // CreateSettings hands back a copy of a new entry (the default agent's sizes): its slope
            // is written into the project's agent list (ProjectSettings/NavMeshAreas.asset).
            // One "Jenga Dunia" agent type, reused by later imports.
            var navAssets = AssetDatabase.LoadAllAssetsAtPath("ProjectSettings/NavMeshAreas.asset");
            if (navAssets.Length == 0) throw new Exception("ProjectSettings/NavMeshAreas.asset cannot be loaded: no agent type for nav.json's slope");
            var project = new SerializedObject(navAssets[0]);
            var names = project.FindProperty("m_SettingNames");
            var list = project.FindProperty("m_Settings");
            var agentTypeID = -1;
            for (var i = 0; names != null && i < names.arraySize && i < list.arraySize; i++)
                if (names.GetArrayElementAtIndex(i).stringValue == "Jenga Dunia")
                    agentTypeID = list.GetArrayElementAtIndex(i).FindPropertyRelative("agentTypeID").intValue;
            if (agentTypeID < 0)
            {
                agentTypeID = UnityEngine.AI.NavMesh.CreateSettings().agentTypeID;
                project.Update();
                names = project.FindProperty("m_SettingNames");
                list = project.FindProperty("m_Settings");
            }
            for (var i = 0; i < list.arraySize; i++)
            {
                var entry = list.GetArrayElementAtIndex(i);
                if (entry.FindPropertyRelative("agentTypeID").intValue != agentTypeID) continue;
                entry.FindPropertyRelative("agentSlope").floatValue = doc.max_slope_deg;
                // The names list can trail the settings list: grow it so the name sticks.
                while (names != null && names.arraySize <= i) names.InsertArrayElementAtIndex(names.arraySize);
                if (names != null) names.GetArrayElementAtIndex(i).stringValue = "Jenga Dunia";
            }
            project.ApplyModifiedPropertiesWithoutUndo();
            report.nav_agent_types = UnityEngine.AI.NavMesh.GetSettingsCount();
            // The probes: the centres of boxes at least 4 m across (a narrow strip's navmesh edge can
            // sit within reach of its centre), on the ground. Before the volumes they should be on
            // the navmesh (the control); after, none.
            var probes = new List<Vector3>();
            foreach (var b in doc.boxes)
            {
                if (b.max_m[0] - b.min_m[0] < 4 || b.max_m[1] - b.min_m[1] < 4) continue;
                var cx = (b.min_m[0] + b.max_m[0]) / 2; var cz = (b.min_m[1] + b.max_m[1]) / 2;
                probes.Add(new Vector3(cx, terrain.GetComponent<Terrain>().SampleHeight(new Vector3(cx, 0, cz)) + baseY, cz));
            }
            int OnMesh() { var n = 0; foreach (var q in probes) if (UnityEngine.AI.NavMesh.SamplePosition(q, out _, 0.25f, UnityEngine.AI.NavMesh.AllAreas)) n++; return n; }
            var surface = terrain.AddComponent(surfaceType);
            surfaceType.GetProperty("agentTypeID").SetValue(surface, agentTypeID);
            report.nav_agent_slope = UnityEngine.AI.NavMesh.GetSettingsByID((int)surfaceType.GetProperty("agentTypeID").GetValue(surface)).agentSlope;
            surfaceType.GetMethod("BuildNavMesh").Invoke(surface, null);
            report.nav_probes = probes.Count;
            report.nav_probes_open_before = OnMesh();
            var parent = new GameObject("JD_Nav");
            // nav.json: u east, v north, z absolute; the terrain's local frame is x east, z north,
            // and it stands at y = the range's minimum, so world y = z.
            foreach (var b in doc.boxes)
            {
                var g = new GameObject("blocked");
                g.transform.SetParent(parent.transform, false);
                g.transform.position = new Vector3((b.min_m[0] + b.max_m[0]) / 2, (b.min_m[2] + b.max_m[2]) / 2, (b.min_m[1] + b.max_m[1]) / 2);
                var v = g.AddComponent(volumeType);
                volumeType.GetProperty("size").SetValue(v, new Vector3(b.max_m[0] - b.min_m[0], b.max_m[2] - b.min_m[2], b.max_m[1] - b.min_m[1]));
                volumeType.GetProperty("center").SetValue(v, Vector3.zero);
                volumeType.GetProperty("area").SetValue(v, 1); // Not Walkable
                report.nav_volumes++;
            }
            surfaceType.GetMethod("BuildNavMesh").Invoke(surface, null);
            report.navmesh_triangles = UnityEngine.AI.NavMesh.CalculateTriangulation().indices.Length / 3;
            // Only probes that were walkable before count: one already off the navmesh (too steep)
            // proves nothing about the volume over it.
            var open = probes.FindAll(q => UnityEngine.AI.NavMesh.SamplePosition(q, out _, 0.25f, UnityEngine.AI.NavMesh.AllAreas));
            report.nav_probes_blocked = report.nav_probes_open_before - open.Count;
            if (open.Count > 0)
                throw new Exception($"{open.Count} of {report.nav_probes_open_before} walkable box centres are still on the navmesh after the volumes");
            if (report.nav_probes_open_before < probes.Count)
                report.warnings.Add($"nav: {probes.Count - report.nav_probes_open_before} of {probes.Count} box centres were off the navmesh before the volumes (too steep?): they test nothing");
            // The baked navmesh lives in memory until saved as an asset (the editor's Bake button does this).
            var data = surfaceType.GetProperty("navMeshData").GetValue(surface) as UnityEngine.Object;
            if (data != null) AssetDatabase.CreateAsset(data, "Assets/JengaDunia/NavMesh.asset");
            UnityEditor.SceneManagement.EditorSceneManager.SaveScene(UnityEditor.SceneManagement.EditorSceneManager.GetActiveScene(), "Assets/JengaDunia/Terrain.unity");
        }

        /// The terrain material for the active render pipeline: URP / HDRP Terrain Lit with height-based
        /// blending — it reads each layer's mask map B (height) — when there are 4 layers or fewer (Unity
        /// ignores it above); null on the built-in pipeline, which has no height-based blending.
        static Material TerrainMaterial(int layers, bool masks, Report report)
        {
            var rp = UnityEngine.Rendering.GraphicsSettings.currentRenderPipeline;
            report.pipeline = rp == null ? "built-in" : rp.GetType().Name;
            string shaderName = rp == null ? null
                : report.pipeline.Contains("Universal") ? "Universal Render Pipeline/Terrain/Lit"
                : report.pipeline.Contains("HDRenderPipeline") ? "HDRP/TerrainLit" : null;
            if (shaderName == null)
            {
                report.warnings.Add($"{report.pipeline} render pipeline: Unity's default terrain material (no height-based blending, mask maps unused) — URP or HDRP Terrain Lit reads them");
                return null;
            }
            var shader = Shader.Find(shaderName) ?? throw new Exception($"shader {shaderName} not found");
            var mat = new Material(shader) { name = "JD Terrain" };
            var blend = masks && layers <= 4;
            mat.SetFloat("_EnableHeightBlend", blend ? 1f : 0f);
            if (blend) mat.EnableKeyword("_TERRAIN_BLEND_HEIGHT");
            report.height_blend = mat.IsKeywordEnabled("_TERRAIN_BLEND_HEIGHT") && mat.GetFloat("_EnableHeightBlend") > 0.5f;
            mat.SetFloat("_HeightTransition", 0.25f);
            if (masks && layers > 4) report.warnings.Add($"{layers} layers: Unity's height-based blending takes at most 4, so it is off");
            report.terrain_shader = shaderName;
            AssetDatabase.CreateAsset(mat, "Assets/JengaDunia/TerrainLit.mat");
            return mat;
        }

        /// Make URP the project's pipeline (a URP Asset at Assets/JengaDunia-URP.asset) — the headless
        /// check's `--urp` mode; by reflection, so this script compiles without URP installed.
        static void UseUrp()
        {
            var t = Type.GetType("UnityEngine.Rendering.Universal.UniversalRenderPipelineAsset, Unity.RenderPipelines.Universal.Runtime")
                ?? throw new Exception("URP is not installed in this project");
            var create = t.GetMethod("Create", BindingFlags.Public | BindingFlags.Static) ?? throw new Exception("UniversalRenderPipelineAsset.Create not found");
            var args = new object[create.GetParameters().Length];
            // Without a renderer the pipeline draws nothing (only logs so).
            var renderer = ScriptableObject.CreateInstance(Type.GetType("UnityEngine.Rendering.Universal.UniversalRendererData, Unity.RenderPipelines.Universal.Runtime"));
            renderer.GetType().GetField("postProcessData")?.SetValue(renderer, AssetDatabase.LoadMainAssetAtPath("Packages/com.unity.render-pipelines.universal/Runtime/Data/PostProcessData.asset"));
            AssetDatabase.CreateAsset(renderer, "Assets/JengaDunia-URP-Renderer.asset");
            args[0] = renderer;
            var asset = (UnityEngine.Rendering.RenderPipelineAsset)create.Invoke(null, args);
            AssetDatabase.CreateAsset(asset, "Assets/JengaDunia-URP.asset");
            UnityEngine.Rendering.GraphicsSettings.defaultRenderPipeline = asset;
            QualitySettings.renderPipeline = asset;
            AssetDatabase.SaveAssets();
        }

        static string Arg(string name, string fallback = null)
        {
            var args = Environment.GetCommandLineArgs();
            for (var i = 0; i < args.Length - 1; i++) if (args[i] == name) return args[i + 1];
            return fallback;
        }

        [Serializable] class FbxReport { public string unity, file; public int meshes, vertices, triangles; public float[] bounds_size, bounds_min; public string[] mesh_names; public List<string> warnings = new List<string>(); public bool ok; }

        /// Import a Jenga Dunia FBX through Unity's own FBX importer (the Autodesk FBX SDK behind it) and report the mesh it produced:
        ///   Unity -batchmode -nographics -quit -projectPath <proj> -executeMethod JengaDunia.Import.Fbx -jdFbx <file.fbx>
        public static void Fbx()
        {
            var report = new FbxReport { unity = Application.unityVersion };
            try
            {
                var src = Arg("-jdFbx") ?? throw new Exception("-jdFbx <file.fbx> is required");
                report.file = src;
                if (!AssetDatabase.IsValidFolder("Assets/JengaDunia")) AssetDatabase.CreateFolder("Assets", "JengaDunia");
                var dst = "Assets/JengaDunia/" + Path.GetFileName(src);
                File.Copy(src, dst, true);
                AssetDatabase.ImportAsset(dst, ImportAssetOptions.ForceSynchronousImport | ImportAssetOptions.ForceUpdate);
                var names = new List<string>();
                var size = Vector3.zero; var min = Vector3.positiveInfinity;
                foreach (var obj in AssetDatabase.LoadAllAssetsAtPath(dst))
                {
                    if (!(obj is Mesh mesh)) continue;
                    names.Add(mesh.name);
                    report.meshes++;
                    report.vertices += mesh.vertexCount;
                    for (var i = 0; i < mesh.subMeshCount; i++) report.triangles += (int)(mesh.GetIndexCount(i) / 3);
                    size = Vector3.Max(size, mesh.bounds.size); min = Vector3.Min(min, mesh.bounds.min);
                }
                if (report.meshes == 0) throw new Exception("Unity's importer produced no Mesh from " + dst + " (see the editor log for the importer's error)");
                report.mesh_names = names.ToArray();
                report.bounds_size = new[] { size.x, size.y, size.z };
                report.bounds_min = new[] { min.x, min.y, min.z };
                var importer = AssetImporter.GetAtPath(dst) as ModelImporter;
                if (importer != null) report.warnings.Add($"ModelImporter: scale {importer.globalScale}, units {(importer.useFileUnits ? "file" : "unity")}, scale factor {importer.fileScale}");
                report.ok = true;
            }
            catch (Exception e)
            {
                report.ok = false;
                report.warnings.Add("ERROR: " + e.Message);
                Debug.LogError(e);
            }
            var json = JsonUtility.ToJson(report, true);
            Debug.Log("JD_UNITY_FBX " + json);
            if (report.file != null) File.WriteAllText(report.file + ".jd-unity-import.json", json);
            EditorApplication.Exit(report.ok ? 0 : 1);
        }

        public static void Run()
        {
            var report = new Report { unity = Application.unityVersion };
            try
            {
                var dir = Arg("-jdDir") ?? throw new Exception("-jdDir <profile directory> is required");
                report.dir = dir;
                if (Arg("-jdUrp") != null) UseUrp();
                var side = JsonUtility.FromJson<Sidecar>(File.ReadAllText(Path.Combine(dir, "heightmap.r16.jd-height.json")));
                int w = side.size_px[0], h = side.size_px[1];
                report.source_px = w;
                var extentArg = Arg("-jdExtent");
                float ex, ez;
                if (extentArg != null) { var p = extentArg.Split(','); ex = float.Parse(p[0]); ez = float.Parse(p.Length > 1 ? p[1] : p[0]); }
                else if (side.spacing_m != null && side.spacing_m.Length == 2) { ex = (float)(side.spacing_m[0] * w); ez = (float)(side.spacing_m[1] * h); }
                else throw new Exception("no extent: pass -jdExtent x,z or export with a sidecar that carries spacing_m");

                // Heightmap: 16-bit little-endian RAW, row 0 = south (the Unity profile writes no flip).
                var raw = File.ReadAllBytes(Path.Combine(dir, "heightmap.r16"));
                if (raw.Length != w * h * 2) throw new Exception($"heightmap.r16 is {raw.Length} bytes, expected {w * h * 2}");
                var res = 33; while (res < Math.Max(w, h)) res = (res - 1) * 2 + 1; // nearest 2ⁿ+1 above
                if (res != w || w != h) report.warnings.Add($"source {w}×{h} is not a 2ⁿ+1 square: TerrainData resolution {res}, the extra row/column is left at the edge value");
                var data = new TerrainData { heightmapResolution = res };
                float range = side.range_m[1] - side.range_m[0];
                data.size = new Vector3(ex, range, ez);
                var heights = new float[res, res];
                for (var y = 0; y < res; y++)
                    for (var x = 0; x < res; x++)
                    {
                        int sx = Math.Min(x, w - 1), sy = Math.Min(y, h - 1);
                        int row = side.flip_y ? (h - 1 - sy) : sy;
                        var o = (row * w + sx) * 2;
                        heights[y, x] = (raw[o] | (raw[o + 1] << 8)) / 65535f;
                    }
                data.SetHeights(0, 0, heights);

                // Weightmaps → terrain layers (solid-colour textures tinted from materials.json when present).
                var layerFiles = new List<string>();
                var colours = new Dictionary<string, Color>();
                var details = new Dictionary<string, MaterialLayer>();
                var matPath = Path.Combine(dir, "materials.json");
                if (File.Exists(matPath))
                    foreach (var m in JsonUtility.FromJson<Materials>(File.ReadAllText(matPath)).layers)
                        if (m.blend == "multiply") report.warnings.Add($"multiply layer {m.name} (tint / wetness) not applied: Unity's terrain shaders have no multiply layer (multiply_{m.name}.png is exported for a custom shader)");
                        else if (!string.IsNullOrEmpty(m.weightmap)) { colours[m.weightmap] = new Color(m.albedo_srgb[0], m.albedo_srgb[1], m.albedo_srgb[2]); if (!string.IsNullOrEmpty(m.detail_albedo)) details[m.weightmap] = m; }
                foreach (var f in Directory.GetFiles(dir, "weight_*.png")) layerFiles.Add(Path.GetFileName(f));
                layerFiles.Sort();
                if (!AssetDatabase.IsValidFolder("Assets/JengaDunia")) AssetDatabase.CreateFolder("Assets", "JengaDunia");
                var layers = new List<TerrainLayer>();
                var weights = new List<Texture2D>();
                var layerDetail = new List<string>(); var layerTile = new List<float>();
                foreach (var f in layerFiles)
                {
                    var tex = new Texture2D(2, 2);
                    if (!ImageConversion.LoadImage(tex, File.ReadAllBytes(Path.Combine(dir, f)))) throw new Exception($"cannot decode {f}");
                    if (tex.width != w || tex.height != h) report.warnings.Add($"{f} is {tex.width}×{tex.height}, heightmap is {w}×{h}");
                    weights.Add(tex);
                    TerrainLayer layer;
                    if (details.TryGetValue(f, out var d))
                    {
                        // Detail tiles: the colour tile as the diffuse, the tangent-space tile as the normal (linear), repeated every tile_m metres.
                        var albedo = new Texture2D(2, 2);
                        if (!ImageConversion.LoadImage(albedo, File.ReadAllBytes(Path.Combine(dir, d.detail_albedo)))) throw new Exception($"cannot decode {d.detail_albedo}");
                        albedo.wrapMode = TextureWrapMode.Repeat;
                        var normal = new Texture2D(2, 2, TextureFormat.RGBA32, true, true);
                        if (!ImageConversion.LoadImage(normal, File.ReadAllBytes(Path.Combine(dir, d.detail_normal)))) throw new Exception($"cannot decode {d.detail_normal}");
                        normal.wrapMode = TextureWrapMode.Repeat;
                        AssetDatabase.CreateAsset(albedo, $"Assets/JengaDunia/{f}.detail-albedo.asset");
                        AssetDatabase.CreateAsset(normal, $"Assets/JengaDunia/{f}.detail-normal.asset");
                        layer = new TerrainLayer { diffuseTexture = albedo, normalMapTexture = normal, normalScale = 1f, tileSize = new Vector2(d.tile_m, d.tile_m), name = f };
                        // The mask map (linear): R metallic, G AO, B height, A smoothness — URP/HDRP Terrain Lit reads it.
                        if (!string.IsNullOrEmpty(d.detail_mask) && File.Exists(Path.Combine(dir, d.detail_mask)))
                        {
                            var mask = new Texture2D(2, 2, TextureFormat.RGBA32, true, true);
                            if (!ImageConversion.LoadImage(mask, File.ReadAllBytes(Path.Combine(dir, d.detail_mask)))) throw new Exception($"cannot decode {d.detail_mask}");
                            mask.wrapMode = TextureWrapMode.Repeat;
                            AssetDatabase.CreateAsset(mask, $"Assets/JengaDunia/{f}.detail-mask.asset");
                            layer.maskMapTexture = mask;
                            report.mask_maps++;
                        }
                        layerDetail.Add(d.detail_albedo); layerTile.Add(d.tile_m);
                    }
                    else
                    {
                        var diffuse = new Texture2D(2, 2);
                        var c = colours.TryGetValue(f, out var cc) ? cc : Color.gray;
                        diffuse.SetPixels(new[] { c, c, c, c }); diffuse.Apply();
                        AssetDatabase.CreateAsset(diffuse, $"Assets/JengaDunia/{f}.diffuse.asset");
                        layer = new TerrainLayer { diffuseTexture = diffuse, tileSize = new Vector2(ex, ez), name = f };
                        layerDetail.Add(""); layerTile.Add(ex);
                    }
                    AssetDatabase.CreateAsset(layer, $"Assets/JengaDunia/{f}.terrainlayer");
                    layers.Add(layer);
                }
                report.layer_detail = layerDetail.ToArray(); report.layer_tile_m = layerTile.ToArray();
                if (layers.Count > 0)
                {
                    data.terrainLayers = layers.ToArray();
                    data.alphamapResolution = res - 1;
                    var n = layers.Count;
                    var alpha = new float[res - 1, res - 1, n];
                    // Registration check: the mean terrain height (0..1) under each layer's > 0.5 cells vs the whole —
                    // a snow layer that lands on the low ground means the rows are flipped.
                    var layerSum = new double[n]; var layerCount = new int[n]; double allSum = 0;
                    for (var y = 0; y < res - 1; y++)
                        for (var x = 0; x < res - 1; x++)
                        {
                            int sx = Math.Min(x, w - 1), sy = Math.Min(y, h - 1);
                            float sum = 0;
                            for (var k = 0; k < n; k++) { var v = weights[k].GetPixel(sx, sy).r; alpha[y, x, k] = v; sum += v; } // PNG row 0 = north; LoadImage puts it at texture y = h-1, so y = 0 is already south
                            if (sum > 0) for (var k = 0; k < n; k++) alpha[y, x, k] /= sum; else alpha[y, x, 0] = 1;
                            allSum += heights[y, x];
                            for (var k = 0; k < n; k++) if (alpha[y, x, k] > 0.5f) { layerSum[k] += heights[y, x]; layerCount[k]++; }
                        }
                    data.SetAlphamaps(0, 0, alpha);
                    report.mean_height = (float)(allSum / ((res - 1) * (res - 1)));
                    report.layer_mean_height = new float[n];
                    for (var k = 0; k < n; k++) report.layer_mean_height[k] = layerCount[k] > 0 ? (float)(layerSum[k] / layerCount[k]) : -1f;
                }
                report.alphamap_layers = layers.Count;
                // Holes: holes.png (255 = hole, PNG row 0 = north, LoadImage bottom-up like the weightmaps);
                // SetHoles takes true = terrain present, one cell per quad.
                var holesPath = Path.Combine(dir, "holes.png");
                if (File.Exists(holesPath))
                {
                    var tex = new Texture2D(2, 2);
                    if (!ImageConversion.LoadImage(tex, File.ReadAllBytes(holesPath))) throw new Exception("cannot decode holes.png");
                    // holesResolution is read-only: it follows heightmapResolution − 1, which SetHoles expects.
                    var keep = new bool[res - 1, res - 1];
                    var holed = 0;
                    for (var y = 0; y < res - 1; y++)
                        for (var x = 0; x < res - 1; x++)
                        {
                            int sx = Math.Min(x, w - 1), sy = Math.Min(y, h - 1);
                            var hole = tex.GetPixel(sx, sy).r >= 0.5f;
                            keep[y, x] = !hole;
                            if (hole) holed++;
                        }
                    data.SetHoles(0, 0, keep);
                    report.holes = holed;
                }
                report.layers = layerFiles.ToArray();

                // Trees: one primitive prototype, instances from trees_unity.json (normalised nx/nz, height sampled from the terrain).
                var treePath = Path.Combine(dir, "trees_unity.json");
                if (File.Exists(treePath))
                {
                    var trees = JsonUtility.FromJson<Trees>(File.ReadAllText(treePath));
                    // The scatter's sidecar: the user's model (its *_LOD<n> meshes become a LODGroup on
                    // import) and the draw distance; without one, a capsule stands in.
                    var sidePath = treePath + ".jd-scatter.json";
                    var scatterSide = File.Exists(sidePath) ? JsonUtility.FromJson<TreeSide>(File.ReadAllText(sidePath)) : null;
                    GameObject prefab;
                    if (scatterSide != null && !string.IsNullOrEmpty(scatterSide.model))
                    {
                        var asset = $"Assets/JengaDunia/{scatterSide.model}";
                        File.Copy(Path.Combine(dir, scatterSide.model), asset, true);
                        AssetDatabase.ImportAsset(asset, ImportAssetOptions.ForceUpdate);
                        prefab = AssetDatabase.LoadAssetAtPath<GameObject>(asset);
                        if (prefab == null) throw new Exception($"cannot import {scatterSide.model}");
                        var lodGroup = prefab.GetComponent<LODGroup>();
                        report.tree_lods = lodGroup != null ? lodGroup.lodCount : 1;
                        report.tree_model = scatterSide.model;
                        if (scatterSide.lods > 1 && report.tree_lods != scatterSide.lods)
                            report.warnings.Add($"{scatterSide.model}: {scatterSide.lods} LODs exported, Unity's LODGroup has {report.tree_lods}");
                    }
                    else
                    {
                        var proto = GameObject.CreatePrimitive(PrimitiveType.Capsule);
                        prefab = PrefabUtility.SaveAsPrefabAsset(proto, "Assets/JengaDunia/tree.prefab");
                        UnityEngine.Object.DestroyImmediate(proto);
                    }
                    // Shadows off (grass, pebbles): a prefab of the model with its renderers set not to cast.
                    if (scatterSide != null && !scatterSide.cast_shadows)
                    {
                        var copy = (GameObject)PrefabUtility.InstantiatePrefab(prefab);
                        foreach (var rend in copy.GetComponentsInChildren<Renderer>())
                            rend.shadowCastingMode = UnityEngine.Rendering.ShadowCastingMode.Off;
                        prefab = PrefabUtility.SaveAsPrefabAsset(copy, "Assets/JengaDunia/tree.noshadow.prefab");
                        UnityEngine.Object.DestroyImmediate(copy);
                    }
                    report.tree_casts_shadows = prefab.GetComponentsInChildren<Renderer>().Any(rend => rend.shadowCastingMode != UnityEngine.Rendering.ShadowCastingMode.Off);
                    if (trees.instances.Any(t => t.up != null && t.up.Length == 3 && t.up[1] < 0.9999985f))
                        report.warnings.Add("trees_unity.json tilts instances (align): Unity's terrain trees stand upright, so the tilt is not applied");
                    data.treePrototypes = new[] { new TreePrototype { prefab = prefab } };
                    var inst = new List<TreeInstance>();
                    foreach (var t in trees.instances)
                        inst.Add(new TreeInstance { prototypeIndex = 0, position = new Vector3(t.nx, data.GetInterpolatedHeight(t.nx, t.nz) / range, t.nz), widthScale = t.scale, heightScale = t.scale, rotation = t.yaw_deg * Mathf.Deg2Rad, color = Color.white, lightmapColor = Color.white });
                    data.SetTreeInstances(inst.ToArray(), true);
                    report.trees = inst.Count;
                }

                AssetDatabase.CreateAsset(data, "Assets/JengaDunia/Terrain.asset");
                var go = Terrain.CreateTerrainGameObject(data);
                var treeSide = Path.Combine(dir, "trees_unity.json.jd-scatter.json");
                if (File.Exists(treeSide))
                {
                    var cull = JsonUtility.FromJson<TreeSide>(File.ReadAllText(treeSide)).cull_m;
                    if (cull > 0) go.GetComponent<Terrain>().treeDistance = cull;
                }
                report.tree_distance = go.GetComponent<Terrain>().treeDistance;
                go.transform.position = new Vector3(0, side.range_m[0], 0);
                // After the terrain stands at its height: the volumes and probes are absolute.
                Navigation(dir, go, side.range_m[0], report);
                var scene = UnityEditor.SceneManagement.EditorSceneManager.GetActiveScene();
                UnityEditor.SceneManagement.EditorSceneManager.SaveScene(scene, "Assets/JengaDunia/Terrain.unity");
                AssetDatabase.SaveAssets();
                var terrain = go.GetComponent<Terrain>();
                var mat = TerrainMaterial(data.terrainLayers.Length, report.mask_maps > 0, report);
                if (mat != null) { terrain.materialTemplate = mat; UnityEditor.SceneManagement.EditorSceneManager.SaveScene(scene, "Assets/JengaDunia/Terrain.unity"); }
                float mn = float.MaxValue, mx = float.MinValue;
                for (var y = 0; y < res; y += Math.Max(1, res / 64))
                    for (var x = 0; x < res; x += Math.Max(1, res / 64))
                    { var v = terrain.SampleHeight(new Vector3(x * ex / (res - 1), 0, y * ez / (res - 1))) + side.range_m[0]; mn = Math.Min(mn, v); mx = Math.Max(mx, v); }
                // Caves: cave_<n>.fbx are in the terrain export's frame (x east, y up, z south, centred on
                // the world). Turned 180° about Y and moved to the terrain's centre they land in the
                // terrain's own frame (x east, z north from its corner). Mesh colliders let a player walk in.
                var caveRoots = new List<GameObject>();
                var caveFiles = Directory.GetFiles(dir, "cave_*.fbx");
                Array.Sort(caveFiles);
                foreach (var f in caveFiles)
                {
                    var dst = "Assets/JengaDunia/" + Path.GetFileName(f);
                    File.Copy(f, dst, true);
                    AssetDatabase.ImportAsset(dst, ImportAssetOptions.ForceSynchronousImport | ImportAssetOptions.ForceUpdate);
                    if (AssetImporter.GetAtPath(dst) is ModelImporter mi) { mi.addCollider = true; mi.SaveAndReimport(); }
                    var prefab = AssetDatabase.LoadAssetAtPath<GameObject>(dst) ?? throw new Exception("Unity made no model from " + dst);
                    var inst = (GameObject)PrefabUtility.InstantiatePrefab(prefab);
                    inst.transform.SetPositionAndRotation(new Vector3(ex / 2, 0, ez / 2), Quaternion.Euler(0, 180, 0));
                    caveRoots.Add(inst);
                    foreach (var mf in inst.GetComponentsInChildren<MeshFilter>()) report.cave_triangles += mf.sharedMesh.triangles.Length / 3;
                }
                report.caves = caveRoots.Count;
                // Placement check: every entrance listed in caves.json (u east, v north, z height) lies
                // within a few metres of the placed cave mesh in world space.
                var cavesJson = Path.Combine(dir, "caves.json");
                if (caveRoots.Count > 0 && File.Exists(cavesJson))
                {
                    var list = JsonUtility.FromJson<CaveList>(File.ReadAllText(cavesJson));
                    var verts = new List<Vector3>();
                    foreach (var r in caveRoots)
                        foreach (var mf in r.GetComponentsInChildren<MeshFilter>())
                            foreach (var v in mf.sharedMesh.vertices) verts.Add(mf.transform.TransformPoint(v));
                    float worst = 0;
                    foreach (var e in list.entrances)
                    {
                        var p = new Vector3(e.u, e.z, e.v);
                        var best = float.MaxValue;
                        foreach (var v in verts) best = Math.Min(best, (v - p).sqrMagnitude);
                        worst = Math.Max(worst, Mathf.Sqrt(best));
                    }
                    report.cave_entrance_max_dist_m = worst;
                    if (worst > 12) throw new Exception($"a cave entrance is {worst:F1} m from the placed cave mesh: the placement is wrong");
                }
                // Water: water.fbx (the water surfaces and the waterfalls' sheets) is in the same frame as
                // the caves and placed the same way, without a collider. Check: the probe point in
                // water.json (the deepest water's surface, u east, v north, z height) is on the mesh.
                var waterFbx = Path.Combine(dir, "water.fbx");
                GameObject water = null;
                if (File.Exists(waterFbx))
                {
                    var dst = "Assets/JengaDunia/water.fbx";
                    File.Copy(waterFbx, dst, true);
                    AssetDatabase.ImportAsset(dst, ImportAssetOptions.ForceSynchronousImport | ImportAssetOptions.ForceUpdate);
                    var prefab = AssetDatabase.LoadAssetAtPath<GameObject>(dst) ?? throw new Exception("Unity made no model from " + dst);
                    water = (GameObject)PrefabUtility.InstantiatePrefab(prefab);
                    water.transform.SetPositionAndRotation(new Vector3(ex / 2, 0, ez / 2), Quaternion.Euler(0, 180, 0));
                    foreach (var mf in water.GetComponentsInChildren<MeshFilter>()) report.water_triangles += mf.sharedMesh.triangles.Length / 3;
                    var doc = JsonUtility.FromJson<WaterDoc>(File.ReadAllText(Path.Combine(dir, "water.json")));
                    if (doc.probe != null && doc.probe.Length == 3)
                    {
                        var p = new Vector3(doc.probe[0], doc.probe[2], doc.probe[1]);
                        var best = float.MaxValue;
                        foreach (var mf in water.GetComponentsInChildren<MeshFilter>())
                            foreach (var v in mf.sharedMesh.vertices) best = Math.Min(best, (mf.transform.TransformPoint(v) - p).sqrMagnitude);
                        report.water_probe_dist_m = Mathf.Sqrt(best);
                        if (report.water_probe_dist_m > 0.5f) throw new Exception($"the water's probe point is {report.water_probe_dist_m:F2} m from the placed water mesh: the placement is wrong");
                    }
                    // The flow map: linear data (direction and speed, not colour), uncompressed so the
                    // 0.5 midpoint survives, clamped at the water's edges.
                    var flowSrc = Path.Combine(dir, "water_flow.png");
                    if (File.Exists(flowSrc))
                    {
                        const string flowDst = "Assets/JengaDunia/water_flow.png";
                        File.Copy(flowSrc, flowDst, true);
                        AssetDatabase.ImportAsset(flowDst, ImportAssetOptions.ForceSynchronousImport);
                        var ti = (TextureImporter)AssetImporter.GetAtPath(flowDst);
                        ti.sRGBTexture = false;
                        ti.textureCompression = TextureImporterCompression.Uncompressed;
                        ti.wrapMode = TextureWrapMode.Clamp;
                        ti.isReadable = true;
                        ti.SaveAndReimport();
                        var flowTex = AssetDatabase.LoadAssetAtPath<Texture2D>(flowDst) ?? throw new Exception("no texture from water_flow.png");
                        report.water_flow_px = new[] { flowTex.width, flowTex.height };
                        // Orientation: at the water vertex nearest the deepest point, the map must say
                        // water (A) and near full depth (B), read through the mesh's own UVs.
                        if (doc.probe != null && doc.probe.Length == 3)
                        {
                            var p = new Vector3(doc.probe[0], doc.probe[2], doc.probe[1]);
                            var (bestD, bestUv) = (float.MaxValue, Vector2.zero);
                            foreach (var mf in water.GetComponentsInChildren<MeshFilter>())
                            {
                                var verts = mf.sharedMesh.vertices; var uvs = mf.sharedMesh.uv;
                                for (var k = 0; k < verts.Length && k < uvs.Length; k++)
                                {
                                    var d = (mf.transform.TransformPoint(verts[k]) - p).sqrMagnitude;
                                    if (d < bestD) (bestD, bestUv) = (d, uvs[k]);
                                }
                            }
                            // The texel the vertex stands on (UVs run corner to corner: u · (w − 1)).
                            var c = flowTex.GetPixel(Mathf.RoundToInt(bestUv.x * (flowTex.width - 1)), Mathf.RoundToInt(bestUv.y * (flowTex.height - 1)));
                            report.water_flow_at_probe = new[] { c.r, c.g, c.b, c.a };
                            if (c.a < 0.5f || c.b < 0.5f) throw new Exception($"water_flow.png read through the water mesh's UVs says dry/shallow at the deepest water (A {c.a:F2}, B {c.b:F2}): the map is flipped");
                        }
                    }
                }
                // roads.fbx and cliffs.fbx: placed as the water (the terrain frame); each sidecar's
                // probe (u east, v north, z) must lie on the placed mesh. Roads also check the ground:
                // the probe stands lift_m above the terrain the engine built (same sample grid).
                // Cliffs get mesh colliders and must hide the terrain: no vertex below it.
                var overlays = 0;
                foreach (var stem in new[] { "roads", "cliffs" })
                {
                    var fbx = Path.Combine(dir, stem + ".fbx");
                    if (!File.Exists(fbx)) continue;
                    var dst = "Assets/JengaDunia/" + stem + ".fbx";
                    File.Copy(fbx, dst, true);
                    AssetDatabase.ImportAsset(dst, ImportAssetOptions.ForceSynchronousImport | ImportAssetOptions.ForceUpdate);
                    var prefab = AssetDatabase.LoadAssetAtPath<GameObject>(dst) ?? throw new Exception("Unity made no model from " + dst);
                    var placed = (GameObject)PrefabUtility.InstantiatePrefab(prefab);
                    placed.transform.SetPositionAndRotation(new Vector3(ex / 2, 0, ez / 2), Quaternion.Euler(0, 180, 0));
                    overlays++;
                    var tris = 0; var under = 0;
                    foreach (var mf in placed.GetComponentsInChildren<MeshFilter>())
                    {
                        tris += mf.sharedMesh.triangles.Length / 3;
                        if (stem != "cliffs") continue;
                        mf.gameObject.AddComponent<MeshCollider>().sharedMesh = mf.sharedMesh;
                        foreach (var v in mf.sharedMesh.vertices)
                        {
                            var wp = mf.transform.TransformPoint(v);
                            if (wp.y < terrain.SampleHeight(wp) + side.range_m[0] - 0.05f) under++;
                        }
                    }
                    var doc = JsonUtility.FromJson<OverlayDoc>(File.ReadAllText(Path.Combine(dir, stem + ".json")));
                    var p = new Vector3(doc.probe[0], doc.probe[2], doc.probe[1]);
                    var best = float.MaxValue;
                    foreach (var mf in placed.GetComponentsInChildren<MeshFilter>())
                        foreach (var v in mf.sharedMesh.vertices) best = Math.Min(best, (mf.transform.TransformPoint(v) - p).sqrMagnitude);
                    var dist = Mathf.Sqrt(best);
                    if (dist > 0.5f) throw new Exception($"{stem}: the probe point is {dist:F2} m from the placed mesh: the placement is wrong");
                    if (stem == "roads")
                    {
                        report.road_triangles = tris; report.road_probe_dist_m = dist;
                        report.road_ground_gap_m = p.y - doc.lift_m - (terrain.SampleHeight(p) + side.range_m[0]);
                        if (report.road_ground_gap_m < -0.02f || report.road_ground_gap_m > 0.3f) throw new Exception($"roads: the probe is {report.road_ground_gap_m:F3} m off the terrain under it: the ribbon samples another grid");
                    }
                    else
                    {
                        report.cliff_triangles = tris; report.cliff_probe_dist_m = dist; report.cliff_vertices_under_terrain = under;
                        if (under > 0) throw new Exception($"cliffs: {under} vertices lie under the terrain, which would show through");
                    }
                }
                // Region meshes (terrain.export_mesh {region_m} → <file>.jd-region.json): placed as the
                // caves when written in the world's frame; a centred one at its centre — rotation
                // Y = 180°, position (extent_x / 2 + x, 0, extent_y / 2 − z) with the world's extent.
                // Each region's corner samples (the sidecar's probes) must be vertices where they are.
                foreach (var regionSide in Directory.GetFiles(dir, "*.fbx.jd-region.json"))
                {
                    RegionDoc rd = null;
                    try { rd = JsonUtility.FromJson<RegionDoc>(File.ReadAllText(regionSide)); } catch (ArgumentException) { }
                    if (rd == null || rd.world_extent_m?.Length != 2 || rd.region_centre_m?.Length != 2)
                    { report.warnings.Add($"{Path.GetFileName(regionSide)} is not a region sidecar this script reads: skipped"); continue; }
                    var src = Path.Combine(dir, Path.GetFileName(rd.file ?? ""));
                    // A user folder may hold a stale sidecar: skipped with a warning, the import goes on.
                    if (!File.Exists(src)) { report.warnings.Add($"{Path.GetFileName(regionSide)} names {rd.file}, which is not in the folder: skipped"); continue; }
                    // A region of another world (another extent) would sit off this Terrain.
                    if (Math.Abs(rd.world_extent_m[0] - ex) > 0.01f || Math.Abs(rd.world_extent_m[1] - ez) > 0.01f)
                    { report.warnings.Add($"region {rd.file} is from a {rd.world_extent_m[0]} × {rd.world_extent_m[1]} m world; this Terrain is {ex} × {ez} m: skipped"); continue; }
                    var dst = "Assets/JengaDunia/region_" + Path.GetFileName(src);
                    File.Copy(src, dst, true);
                    AssetDatabase.ImportAsset(dst, ImportAssetOptions.ForceSynchronousImport | ImportAssetOptions.ForceUpdate);
                    var prefab = AssetDatabase.LoadAssetAtPath<GameObject>(dst) ?? throw new Exception("Unity made no model from " + dst);
                    var placed = (GameObject)PrefabUtility.InstantiatePrefab(prefab);
                    float wx = rd.world_extent_m[0], wz = rd.world_extent_m[1];
                    var at = rd.centred ? new Vector3(wx / 2 + rd.region_centre_m[0], 0, wz / 2 - rd.region_centre_m[1]) : new Vector3(wx / 2, 0, wz / 2);
                    placed.transform.SetPositionAndRotation(at, Quaternion.Euler(0, 180, 0));
                    overlays++;
                    if (placed.GetComponentsInChildren<MeshFilter>().Length == 0) throw new Exception($"region {rd.file}: Unity made no mesh from it");
                    var worst = 0f; var checkedProbes = 0;
                    foreach (var pr in new[] { rd.probe_sw, rd.probe_ne })
                    {
                        if (pr == null || pr.Length != 3) continue; // on a hole, or decimated
                        checkedProbes++;
                        var probe = new Vector3(pr[0], pr[2], pr[1]);
                        var near = float.MaxValue;
                        foreach (var mf in placed.GetComponentsInChildren<MeshFilter>())
                            foreach (var v in mf.sharedMesh.vertices) near = Math.Min(near, (mf.transform.TransformPoint(v) - probe).sqrMagnitude);
                        worst = Math.Max(worst, Mathf.Sqrt(near));
                    }
                    report.region_meshes++;
                    report.region_probes_checked += checkedProbes;
                    if (checkedProbes == 0) report.warnings.Add($"region {rd.file}: no probe to check (decimated, or its corners on holes): placed, not measured");
                    if (rd.centred) report.region_centred_meshes++;
                    report.region_probe_max_dist_m = Math.Max(report.region_probe_max_dist_m, worst);
                    if (worst > 0.01f) throw new Exception($"region {rd.file}: a corner sample is {worst:F3} m from the placed mesh: the placement is wrong");
                }
                // effects.json → the JD Effects object (JengaDuniaEffectsImport.cs), checked as it lands.
                if (File.Exists(Path.Combine(dir, "effects.json")))
                {
                    JengaDuniaEffects Effects() => EffectsImport.Build(dir, new[] { terrain }, water != null ? water.GetComponentsInChildren<Renderer>() : new Renderer[0]);
                    var fx = Effects();
                    if (Arg("-jdShot") != null)
                    {
                        // The check imports over a storm: its fog must go with it.
                        fx.dust.storm = 1; fx.Apply(); fx = Effects();
                        if (RenderSettings.fog != fx.Haze + fx.Storm > 0) throw new Exception("the last import's fog stayed on");
                    }
                    report.effects = EffectsImport.Check(fx, dir, Arg("-jdShot"));
                    UnityEditor.SceneManagement.EditorSceneManager.SaveScene(scene, "Assets/JengaDunia/Terrain.unity");
                }
                if (caveRoots.Count > 0 || water != null || overlays > 0) UnityEditor.SceneManagement.EditorSceneManager.SaveScene(scene, "Assets/JengaDunia/Terrain.unity");
                report.terrain_size = new[] { data.size.x, data.size.y, data.size.z };
                report.sampled_height_min_max = new[] { mn, mx };
                report.heightmap_resolution = data.heightmapResolution;
                report.ok = true;
            }
            catch (Exception e)
            {
                report.ok = false;
                report.warnings.Add("ERROR: " + e.Message);
                Debug.LogError(e);
            }
            var json = JsonUtility.ToJson(report, true);
            Debug.Log("JD_UNITY_IMPORT " + json);
            if (report.dir != null) File.WriteAllText(Path.Combine(report.dir, "jd-unity-import.json"), json);
            EditorApplication.Exit(report.ok ? 0 : 1);
        }
    }
}

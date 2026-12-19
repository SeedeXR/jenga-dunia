// SPDX-License-Identifier: MIT
// Part of the Mimea plugin (plugins/mimea): its Unity add-on.
// Jenga Dunia ↔ Mimea in Unity: place a world's Mimea vegetation (`terrain.mimea` → a mimea-instances
// file, its weather and the plants' assets, all under Assets/) on the Jenga Dunia terrain, through Mimea's
// own importer (`MimeaMeadow.Import`) so its wind and water motion runs.
//
// The plants are in the world-centred export frame (+x east, +z south, +y up, metres). Mimea's importer
// maps it as Unity's glTF/FBX import does (x → −X), so — like the caves and the water — the meadow goes to
// the terrain's corner + (extent_x / 2, 0, extent_z / 2), turned 180° about Y, at y 0 (heights are
// absolute). The world wind turns with it: MimeaWeather's directions (world, +X toward +Z) are set from
// the weather file in this frame.
// Mimea is found by reflection, so this compiles whether or not Mimea's scripts are in the project.
using System;
using System.IO;
using System.Linq;
using System.Reflection;
using UnityEngine;
using UnityEditor;

namespace JengaDunia
{
    public static class Mimea
    {
        [Serializable] class Meta { public string name; public float[] world_extent_m; public string[] variants; public string[] columns; }
        [Serializable] class WeatherFile { public WindPart wind = new WindPart(); public SeaPart sea; }
        [Serializable] class WindPart { public float toward_deg; }
        [Serializable] class SeaPart { public float current_toward_deg = float.NaN; }

        static Type Find(string name) =>
            AppDomain.CurrentDomain.GetAssemblies().Select(a => a.GetType(name)).FirstOrDefault(t => t != null)
            ?? throw new Exception($"Mimea's {name} not found: copy Mimea's integrations/unity Editor, Runtime and Shaders folders into Assets/");

        /// Place the plants of `assetPath` (project-relative, e.g. Assets/World/plants.json) on a terrain whose
        /// south-west corner is at `corner` (x, z; the terrain's own position). Returns the meadow's root.
        public static GameObject Place(string assetPath, Vector2 corner)
        {
            var meta = JsonUtility.FromJson<Meta>(File.ReadAllText(assetPath));
            if (meta.world_extent_m == null || meta.world_extent_m.Length != 2)
                throw new Exception($"{assetPath} has no world_extent_m: re-plant with a jd that writes it");
            var root = (GameObject)Find("MimeaMeadow").GetMethod("Import", BindingFlags.Public | BindingFlags.Static).Invoke(null, new object[] { assetPath });
            root.transform.SetPositionAndRotation(
                new Vector3(corner.x + meta.world_extent_m[0] / 2, 0, corner.y + meta.world_extent_m[1] / 2), Quaternion.Euler(0, 180, 0));
            // The wind and current in Jenga Dunia's frame (+X east, +Z north), from the weather file itself
            // every time (never turning what is there: a second planting would turn it back): a
            // direction from +x toward +z in the file is −θ in this world, as Unity reads it.
            var folder = Path.GetDirectoryName(assetPath);
            var wfile = new[] { Path.Combine(folder, meta.name + "_weather.json"), Path.Combine(folder, "weather.json") }.FirstOrDefault(File.Exists);
            var weatherType = Find("MimeaWeather");
            var weather = UnityEngine.Object.FindFirstObjectByType(weatherType);
            if (weather != null && wfile != null)
            {
                var w = JsonUtility.FromJson<WeatherFile>(File.ReadAllText(wfile));
                weatherType.GetField("directionDeg").SetValue(weather, Mathf.Repeat(-w.wind.toward_deg, 360f));
                if (w.sea != null && !float.IsNaN(w.sea.current_toward_deg))
                    weatherType.GetField("currentDirectionDeg").SetValue(weather, Mathf.Repeat(-w.sea.current_toward_deg, 360f));
            }
            return root;
        }

        [Serializable]
        class Report
        {
            public bool ok; public string unity; public string file; public int plants, placed; public string path;
            public double seconds, worst_position_m, max_float_m, max_sink_m; public int on_terrain; public float wind_direction_deg = float.NaN, wind_direction_after_second_place = float.NaN;
            public long peak_memory_mb; public string error;
        }

        static string Arg(string name)
        {
            var a = Environment.GetCommandLineArgs();
            var i = Array.IndexOf(a, name);
            return i >= 0 && i + 1 < a.Length ? a[i + 1] : null;
        }

        /// -executeMethod JengaDunia.Mimea.Check -jdMimea Assets/…/plants.json [-jdScene Assets/JengaDunia/Terrain.unity]:
        /// place the plants (on the scene's terrain when given) and compare every plant with its row; with a
        /// terrain, every plant's foot against the terrain's surface under it.
        public static void Check()
        {
            var report = new Report { unity = Application.unityVersion };
            try
            {
                var path = Arg("-jdMimea") ?? throw new Exception("-jdMimea <Assets/…/plants.json> is required");
                report.file = path;
                var scene = Arg("-jdScene");
                if (scene != null) UnityEditor.SceneManagement.EditorSceneManager.OpenScene(scene);
                var terrain = scene != null ? UnityEngine.Object.FindFirstObjectByType<Terrain>() : null;
                var corner = terrain ? new Vector2(terrain.transform.position.x, terrain.transform.position.z) : Vector2.zero;
                if (Arg("-jdGameObjects") != null)  // Mimea's per-plant GameObject path, whatever the count
                    Find("MimeaMeadow").GetField("GameObjectLimit").SetValue(null, int.MaxValue);
                var clock = System.Diagnostics.Stopwatch.StartNew();
                var root = Place(path, corner);
                report.seconds = clock.Elapsed.TotalSeconds;
                var meta = JsonUtility.FromJson<Meta>(File.ReadAllText(path));
                var rows = MiniRows(File.ReadAllText(path), meta.columns);
                report.plants = rows.Length;
                float ex = meta.world_extent_m[0], ez = meta.world_extent_m[1];
                // Where each plant stands in the world, as the importer built it.
                Vector3[] feet;
                var renderer = root.GetComponent(Find("MimeaMeadowRenderer"));
                if (renderer != null)
                {
                    report.path = "instanced";
                    var ms = (Matrix4x4[])renderer.GetType().GetField("matrices").GetValue(renderer);
                    feet = ms.Select(m => (Vector3)(root.transform.localToWorldMatrix * m).GetColumn(3)).ToArray();
                }
                else
                {
                    report.path = "gameobjects";
                    feet = Enumerable.Range(0, root.transform.childCount).Select(i => root.transform.GetChild(i).position).ToArray();
                }
                report.placed = feet.Length;
                // Rows in order: u = x + ex/2 east, v = ez/2 − z north, y absolute.
                double worst = 0;
                for (int i = 0; i < Math.Min(feet.Length, rows.Length); i++)
                {
                    var want = new Vector3(ex / 2 + rows[i][1] + corner.x, rows[i][2], ez / 2 - rows[i][3] + corner.y);
                    worst = Math.Max(worst, (feet[i] - want).magnitude);
                }
                report.worst_position_m = worst;
                if (terrain)
                {
                    double up = 0, down = 0;
                    foreach (var f in feet)
                    {
                        var ground = terrain.SampleHeight(f) + terrain.transform.position.y;
                        up = Math.Max(up, f.y - ground);
                        down = Math.Max(down, ground - f.y);
                        report.on_terrain++;
                    }
                    report.max_float_m = up; report.max_sink_m = down;
                }
                var weather = UnityEngine.Object.FindFirstObjectByType(Find("MimeaWeather"));
                if (weather != null) report.wind_direction_deg = (float)weather.GetType().GetField("directionDeg").GetValue(weather);
                // A second planting in the same scene leaves the wind where it is.
                UnityEngine.Object.DestroyImmediate(Place(path, corner));
                if (weather != null) report.wind_direction_after_second_place = (float)weather.GetType().GetField("directionDeg").GetValue(weather);
                report.peak_memory_mb = UnityEngine.Profiling.Profiler.GetTotalReservedMemoryLong() / (1024 * 1024);
                report.ok = report.placed == report.plants && worst < 0.002 && (!terrain || report.max_float_m < 0.01)
                    && (weather == null || report.wind_direction_deg == report.wind_direction_after_second_place);
            }
            catch (Exception e) { report.error = (e.InnerException ?? e).ToString(); }
            var json = JsonUtility.ToJson(report, true);
            Debug.Log("JD_UNITY_MIMEA " + json);
            if (report.file != null) File.WriteAllText(report.file + ".jd-unity-mimea.json", json);
            EditorApplication.Exit(report.ok ? 0 : 1);
        }

        /// The instance rows as floats (JsonUtility cannot read nested arrays): variant, x, y, z, …
        static float[][] MiniRows(string text, string[] columns)
        {
            int at = text.IndexOf("\"instances\"", StringComparison.Ordinal);
            int open = text.IndexOf('[', at) + 1, close = text.LastIndexOf(']');
            return text.Substring(open, close - open).Split(new[] { ']' }, StringSplitOptions.RemoveEmptyEntries)
                .Select(r => r.Trim().TrimStart(',').Trim().TrimStart('['))
                .Where(r => r.Length > 0)
                .Select(r => r.Split(',').Select(v => float.Parse(v, System.Globalization.CultureInfo.InvariantCulture)).ToArray())
                .ToArray();
        }
    }
}

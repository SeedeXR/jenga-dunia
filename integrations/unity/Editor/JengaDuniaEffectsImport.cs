// `effects.json` (effects.export, or export_profile {effects: true}) → a "JD Effects" object whose
// JengaDuniaEffects component holds every property and drives native Unity objects: the sun, fog, one
// ParticleSystem per emitter, an overlay on the terrain (dust, occlusion, lava), the water and its
// mirror. JengaDuniaImport.Run calls it for a profile that has the file; or use
// Assets ▸ Jenga Dunia ▸ Import effects on a terrain at the world's origin. MIT.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;
using UnityEditor;
using UnityEngine;

namespace JengaDunia
{
    public static class EffectsImport
    {
        [Serializable] class Prop { public string group, key; public float value; public bool baked; }
        [Serializable] class Sun { public float azimuth_deg, elevation_deg; }
        [Serializable] class Flow { public float max_speed_mps; }
        [Serializable] class Maps { public string occlusion, dust, lava, river; }
        [Serializable] class Tints { public float[] dust, sand, subsurface; }
        [Serializable] class Emitter
        {
            public string kind; public float[] at, box_m, speed_mps, radius_m, wind_mps, color;
            public float heading_deg, elevation_deg, spread_deg, rate_per_s, burst_s, life_s, gravity, drag_per_s, opacity;
        }
        [Serializable] class Doc
        {
            public string format; public float[] world_extent_m, height_range_m; public float sea_level_m = float.NaN;
            public Sun sun; public Prop[] properties; public Tints tints; public Flow lava, river; public Maps maps; public Emitter[] emitters;
        }

        const string Folder = "Assets/JengaDunia/Effects";

        [MenuItem("Assets/Jenga Dunia/Import effects…")]
        static void Pick()
        {
            var path = EditorUtility.OpenFilePanel("effects.json", "", "json");
            if (!string.IsNullOrEmpty(path)) Build(Path.GetDirectoryName(path), Terrain.activeTerrains, new Renderer[0]);
        }

        static Color Rgb(float[] c, float a = 1) { var g = new Color(c[0], c[1], c[2]).gamma; g.a = a; return g; }

        static Texture2D Map(string dir, string file)
        {
            if (string.IsNullOrEmpty(file)) return null;
            var dst = Folder + "/" + Path.GetFileName(file);
            File.Copy(Path.Combine(dir, file), dst, true);
            AssetDatabase.ImportAsset(dst, ImportAssetOptions.ForceSynchronousImport);
            var ti = (TextureImporter)AssetImporter.GetAtPath(dst);
            ti.sRGBTexture = false; ti.alphaIsTransparency = false; ti.textureCompression = TextureImporterCompression.Uncompressed;
            ti.wrapMode = TextureWrapMode.Clamp; ti.mipmapEnabled = false; ti.maxTextureSize = 8192; ti.npotScale = TextureImporterNPOTScale.None;
            ti.SaveAndReimport();
            return AssetDatabase.LoadAssetAtPath<Texture2D>(dst);
        }

        static Material NewMaterial(string shader, string name)
        {
            var s = Shader.Find(shader) ?? throw new Exception(shader + " is missing: copy integrations/unity/Shaders into the project");
            var m = new Material(s) { name = name };
            AssetDatabase.CreateAsset(m, $"{Folder}/{name}.mat");
            return m;
        }

        /// The terrain's surface as a mesh for the overlay (heightmap samples, at most 1025 a side:
        /// larger terrains are sampled coarser, so raise the lift if the ground pokes through), open
        /// where the terrain has holes. Its texture coordinates are the world's: a tile reads its part.
        static Mesh Drape(Terrain terrain, float[] world)
        {
            var d = terrain.terrainData; var origin = terrain.transform.position;
            int res = d.heightmapResolution, step = Mathf.Max(1, (res - 1) / 1024), n = (res - 1) / step + 1;
            var v = new Vector3[n * n]; var normal = new Vector3[n * n]; var uv = new Vector2[n * n]; var tris = new int[(n - 1) * (n - 1) * 6];
            var h = d.GetHeights(0, 0, res, res);
            for (int y = 0, i = 0; y < n; y++)
                for (var x = 0; x < n; x++, i++)
                {
                    float fx = x / (n - 1f), fz = y / (n - 1f);
                    normal[i] = d.GetInterpolatedNormal(fx, fz); uv[i] = new Vector2((origin.x + fx * d.size.x) / world[0], (origin.z + fz * d.size.z) / world[1]);
                    v[i] = new Vector3(fx * d.size.x, h[y * step, x * step] * d.size.y + 0.02f * step, fz * d.size.z);
                }
            // Split each square along the diagonal Unity's terrain does, or the ground pokes through:
            // its height at the most twisted square's centre says which.
            int bx = 0, by = 0; float twist = 0;
            for (var y = 0; y < res - 1; y++)
                for (var x = 0; x < res - 1; x++)
                {
                    var w = Mathf.Abs(h[y, x] + h[y + 1, x + 1] - h[y + 1, x] - h[y, x + 1]);
                    if (w > twist) { twist = w; bx = x; by = y; }
                }
            var centre = d.GetInterpolatedHeight((bx + 0.5f) / (res - 1), (by + 0.5f) / (res - 1)) / d.size.y;
            var main = Mathf.Abs(centre - (h[by, bx] + h[by + 1, bx + 1]) / 2) <= Mathf.Abs(centre - (h[by + 1, bx] + h[by, bx + 1]) / 2);
            var solid = d.GetHoles(0, 0, d.holesResolution, d.holesResolution);
            bool Open(int x, int y)
            {
                for (var j = y * step; j < (y + 1) * step; j++) for (var i = x * step; i < (x + 1) * step; i++) if (!solid[j, i]) return true;
                return false;
            }
            for (int y = 0, t = 0; y < n - 1; y++)
                for (var x = 0; x < n - 1; x++)
                {
                    if (Open(x, y)) { t += 6; continue; } // left as empty triangles
                    int a = y * n + x, b = a + 1, c = a + n, e = c + 1;
                    foreach (var i in main ? new[] { a, c, e, a, e, b } : new[] { a, c, b, b, c, e }) tris[t++] = i;
                }
            var mesh = new Mesh { name = "JD Ground", indexFormat = UnityEngine.Rendering.IndexFormat.UInt32, vertices = v, normals = normal, uv = uv, triangles = tris };
            mesh.RecalculateBounds();
            return mesh;
        }

        static AnimationCurve Sampled(Func<float, float> f)
        {
            const int n = 12; const float e = 1e-3f;
            var keys = new Keyframe[n + 1];
            for (var i = 0; i <= n; i++)
            {
                // Closer together early, where drag bends the path most.
                var t = (float)i / n; t *= t;
                var slope = (f(Mathf.Min(1, t + e)) - f(Mathf.Max(0, t - e))) / (Mathf.Min(1, t + e) - Mathf.Max(0, t - e));
                keys[i] = new Keyframe(t, f(t), slope, slope);
            }
            return new AnimationCurve(keys);
        }

        /// One emitter as a ParticleSystem. Gravity, drag and wind solve to v(t) = v0·e^(−kt) + drift·(1 − e^(−kt)),
        /// written as velocity-over-lifetime curves between the launch's extremes.
        static ParticleSystem Particles(Emitter e, Transform parent, Material material, float baseY, int index)
        {
            var go = new GameObject($"{e.kind} {index}");
            go.transform.SetParent(parent, false);
            go.transform.SetPositionAndRotation(new Vector3(e.at[0], e.at[2] + e.box_m[2] / 2, e.at[1]), Quaternion.Euler(0, e.heading_deg, 0));
            var ps = go.AddComponent<ParticleSystem>();
            ps.Stop(true, ParticleSystemStopBehavior.StopEmittingAndClear);
            ps.useAutoRandomSeed = false; ps.randomSeed = (uint)(index * 7919 + 1);
            var main = ps.main;
            main.simulationSpace = ParticleSystemSimulationSpace.World;
            main.startLifetime = e.life_s; main.startSpeed = 0; main.startSize = e.radius_m[1] * 2;
            main.startColor = Rgb(e.color, e.opacity); main.duration = Mathf.Max(e.life_s, e.burst_s, 1); main.loop = true; main.prewarm = true;
            main.startRotation = new ParticleSystem.MinMaxCurve(0, Mathf.PI * 2);
            main.maxParticles = Mathf.CeilToInt(e.rate_per_s * Mathf.Max(e.life_s, e.burst_s) * 3.3f) + 8; // room for 3 × the exported amount
            var shape = ps.shape;
            shape.shapeType = ParticleSystemShapeType.Box; shape.scale = new Vector3(e.box_m[0], Mathf.Max(e.box_m[2], 0.01f), e.box_m[1]);
            var emission = ps.emission;
            if (e.burst_s > 0)
            {
                emission.rateOverTime = 0;
                main.duration = e.burst_s; main.startDelay = 0;
                emission.SetBursts(new[] { new ParticleSystem.Burst(e.burst_s * 0.8f * (index * 0.618f % 1), e.rate_per_s * e.burst_s, 1, e.burst_s) });
            }
            else emission.rateOverTime = e.rate_per_s;

            // The launch cone's extremes on each axis, in the emitter's frame (z ahead, y up).
            float el = e.elevation_deg * Mathf.Deg2Rad, sp = e.spread_deg * Mathf.Deg2Rad, k = Mathf.Max(e.drag_per_s, 0.01f);
            Vector3 lo = Vector3.positiveInfinity, hi = Vector3.negativeInfinity;
            foreach (var s in e.speed_mps)
                for (var a = -1; a <= 1; a++)
                    for (var b = -1; b <= 1; b++)
                    {
                        float up = Mathf.Min(el + a * sp, Mathf.PI / 2), turn = b * sp;
                        var v = s * new Vector3(Mathf.Cos(up) * Mathf.Sin(turn), Mathf.Sin(up), Mathf.Cos(up) * Mathf.Cos(turn));
                        lo = Vector3.Min(lo, v); hi = Vector3.Max(hi, v);
                    }
            var drift = Quaternion.Inverse(go.transform.rotation) * new Vector3(e.wind_mps[0], -9.81f * e.gravity / k, e.wind_mps[1]);
            var scale = Mathf.Max(0.01f, new[] { lo.x, lo.y, lo.z, hi.x, hi.y, hi.z, drift.x, drift.y, drift.z }.Max(Mathf.Abs));
            ParticleSystem.MinMaxCurve Axis(int c)
            {
                AnimationCurve At(float v0) => Sampled(t => { var kept = Mathf.Exp(-k * t * e.life_s); return (v0 * kept + drift[c] * (1 - kept)) / scale; });
                return new ParticleSystem.MinMaxCurve(scale, At(lo[c]), At(hi[c]));
            }
            var velocity = ps.velocityOverLifetime;
            velocity.enabled = true; velocity.space = ParticleSystemSimulationSpace.Local;
            velocity.x = Axis(0); velocity.y = Axis(1); velocity.z = Axis(2);
            var size = ps.sizeOverLifetime;
            size.enabled = true;
            size.size = new ParticleSystem.MinMaxCurve(1, Sampled(t => Mathf.Lerp(e.radius_m[0], e.radius_m[1], Mathf.Sqrt(t)) / e.radius_m[1]));
            var color = ps.colorOverLifetime;
            color.enabled = true;
            var fade = new Gradient();
            fade.SetKeys(new[] { new GradientColorKey(Color.white, 0) }, new[] { new GradientAlphaKey(0, 0), new GradientAlphaKey(1, 0.1f), new GradientAlphaKey(1, 0.5f), new GradientAlphaKey(0, 1) });
            color.color = fade;
            var r = go.GetComponent<ParticleSystemRenderer>();
            r.sharedMaterial = material; r.shadowCastingMode = UnityEngine.Rendering.ShadowCastingMode.Off; r.maxParticleSize = 10;
            r.sortMode = ParticleSystemSortMode.Distance;
            r.SetActiveVertexStreams(new List<ParticleSystemVertexStream> { ParticleSystemVertexStream.Position, ParticleSystemVertexStream.Color, ParticleSystemVertexStream.UV, ParticleSystemVertexStream.StableRandomX });
            ps.Play();
            return ps;
        }

        public static JengaDuniaEffects Build(string dir, Terrain[] terrains, Renderer[] waters)
        {
            var text = File.ReadAllText(Path.Combine(dir, "effects.json"));
            var doc = JsonUtility.FromJson<Doc>(text);
            if (doc.format != "jenga-dunia-effects/1") throw new Exception("not an effects export this importer reads: " + doc.format);
            if (!AssetDatabase.IsValidFolder("Assets/JengaDunia")) AssetDatabase.CreateFolder("Assets", "JengaDunia");
            if (!AssetDatabase.IsValidFolder(Folder)) AssetDatabase.CreateFolder("Assets/JengaDunia", "Effects");
            var old = GameObject.Find("JD Effects");
            if (old != null)
            {
                // What it changed outside itself goes back: the scene's fog, the layers' relief.
                if (old.TryGetComponent<JengaDuniaEffects>(out var was)) { was.light_.volumetric = was.dust.storm = was.surface.parallax_m = 0; was.Apply(); }
                UnityEngine.Object.DestroyImmediate(old);
            }
            var root = new GameObject("JD Effects");
            root.SetActive(false); // filled in before it first runs
            var fx = root.AddComponent<JengaDuniaEffects>();
            foreach (var p in doc.properties)
            {
                var group = typeof(JengaDuniaEffects).GetField(p.group == "light" ? "light_" : p.group)?.GetValue(fx);
                var field = group?.GetType().GetField(p.key) ?? throw new Exception($"no {p.group}.{p.key} on JengaDuniaEffects: update integrations/unity");
                field.SetValue(group, p.value);
            }
            fx.dustColor = Rgb(doc.tints.dust); fx.sandColor = Rgb(doc.tints.sand); fx.subsurfaceColor = Rgb(doc.tints.subsurface);
            fx.worldSize = Mathf.Max(doc.world_extent_m[0], doc.world_extent_m[1]);
            fx.lavaMaxSpeed = doc.lava.max_speed_mps; fx.riverMaxSpeed = doc.river.max_speed_mps;
            (fx.mist0, fx.spray0, fx.surf0, fx.sand0, fx.dust0, fx.smoke0) = (fx.water.mist, fx.water.spray, fx.water.surf, fx.dust.sand, fx.dust.dust, fx.smoke.amount);

            fx.sun = Resources.FindObjectsOfTypeAll<Light>().FirstOrDefault(l => l.gameObject.scene.IsValid() && l.type == LightType.Directional);
            if (fx.sun == null)
            {
                fx.sun = new GameObject("JD Sun", typeof(Light)).GetComponent<Light>();
                fx.sun.type = LightType.Directional; fx.sun.intensity = 1.2f;
            }
            fx.sun.transform.rotation = Quaternion.Euler(doc.sun.elevation_deg, doc.sun.azimuth_deg + 180, 0);

            if (terrains.Length > 0)
            {
                var ground = NewMaterial("JengaDunia/Ground", "Ground");
                ground.SetTexture("_Occlusion", Map(dir, doc.maps.occlusion)); ground.SetTexture("_DustMap", Map(dir, doc.maps.dust)); ground.SetTexture("_LavaMap", Map(dir, doc.maps.lava));
                // JsonUtility reads no nested arrays: the four melt colours by hand.
                var numbers = Regex.Matches(Regex.Match(text, "\"colors\"\\s*:\\s*\\[(.*?)\\]\\s*\\]", RegexOptions.Singleline).Groups[1].Value, @"-?\d+(\.\d+)?([eE][-+]?\d+)?");
                for (var i = 0; i < 4 && numbers.Count >= 12; i++)
                    ground.SetVector("_JDMelt" + i, new Vector4(float.Parse(numbers[i * 3].Value, CultureInfo.InvariantCulture), float.Parse(numbers[i * 3 + 1].Value, CultureInfo.InvariantCulture), float.Parse(numbers[i * 3 + 2].Value, CultureInfo.InvariantCulture), 1));
                fx.grounds = terrains.Select((terrain, i) =>
                {
                    var mesh = Drape(terrain, doc.world_extent_m);
                    terrain.heightmapPixelError = 1; // the overlay lies on the full-resolution ground
                    AssetDatabase.CreateAsset(mesh, $"{Folder}/Ground{i}.asset");
                    var go = new GameObject("JD Ground", typeof(MeshFilter), typeof(MeshRenderer));
                    go.transform.SetParent(root.transform, false);
                    go.transform.position = terrain.transform.position;
                    go.GetComponent<MeshFilter>().sharedMesh = mesh;
                    var r = go.GetComponent<Renderer>();
                    r.sharedMaterial = ground; r.shadowCastingMode = UnityEngine.Rendering.ShadowCastingMode.Off;
                    return r;
                }).ToArray();
                fx.layers = terrains.SelectMany(t => t.terrainData.terrainLayers).Distinct().ToArray();
            }

            // The rivers and falls of water.fbx, and the sea.
            var wet = new List<Renderer>(waters);
            var world = new Vector4(doc.world_extent_m[0], doc.world_extent_m[1], 0, 0);
            var river = NewMaterial("JengaDunia/Water", "River");
            river.SetVector("_JDWorld", world);
            var flow = Map(dir, doc.maps.river);
            if (flow != null) { river.SetTexture("_FlowMap", flow); river.SetFloat("_HasFlow", 1); }
            foreach (var r in waters) r.sharedMaterials = Enumerable.Repeat(river, r.sharedMaterials.Length).ToArray();
            if (!float.IsNaN(doc.sea_level_m) && Regex.IsMatch(text, "\"sea_level_m\"\\s*:\\s*-?\\d") && doc.sea_level_m > doc.height_range_m[0])
            {
                var sea = GameObject.CreatePrimitive(PrimitiveType.Plane);
                sea.name = "JD Sea";
                UnityEngine.Object.DestroyImmediate(sea.GetComponent<Collider>());
                sea.transform.SetParent(root.transform, false);
                sea.transform.position = new Vector3(world.x / 2, doc.sea_level_m, world.y / 2); sea.transform.localScale = new Vector3(world.x / 10, 1, world.y / 10);
                var r = sea.GetComponent<Renderer>(); r.sharedMaterial = NewMaterial("JengaDunia/Water", "Sea"); r.sharedMaterial.SetVector("_JDWorld", world);
                wet.Add(r);
                var mirror = root.AddComponent<JengaDuniaMirror>();
                mirror.level = doc.sea_level_m; mirror.effects = fx;
            }
            fx.waters = wet.ToArray();
            foreach (var r in wet) { r.gameObject.layer = 4; r.shadowCastingMode = UnityEngine.Rendering.ShadowCastingMode.Off; }

            var puff = NewMaterial("JengaDunia/Puff", "Puff");
            fx.particles = doc.emitters.GroupBy(e => e.kind).Select(g =>
            {
                var parent = new GameObject("JD " + g.Key).transform;
                parent.SetParent(root.transform, false);
                var list = g.ToArray();
                return new JengaDuniaEffects.Systems { kind = g.Key, rates = list.Select(e => e.rate_per_s).ToArray(), systems = list.Select((e, i) => Particles(e, parent, puff, 0, i)).ToArray() };
            }).ToArray();
            // URP: a Volume for the post effects (by name: this file compiles without URP).
            if (UnityEngine.Rendering.GraphicsSettings.currentRenderPipeline != null) typeof(JengaDuniaEffects).GetMethod("AddVolume")?.Invoke(fx, new object[] { Folder + "/Post.asset" });
            root.SetActive(true);
            fx.Apply();
            EditorUtility.SetDirty(fx);
            AssetDatabase.SaveAssets();
            return fx;
        }

        /// What the import check reports: the properties read back, the shaders' errors, and particles
        /// simulated and measured against the closed form.
        public static string Check(JengaDuniaEffects fx, string dir, string shot)
        {
            var doc = JsonUtility.FromJson<Doc>(File.ReadAllText(Path.Combine(dir, "effects.json")));
            var so = new SerializedObject(fx);
            foreach (var p in doc.properties)
            {
                var path = (p.group == "light" ? "light_" : p.group) + "." + p.key;
                var got = so.FindProperty(path) ?? throw new Exception(path + " is not editable in the Inspector");
                if (Mathf.Abs(got.floatValue - p.value) > 1e-4f * Mathf.Max(1, Mathf.Abs(p.value))) throw new Exception($"{path} is {got.floatValue}, not {p.value}");
            }
            var alive = new List<string>();
            foreach (var s in fx.particles)
            {
                var list = doc.emitters.Where(e => e.kind == s.kind).ToArray();
                var total = 0; var worst = 0f;
                for (var i = 0; i < list.Length; i++)
                {
                    var e = list[i]; var ps = s.systems[i];
                    // Between bursts nothing is in the air: look just after one.
                    ps.Simulate(e.burst_s > 0 ? e.burst_s + ps.emission.GetBurst(0).time + e.life_s * 0.4f : Mathf.Min(e.life_s, 20), true, true);
                    var some = new ParticleSystem.Particle[ps.particleCount];
                    ps.GetParticles(some); total += some.Length;
                    float k = Mathf.Max(e.drag_per_s, 0.01f);
                    var drift = new Vector3(e.wind_mps[0], -9.81f * e.gravity / k, e.wind_mps[1]);
                    foreach (var p in some)
                    {
                        // Beyond the emission box and the launch's own reach, only drift can carry it.
                        var age = p.startLifetime - p.remainingLifetime; var kept = (1 - Mathf.Exp(-k * age)) / k;
                        var from = new Vector3(e.at[0], e.at[2], e.at[1]) + drift * (age - kept);
                        var slack = new Vector3(e.box_m[0], e.box_m[2], e.box_m[1]).magnitude + e.speed_mps[1] * 1.75f * kept;
                        worst = Mathf.Max(worst, (p.position - from).magnitude - slack - 0.05f * drift.magnitude * age);
                    }
                }
                if (total == 0) throw new Exception($"no {s.kind} particle is alive");
                if (worst > 1) throw new Exception($"a {s.kind} particle is {worst:F1} m outside its path");
                alive.Add($"{s.kind} {total}");
            }
            // The overlay is open exactly where the ground is, and a tile elsewhere reads its own part of the maps.
            for (var i = 0; i < fx.grounds.Length && i < Terrain.activeTerrains.Length; i++)
            {
                var land = Terrain.activeTerrains[i]; var d = land.terrainData;
                if (d.heightmapResolution > 1025) continue;
                var tris = Drape(land, doc.world_extent_m).triangles;
                var closed = Enumerable.Range(0, tris.Length / 3).Count(t => tris[3 * t] != tris[3 * t + 1]);
                var solid = d.GetHoles(0, 0, d.holesResolution, d.holesResolution).Cast<bool>().Count(b => b);
                if (closed != 2 * solid) throw new Exception($"the overlay has {closed} triangles over {solid} solid squares");
                var home = land.transform.position;
                land.transform.position = home + new Vector3(doc.world_extent_m[0] / 4, 0, 0);
                var u = Drape(land, doc.world_extent_m).uv[0].x - fx.grounds[i].GetComponent<MeshFilter>().sharedMesh.uv[0].x;
                land.transform.position = home;
                if (Mathf.Abs(u - 0.25f) > 1e-4f) throw new Exception($"a tile a quarter of the world east reads the maps {u} further, not 0.25");
            }
            // A changed value reaches what it drives.
            var steady = fx.particles.FirstOrDefault(p => p.systems[0].emission.burstCount == 0); // none in a look without particles, or with surf alone
            (float, float, float, float, float, float) keep = (fx.water.mist, fx.water.spray, fx.dust.sand, fx.dust.dust, fx.smoke.amount, fx.light_.shadows);
            fx.water.mist /= 2; fx.water.spray /= 2; fx.dust.sand /= 2; fx.dust.dust /= 2; fx.smoke.amount /= 2; fx.light_.shadows = 0;
            fx.Apply();
            if (steady != null && Mathf.Abs(steady.systems[0].emission.rateOverTime.constant / steady.rates[0] - 0.5f) > 1e-3f || fx.sun.shadows != LightShadows.None) throw new Exception("halving the amounts did not halve the rate, or shadows stayed on");
            (fx.water.mist, fx.water.spray, fx.dust.sand, fx.dust.dust, fx.smoke.amount, fx.light_.shadows) = keep;
            fx.Apply();
            if (shot != null) Shoot(fx, doc, shot);
            // Drawn, so compiled: only now are a shader's errors known.
            foreach (var name in new[] { "JengaDunia/Ground", "JengaDunia/Water", "JengaDunia/Puff" })
                foreach (var m in ShaderUtil.GetShaderMessages(Shader.Find(name)))
                    if (m.severity == UnityEditor.Rendering.ShaderCompilerMessageSeverity.Error) throw new Exception($"{name}: {m.message} ({m.file}:{m.line})");
            return string.Join(", ", alive);
        }

        static void Shoot(JengaDuniaEffects fx, Doc doc, string path)
        {
            var cam = new GameObject("JD Shot", typeof(Camera)).GetComponent<Camera>();
            float x = doc.world_extent_m[0], z = doc.world_extent_m[1];
            cam.transform.position = new Vector3(-0.1f * x, doc.height_range_m[1] + 0.3f * x, -0.3f * z);
            cam.transform.LookAt(new Vector3(x / 2, 0.3f * doc.height_range_m[1], z / 2));
            cam.farClipPlane = 4 * x; cam.nearClipPlane = 1; cam.allowHDR = true;
            cam.clearFlags = CameraClearFlags.SolidColor; cam.backgroundColor = new Color(0.55f, 0.68f, 0.85f);
            var urp = Type.GetType("UnityEngine.Rendering.Universal.UniversalAdditionalCameraData, Unity.RenderPipelines.Universal.Runtime");
            if (urp != null) urp.GetProperty("renderPostProcessing").SetValue(cam.gameObject.AddComponent(urp), true);
            var target = new RenderTexture(960, 600, 24, RenderTextureFormat.ARGB32);
            cam.targetTexture = target;
            var mirror = fx.GetComponent<JengaDuniaMirror>();
            if (mirror != null) { mirror.view = cam; mirror.Render(); mirror.view = null; }
            if (UnityEngine.Rendering.GraphicsSettings.currentRenderPipeline == null) cam.Render();
            else
            {
                var request = new UnityEngine.Rendering.RenderPipeline.StandardRequest { destination = target };
                UnityEngine.Rendering.RenderPipeline.SubmitRenderRequest(cam, request);
            }
            RenderTexture.active = target;
            var image = new Texture2D(960, 600, TextureFormat.RGB24, false);
            image.ReadPixels(new Rect(0, 0, 960, 600), 0, 0);
            File.WriteAllBytes(path, image.EncodeToPNG());
            RenderTexture.active = null;
            if (image.GetPixels32().Select(p => (p.r >> 4, p.g >> 4, p.b >> 4)).Distinct().Count() < 20) throw new Exception("the effects' picture is blank: " + path);
            UnityEngine.Object.DestroyImmediate(cam.gameObject);
        }
    }
}

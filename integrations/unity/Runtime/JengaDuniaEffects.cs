// Jenga Dunia effects in Unity: every property of `effects.json` on one component, applied to native
// objects — the sun, fog, particle systems, the ground overlay, the water. Change a value in the
// Inspector (or from a script, then call Apply) and the scene follows. Works in the built-in pipeline
// and URP; in URP bloom, vignette and exposure go to a Volume. MIT, like the rest of the repository.
using System;
using System.Collections.Generic;
using UnityEngine;
using UnityEngine.Rendering;
#if JD_URP
using UnityEngine.Rendering.Universal;
#endif

namespace JengaDunia
{
    [ExecuteAlways, AddComponentMenu("Jenga Dunia/Effects")]
    public class JengaDuniaEffects : MonoBehaviour
    {
        // The groups below are effects.fields' table (a test in jd-core holds them to it).
        [Serializable] public class LightFx
        {
            [Range(0f, 1f), Tooltip("Shadows: Sun shadows: 0 off, 1 full. Soft by distance (PCSS): sharp where they touch, wider the further the edge that casts them")] public float shadows = 0f;
            [Range(0.1f, 10f), Tooltip("Sun size (°): The sun disc's width; the real sun is 0.53°. Larger softens every shadow, as haze does. Softens baked shadows; realtime softness is the pipeline's")] public float sun_angle_deg = 0.53f;
            [Range(0f, 1f), Tooltip("Ambient occlusion: Darken the sky's light where terrain hides the sky: gorges, hollows, the foot of cliffs")] public float ao = 0f;
            [Range(5f, 5000f), Tooltip("Occlusion reach (m): How far away terrain still hides the sky. Worked into the export: change it in Jenga Dunia, or edit the particle systems and maps")] public float ao_reach_m = 200f;
            [Range(0f, 1f), Tooltip("Light in the air: Sunlight scattered by haze on its way to the eye: shafts through valleys, the glow around the sun")] public float volumetric = 0f;
            [Range(5f, 5000f), Tooltip("Haze height (m): The haze thins to about a third at this height above the lowest ground. Not used here: Unity's fog is even with height")] public float volumetric_height_m = 150f;
            [Range(0f, 0.95f), Tooltip("Haze forward glow: How strongly haze scatters forwards (Henyey–Greenstein g): 0 even, 0.7 haze, 0.9 fog. Not used here: Unity's fog scatters evenly")] public float volumetric_anisotropy = 0.7f;
            [Range(0f, 1f), Tooltip("Bloom: Glow around the brightest parts: sun glints, molten lava. URP only (a Volume)")] public float bloom = 0f;
            [Range(0f, 10f), Tooltip("Bloom threshold: Brightness above which a pixel blooms. URP only (a Volume)")] public float bloom_threshold = 0.85f;
            [Range(0.25f, 4f), Tooltip("Exposure: Tone-mapping exposure. URP only (a Volume)")] public float exposure = 1f;
            [Range(0f, 1f), Tooltip("Vignette: Darken the frame's corners. URP only (a Volume)")] public float vignette = 0f;
        }
        [Serializable] public class Surface
        {
            [Range(0f, 2f), Tooltip("Displacement (m): Depth of the detail tiles' own relief, from their height maps (parallax occlusion in Studio, displacement in the engines). Here: the strength of the layers' normal maps")] public float parallax_m = 0f;
            [Range(0f, 5f), Tooltip("Noise displacement (m): Height of the fine noise relief added between the terrain's samples; steep ground gets more, flat ground and shorelines less. Here: light and shade on the relief's slopes")] public float noise_m = 0f;
            [Range(0.5f, 200f), Tooltip("Noise size (m): Width of the largest noise bumps")] public float noise_size_m = 6f;
            [Range(0f, 1f), Tooltip("Subsurface scattering: Light passing into the ground and out again: soft shading across the sun's edge and a glow through thin crests — snow, ice, dry sand")] public float subsurface = 0f;
        }
        [Serializable] public class Water
        {
            [Range(0f, 1f), Tooltip("Reflections: Mirror the land and sky in the sea and lakes (planar reflection), stronger at grazing angles (Fresnel)")] public float reflection = 0f;
            [Range(0f, 0.2f), Tooltip("Reflection ripple: How far waves bend the reflection")] public float ripple = 0.02f;
            [Range(0f, 3f), Tooltip("Flow (×): Water running down the falls and along the rivers by their flow maps; 1 = real speed")] public float flow = 0f;
            [Range(0f, 1f), Tooltip("Falls breakup: How ragged the falling sheet is: its alpha map opens holes that grow towards the foot")] public float breakup = 0.5f;
            [Range(0f, 3f), Tooltip("Mist (×): Mist hanging at the foot of the falls and drifting with the wind")] public float mist = 0f;
            [Range(0f, 2f), Tooltip("Mist rise (× drop): How high the mist climbs, as a share of the fall's height. Worked into the export: change it in Jenga Dunia, or edit the particle systems and maps")] public float mist_rise = 0.35f;
            [Range(0f, 3f), Tooltip("Spray (×): Drops thrown out where the falls strike their pools")] public float spray = 0f;
            [Range(0f, 3f), Tooltip("Surf (×): Waves bursting on rocks and cliffs: a burst each wave period where deep water meets land")] public float surf = 0f;
            [Range(0.5f, 8f), Tooltip("Surf height (× wave): How high a burst goes, in wave heights; 2 is a wave thrown straight back by a wall. Worked into the export: change it in Jenga Dunia, or edit the particle systems and maps")] public float surf_height = 2f;
        }
        [Serializable] public class Lava
        {
            [Range(0f, 10f), Tooltip("Lava flow (×): Molten lava creeping down its flow map; 1 = the speed its thickness, slope and viscosity give")] public float flow = 0f;
            [Range(0f, 1f), Tooltip("Boiling: Bubbles swelling and bursting where the lava is hottest")] public float boil = 0f;
            [Range(0.2f, 50f), Tooltip("Bubble size (m): Width of the bubbles")] public float bubble_m = 3f;
            [Range(0f, 1f), Tooltip("Crust: How much dark crust floats on the melt; it closes over as the lava cools")] public float crust = 0.6f;
            [Range(0f, 20f), Tooltip("Glow (×): Brightness of the light the lava gives off")] public float glow = 1f;
            [Range(900f, 1700f), Tooltip("Vent temperature (K): Temperature of the hottest melt: its colour is a glowing body's, redder and dimmer as it cools. Worked into the export: change it in Jenga Dunia, or edit the particle systems and maps")] public float temperature_k = 1400f;
        }
        [Serializable] public class Dust
        {
            [Range(0f, 3f), Tooltip("Blowing sand (×): Sand streaming low over dry ground wherever the wind is strong enough to move it")] public float sand = 0f;
            [Range(0f, 3f), Tooltip("Dust (×): Fine dust lifted by the same wind and carried off")] public float dust = 0f;
            [Range(0f, 1f), Tooltip("Storm: A dust storm: fills the air with dust, dimming and colouring the light")] public float storm = 0f;
            [Range(0.2f, 6f), Tooltip("Gusts (× wind): Wind for the sand and dust, as a multiple of the world's wind. Worked into the export: change it in Jenga Dunia, or edit the particle systems and maps")] public float gust = 1f;
            [Range(0f, 1f), Tooltip("Settled dust: Dust left lying after the wind drops: thickest on flat, sheltered ground, none on steep or windswept faces")] public float settle = 0f;
            [Range(70f, 500f), Tooltip("Sand grain (µm): Sand grain diameter: finer grains move in less wind (easiest near 90 µm). Worked into the export: change it in Jenga Dunia, or edit the particle systems and maps")] public float grain_um = 200f;
            [Range(1f, 70f), Tooltip("Dust grain (µm): Dust grain diameter: under 20 µm stays up for hours, larger falls out sooner. Worked into the export: change it in Jenga Dunia, or edit the particle systems and maps")] public float dust_um = 15f;
            [Range(0.01f, 100f), Tooltip("Ground roughness (mm): Aerodynamic roughness of the ground: a smooth playa 0.1, sand 1, stony ground 10; rougher ground slows the wind at the surface. Worked into the export: change it in Jenga Dunia, or edit the particle systems and maps")] public float roughness_mm = 1f;
            [Range(1f, 256f), Tooltip("Emitters: At most this many emitters of each kind, the strongest places first. Worked into the export: change it in Jenga Dunia, or edit the particle systems and maps")] public float emitters = 48f;
        }
        [Serializable] public class Smoke
        {
            [Range(0f, 3f), Tooltip("Smoke (×): Smoke rising from every lava vent")] public float amount = 0f;
            [Range(1f, 100000000f), Tooltip("Ash rate (kg/s): Ash and gas erupted each second; it sets how high the column climbs (1 000 kg/s: 1.6 km). Worked into the export: change it in Jenga Dunia, or edit the particle systems and maps")] public float ash_kg_s = 1000f;
            [Range(0.5f, 200f), Tooltip("Rise speed (m/s): How fast the smoke climbs at the vent. Worked into the export: change it in Jenga Dunia, or edit the particle systems and maps")] public float rise_mps = 10f;
            [Range(0f, 1f), Tooltip("Darkness: White steam (0) to dark ash (1). Worked into the export: change it in Jenga Dunia, or edit the particle systems and maps")] public float darkness = 0.6f;
        }
        /// One emitter kind's particle systems, with the values they were exported with.
        [Serializable] public class Systems { public string kind; public ParticleSystem[] systems; public float[] rates; }

        public LightFx light_ = new LightFx(); public Surface surface = new Surface(); public Water water = new Water();
        public Lava lava = new Lava(); public Dust dust = new Dust(); public Smoke smoke = new Smoke();
        [ColorUsage(false)] public Color dustColor = Color.white, sandColor = Color.white, subsurfaceColor = Color.white;

        [Header("What the properties drive (set by the importer)")]
        public UnityEngine.Light sun;
        public Renderer[] grounds = new Renderer[0], waters = new Renderer[0];
        public Systems[] particles = new Systems[0];
        [Tooltip("The world's longer side, metres")] public float worldSize = 1000;
        [Tooltip("Metres per second at the flow maps' extremes")] public float lavaMaxSpeed, riverMaxSpeed;
        [Tooltip("The amounts the particle systems' rates were exported at")] public float mist0, spray0, surf0, sand0, dust0, smoke0;
        [Tooltip("Terrain layers whose normal maps carry the detail tiles' relief")] public TerrainLayer[] layers = new TerrainLayer[0];
#if JD_URP
        public Volume volume;
#endif

        void OnEnable() => Apply();
        void OnValidate() => Apply();
        void Update() => Sky();

        /// The sun and sky the unlit shaders light by.
        void Sky()
        {
            if (sun != null)
            {
                Shader.SetGlobalVector("_JDSunDir", -sun.transform.forward);
                Shader.SetGlobalVector("_JDSunColor", (Vector4)(sun.color.linear * sun.intensity));
            }
            Shader.SetGlobalVector("_JDSky", (Vector4)(RenderSettings.ambientSkyColor.linear * RenderSettings.ambientIntensity));
        }

#if JD_URP && UNITY_EDITOR
        /// A global Volume with the bloom, vignette and exposure this component drives.
        public void AddVolume(string asset)
        {
            var profile = ScriptableObject.CreateInstance<VolumeProfile>();
            UnityEditor.AssetDatabase.CreateAsset(profile, asset);
            foreach (var t in new[] { typeof(Bloom), typeof(Vignette), typeof(ColorAdjustments) }) UnityEditor.AssetDatabase.AddObjectToAsset(profile.Add(t), profile);
            UnityEditor.EditorUtility.SetDirty(profile);
            volume = gameObject.AddComponent<Volume>();
            volume.isGlobal = true;
            volume.sharedProfile = profile;
        }
#endif

        /// Haze per metre: the core's haze_extinction and storm_extinction.
        public float Haze => light_.volumetric * light_.volumetric * 3.912f / (2 * worldSize);
        public float Storm => 3.912f / 1000 * dust.storm * dust.storm;

        /// Push every property to the objects it drives.
        public void Apply()
        {
            if (sun != null)
            {
                sun.shadows = light_.shadows > 0 ? LightShadows.Soft : LightShadows.None;
                sun.shadowStrength = light_.shadows;
#if UNITY_EDITOR
                sun.shadowAngle = light_.sun_angle_deg; // baked and mixed lightmaps; realtime softness is the pipeline's
#endif
            }
            Sky();
            foreach (var layer in layers) if (layer != null) layer.normalScale = 1 + surface.parallax_m;
            float haze = Haze, storm = Storm;
            if (haze + storm > 0)
            {
                RenderSettings.fog = true;
                RenderSettings.fogMode = FogMode.Exponential;
                RenderSettings.fogDensity = haze + storm;
                var sky = RenderSettings.ambientSkyColor;
                RenderSettings.fogColor = Color.Lerp(sky, dustColor, storm / (haze + storm));
            }
            else if (_fogged) RenderSettings.fog = false;
            _fogged = haze + storm > 0;

            foreach (var ground in grounds)
            {
                if (ground == null) continue;
                var b = Block(ground);
                b.SetVector("_JDAmounts", new Vector4(light_.ao, dust.settle, surface.subsurface, 0));
                b.SetColor("_JDDust", dustColor); b.SetColor("_JDSubsurface", subsurfaceColor);
                b.SetVector("_JDLava", new Vector4(lava.flow * lavaMaxSpeed, lava.boil, 1 / Mathf.Max(lava.bubble_m, 0.1f), lava.crust));
                b.SetFloat("_JDGlow", lava.glow);
                b.SetVector("_JDNoise", new Vector4(surface.noise_m, 1 / Mathf.Max(surface.noise_size_m, 0.1f), 0, 0));
                ground.SetPropertyBlock(b);
            }
            foreach (var w in waters)
            {
                if (w == null) continue;
                var b = Block(w);
                b.SetVector("_JDWater", new Vector4(water.reflection, water.ripple, water.flow, water.breakup));
                b.SetFloat("_JDRiverSpeed", riverMaxSpeed);
                w.SetPropertyBlock(b);
            }
            foreach (var s in particles)
            {
                var (now, then) = s.kind switch
                {
                    "mist" => (water.mist, mist0), "spray" => (water.spray, spray0), "surf" => (water.surf, surf0),
                    "sand" => (dust.sand, sand0), "dust" => (dust.dust, dust0), _ => (smoke.amount, smoke0),
                };
                for (var i = 0; i < s.systems.Length; i++)
                {
                    if (s.systems[i] == null) continue;
                    var e = s.systems[i].emission;
                    e.enabled = now > 0;
                    e.rateOverTimeMultiplier = e.burstCount > 0 ? 0 : s.rates[i] * now / Mathf.Max(then, 1e-6f);
                    if (e.burstCount > 0)
                    {
                        var burst = e.GetBurst(0);
                        burst.count = s.rates[i] * burst.repeatInterval * now / Mathf.Max(then, 1e-6f);
                        e.SetBurst(0, burst);
                    }
                }
            }
#if JD_URP
            if (volume != null && volume.sharedProfile != null)
            {
                if (volume.sharedProfile.TryGet<Bloom>(out var bloom)) { bloom.intensity.Override(light_.bloom * 2); bloom.threshold.Override(light_.bloom_threshold); }
                if (volume.sharedProfile.TryGet<Vignette>(out var vignette)) vignette.intensity.Override(light_.vignette);
                if (volume.sharedProfile.TryGet<ColorAdjustments>(out var color)) color.postExposure.Override(Mathf.Log(Mathf.Max(light_.exposure, 0.01f), 2));
            }
#endif
        }

        [SerializeField, HideInInspector] bool _fogged;
        static MaterialPropertyBlock Block(Renderer r) { var b = new MaterialPropertyBlock(); r.GetPropertyBlock(b); return b; }
    }
}

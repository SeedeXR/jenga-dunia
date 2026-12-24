// What lies on the terrain, on a mesh draped over it: hidden sky (occlusion), settled dust, light
// inside the ground, and lava. Premultiplied, one pass; works in the built-in pipeline and URP. MIT.
Shader "JengaDunia/Ground"
{
    Properties
    {
        [NoScaleOffset] _Occlusion ("Hidden sky", 2D) = "black" {}
        [NoScaleOffset] _DustMap ("Settled dust", 2D) = "black" {}
        [NoScaleOffset] _LavaMap ("Lava (velocity, heat, cover)", 2D) = "black" {}
        [HideInInspector] _JDMelt0 ("", Vector) = (0, 0, 0, 0)
        [HideInInspector] _JDMelt1 ("", Vector) = (0, 0, 0, 0)
        [HideInInspector] _JDMelt2 ("", Vector) = (0, 0, 0, 0)
        [HideInInspector] _JDMelt3 ("", Vector) = (0, 0, 0, 0)
    }
    SubShader
    {
        Tags { "Queue" = "AlphaTest+50" "RenderType" = "Transparent" "IgnoreProjector" = "True" }
        Pass
        {
            Blend One OneMinusSrcAlpha
            ZWrite Off
            Offset -1, -1
            CGPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #pragma multi_compile_fog
            #pragma target 3.0
            #include "JengaDunia.cginc"
            sampler2D _Occlusion, _DustMap, _LavaMap;
            float4 _JDAmounts, _JDDust, _JDSubsurface, _JDLava, _JDMelt0, _JDMelt1, _JDMelt2, _JDMelt3, _JDNoise; float _JDGlow;
            struct v2f { float4 pos : SV_POSITION; float2 uv : TEXCOORD0; float3 world : TEXCOORD1; float3 n : TEXCOORD2; UNITY_FOG_COORDS(3) };
            v2f vert(appdata_base v)
            {
                v2f o; o.pos = UnityObjectToClipPos(v.vertex); o.uv = v.texcoord.xy;
                o.world = mul(unity_ObjectToWorld, v.vertex).xyz; o.n = UnityObjectToWorldNormal(v.normal);
                UNITY_TRANSFER_FOG(o, o.pos); return o;
            }
            float3 melt(float heat)
            {
                float k = saturate(heat) * 3;
                return k < 1 ? lerp(_JDMelt0.rgb, _JDMelt1.rgb, k) : k < 2 ? lerp(_JDMelt1.rgb, _JDMelt2.rgb, k - 1) : lerp(_JDMelt2.rgb, _JDMelt3.rgb, k - 2);
            }
            float4 frag(v2f i) : SV_Target
            {
                float3 n = normalize(i.n);
                float shade = tex2D(_Occlusion, i.uv).r * _JDAmounts.x * 0.6;
                float4 o = float4(0, 0, 0, shade);
                // Noise relief as light and shade on its slopes (Unity's terrain shader takes no displacement):
                // full on steep ground, a tenth on the flat.
                if (_JDNoise.x > 0)
                {
                    float3 q = i.world * _JDNoise.y; float h = jdFbm(q), e = 0.12;
                    float3 g = float3(jdFbm(q + float3(e, 0, 0)) - h, jdFbm(q + float3(0, e, 0)) - h, jdFbm(q + float3(0, 0, e)) - h) / e;
                    g -= n * dot(g, n);
                    float3 bent = normalize(n - g * 2 * _JDNoise.x * _JDNoise.y * lerp(0.1, 1, smoothstep(0.05, 0.6, 1 - n.y)));
                    float d = saturate(dot(bent, _JDSunDir.xyz)) - saturate(dot(n, _JDSunDir.xyz));
                    o.a = saturate(o.a + saturate(-d) * 0.8);
                    o.rgb += _JDSunColor.rgb * saturate(d) * 0.25;
                }
                float dust = saturate(tex2D(_DustMap, i.uv).r * _JDAmounts.y);
                float3 lit = jdLit(_JDDust.rgb, n) * (1 - shade);
                o = float4(lit * dust + o.rgb * (1 - dust), dust + o.a * (1 - dust));
                // Light from behind a slope, through it: added, nothing covered.
                float3 l = _JDSunDir.xyz, v = normalize(_WorldSpaceCameraPos - i.world);
                float wrap = saturate((dot(n, l) + 0.4) / 1.4) - saturate(dot(n, l));
                o.rgb += _JDSubsurface.rgb * _JDSunColor.rgb * _JDAmounts.z * (0.35 * wrap + 0.15 * pow(saturate(dot(-l, v)), 4) * (1 - saturate(dot(n, l))));
                float4 f = tex2D(_LavaMap, i.uv);
                if (f.a > 0.01)
                {
                    float2 vel = (f.rg * 2 - 1) * _JDLava.x; float cycle = 8;
                    vel *= min(1, 6 / (_JDLava.z * cycle * max(length(vel), 1e-4)));
                    float2 ph = frac(float2(_Time.y / cycle, _Time.y / cycle + 0.5)); float2 w = 1 - abs(2 * ph - 1);
                    float s = _JDLava.z * 0.35;
                    float k = jdFbm(float3((i.world.xz - vel * ph.x * cycle) * s, 0)) * w.x + jdFbm(float3((i.world.xz - vel * ph.y * cycle) * s, 7)) * w.y;
                    float heat = f.b, cover = saturate(_JDLava.w * (1.6 - heat)), plate = (k - 0.5) * 2.4 + 0.5;
                    float crust = smoothstep(plate - 0.07, plate + 0.07, cover) * step(0.001, cover);
                    float hot = heat * lerp(1, 0.12, crust);
                    float b = jdNoise(float3(i.world.xz * _JDLava.z, _Time.y * 0.8));
                    hot += _JDLava.y * smoothstep(0.7, 0.95, b) * heat * 0.5;
                    float3 glow = melt(hot) * _JDGlow + jdLit(float3(0.03, 0.028, 0.026), n) * crust;
                    o = lerp(o, float4(glow, 1), f.a);
                }
                UNITY_APPLY_FOG_COLOR(i.fogCoord, o, unity_FogColor * o.a);
                return o;
            }
            ENDCG
        }
    }
}

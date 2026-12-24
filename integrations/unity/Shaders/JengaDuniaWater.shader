// Sea, rivers, lakes and falling sheets: a mirror (JengaDuniaMirror) by Fresnel, ripples carried by the
// river flow map, streaks running down the falls with holes that open towards the foot. MIT.
Shader "JengaDunia/Water"
{
    Properties
    {
        _Tint ("Tint", Color) = (0.06, 0.2, 0.24, 0.85)
        [NoScaleOffset] _FlowMap ("River flow (velocity, depth, water)", 2D) = "gray" {}
        [Toggle] _HasFlow ("Has a flow map", Float) = 0
        [HideInInspector] _JDWorld ("", Vector) = (1000, 1000, 0, 0)
    }
    SubShader
    {
        Tags { "Queue" = "Transparent-10" "RenderType" = "Transparent" "IgnoreProjector" = "True" }
        Pass
        {
            Blend One OneMinusSrcAlpha
            ZWrite Off
            Cull Off
            CGPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #pragma multi_compile_fog
            #pragma target 3.0
            #include "JengaDunia.cginc"
            float4 _Tint, _JDWater, _JDWorld; sampler2D _FlowMap, _JDMirror; float _HasFlow, _JDMirrorOn, _JDRiverSpeed;
            struct v2f { float4 pos : SV_POSITION; float3 world : TEXCOORD1; float3 n : TEXCOORD2; float4 screen : TEXCOORD4; UNITY_FOG_COORDS(3) };
            v2f vert(appdata_base v)
            {
                v2f o; o.pos = UnityObjectToClipPos(v.vertex); o.world = mul(unity_ObjectToWorld, v.vertex).xyz;
                o.n = UnityObjectToWorldNormal(v.normal); o.screen = ComputeScreenPos(o.pos);
                UNITY_TRANSFER_FOG(o, o.pos); return o;
            }
            float height(float2 p) { return jdFbm(float3(p * 0.35, _Time.y * 0.5)); }
            float4 frag(v2f i) : SV_Target
            {
                float3 up = normalize(i.n); up *= sign(up.y + 1e-4); float level = smoothstep(0.5, 0.85, up.y);
                float2 vel = float2(0, 0);
                if (_HasFlow > 0.5) { float4 f = tex2Dlod(_FlowMap, float4(i.world.xz / _JDWorld.xy, 0, 0)); vel = (f.rg * 2 - 1) * _JDRiverSpeed * f.a * _JDWater.z; }
                vel *= min(1, 2 / max(length(vel), 1e-4));
                float2 ph = frac(float2(_Time.y / 4, _Time.y / 4 + 0.5)), w = 1 - abs(2 * ph - 1), e = float2(0.4, 0);
                float2 a = i.world.xz - vel * ph.x * 4, b = i.world.xz - vel * ph.y * 4 + 17;
                float2 slope = float2(height(a + e.xy) - height(a), height(a + e.yx) - height(a)) * w.x + float2(height(b + e.xy) - height(b), height(b + e.yx) - height(b)) * w.y;
                float3 n = normalize(float3(-slope.x * 6 * (0.2 + 10 * _JDWater.y), 1, -slope.y * 6 * (0.2 + 10 * _JDWater.y)));
                n = normalize(lerp(up, n, level));
                float3 v = normalize(_WorldSpaceCameraPos - i.world);
                float fresnel = 0.02 + 0.98 * pow(1 - saturate(dot(n, v)), 5);
                float3 sky = _JDSky.rgb * 2;
                float2 uv = i.screen.xy / i.screen.w + n.xz * _JDWater.y;
                float3 mirror = lerp(sky, tex2D(_JDMirror, uv).rgb, _JDMirrorOn);
                float glint = pow(saturate(dot(normalize(_JDSunDir.xyz + v), n)), 300);
                float3 body = jdLit(_Tint.rgb, float3(0, 1, 0));
                float r = fresnel * _JDWater.x;
                float alpha = lerp(_Tint.a, 1, r);
                float3 c = body * _Tint.a * (1 - r) + mirror * r + _JDSunColor.rgb * glint * 4;
                // Falling sheets: white water, in streaks that fall and part.
                float3 q = float3(i.world.x * 1.3, i.world.y * 0.12 + _Time.y * _JDWater.z * 1.6, i.world.z * 1.3);
                float streak = jdFbm(q);
                float open = 1 - smoothstep(0.62 - 0.25 * _JDWater.w, 0.72 - 0.2 * _JDWater.w, streak);
                float3 white = jdLit(float3(0.85, 0.9, 0.93), normalize(float3(_JDSunDir.x, 0.6, _JDSunDir.z))) * (0.7 + 0.5 * streak);
                float4 o = lerp(float4(white * open, open), float4(c, alpha), level);
                UNITY_APPLY_FOG_COLOR(i.fogCoord, o, unity_FogColor * o.a);
                return o;
            }
            ENDCG
        }
    }
}

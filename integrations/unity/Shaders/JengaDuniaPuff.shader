// A particle's alpha map without a texture: a soft ball worn away by noise, lit by the sun and sky. MIT.
Shader "JengaDunia/Puff"
{
    Properties { _Color ("Tint", Color) = (1, 1, 1, 1) }
    SubShader
    {
        Tags { "Queue" = "Transparent" "RenderType" = "Transparent" "IgnoreProjector" = "True" "PreviewType" = "Plane" }
        Pass
        {
            Blend SrcAlpha OneMinusSrcAlpha
            ZWrite Off
            Cull Off
            CGPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #pragma multi_compile_fog
            #include "JengaDunia.cginc"
            float4 _Color;
            struct appdata { float4 vertex : POSITION; float4 color : COLOR; float4 uv : TEXCOORD0; };
            struct v2f { float4 pos : SV_POSITION; float4 color : COLOR; float4 uv : TEXCOORD0; UNITY_FOG_COORDS(1) };
            v2f vert(appdata v) { v2f o; o.pos = UnityObjectToClipPos(v.vertex); o.color = v.color * _Color; o.uv = v.uv; UNITY_TRANSFER_FOG(o, o.pos); return o; }
            float4 frag(v2f i) : SV_Target
            {
                float2 p = i.uv.xy * 2 - 1; float d2 = dot(p, p); clip(1 - d2);
                // z is the particle's own random number (a custom vertex stream).
                float wear = jdFbm(float3(p * 1.7 + i.uv.z * 57, i.uv.z * 57));
                float a = i.color.a * (1 - d2) * smoothstep(0.42, 0.72, wear + 0.3 * (1 - d2) - 0.08);
                float4 c = float4(i.color.rgb * (_JDSunColor.rgb * 0.45 + _JDSky.rgb), a);
                UNITY_APPLY_FOG(i.fogCoord, c);
                return c;
            }
            ENDCG
        }
    }
}

// Noise and light shared by Jenga Dunia's shaders. Unlit passes without a LightMode draw in the
// built-in pipeline and URP alike; the sun comes from the importer as globals. MIT.
#ifndef JENGA_DUNIA_INCLUDED
#define JENGA_DUNIA_INCLUDED
#include "UnityCG.cginc"
float4 _JDSunDir, _JDSunColor, _JDSky;
float jdHash(float3 p) { p = frac(p * 0.1031); p += dot(p, p.zyx + 31.32); return frac((p.x + p.y) * p.z); }
float jdNoise(float3 p)
{
    float3 i = floor(p), f = frac(p); f = f * f * (3 - 2 * f);
    float4 a = float4(jdHash(i), jdHash(i + float3(1,0,0)), jdHash(i + float3(0,1,0)), jdHash(i + float3(1,1,0)));
    float4 b = float4(jdHash(i + float3(0,0,1)), jdHash(i + float3(1,0,1)), jdHash(i + float3(0,1,1)), jdHash(i + float3(1,1,1)));
    float4 c = lerp(a, b, f.z); float2 d = lerp(c.xy, c.zw, f.y); return lerp(d.x, d.y, f.x);
}
float jdFbm(float3 p) { return (jdNoise(p) * 0.5 + jdNoise(p * 2.03 + 11.7) * 0.25 + jdNoise(p * 4.01 + 5.3) * 0.125) / 0.875; }
float3 jdLit(float3 albedo, float3 n) { return albedo * (_JDSunColor.rgb * saturate(dot(n, _JDSunDir.xyz)) + _JDSky.rgb); }
#endif

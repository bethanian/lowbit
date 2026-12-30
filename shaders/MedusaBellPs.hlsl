// Tissue is additive: tone is how much membrane the ray grazes.
float4 Main(float4 pos : SV_Position, float3 normal : N, float2 uv : UV, nointerpolation float light : L) : SV_Target
{
    float3 n = normalize(normal);
    float rim = 1 - abs(n.z), v = uv.y;
    float film = 0.035 + 0.62 * pow(rim, 2.6);
    float top = 0.13 * saturate(n.y * 0.7 + n.x * 0.45) * smoothstep(0, 0.4, v);
    float canal = pow(abs(cos(uv.x * 8)), 60) * smoothstep(0.30, 0.55, v) * 0.22;
    float fork = pow(abs(cos(uv.x * 8 + (v - 0.6) * 5 * sign(sin(uv.x * 16)))), 70) * smoothstep(0.6, 0.72, v) * 0.16;
    float hem = smoothstep(0.90, 0.985, v) * 0.42;

    // Four horseshoe gonads, the moon jelly's signature.
    float2 q = v * float2(cos(uv.x), sin(uv.x));
    q = abs(q.x) > abs(q.y) ? float2(abs(q.x), q.y) : float2(abs(q.y), q.x);
    float loop = abs(length((q - float2(0.265, 0)) * float2(1, 0.9)) - 0.115);
    float organ = smoothstep(0.050, 0.012, loop) * smoothstep(0.10, 0.17, q.x);
    float tone = (film + top + canal + fork + hem + organ * 0.22) * light;
    return float4(tone * Gain, organ * 0.40 * light, 0, 0);
}

struct Animal { float3 at; float size; float phase; float rate; float2 lean; float light; };

Animal Pick(uint i)
{
    static const float4 Place[6] =
    {
        float4(-0.40, 0.26, 0, 0.60), float4(1.02, 0.50, 2, 0.17), float4(1.36, -0.30, 3, 0.115),
        float4(0.62, -0.52, 4, 0.07), float4(-1.42, -0.42, 4, 0.085), float4(0.42, 0.74, 5, 0.05)
    };
    Animal a;
    float t = Time * (i ? 0.021 : 0.03) + i * 2.4;
    a.at = Place[i].xyz;
    a.at.x *= Aspect / 1.7778;
    a.at.xy += float2(sin(t) * 0.06, sin(t * 1.7 + 1) * 0.045);
    a.size = Place[i].w;
    a.rate = 0.62 + 0.13 * i;
    a.phase = Time * a.rate + i * 1.9;
    a.lean = float2(-0.36 + 0.10 * sin(t * 1.3), -0.50 + 0.10 * cos(t));
    if (i & 1) a.lean.x = 0.30 + 0.1 * sin(t);
    a.lean += Cursor * float2(0.10, -0.08) / (1 + a.at.z);
    a.at.xy += Cursor * 0.025 / (1 + a.at.z);
    a.light = 1 / (1 + a.at.z * 0.28);
    return a;
}

// Quick squeeze, slow bloom.
float Squeeze(float phase)
{
    float f = frac(phase / Tau * 1.6);
    return f < 0.3 ? smoothstep(0, 0.3, f) : 1 - smoothstep(0.3, 1, f);
}

float3 Bell(float u, float v, float phase)
{
    float c = Squeeze(phase - v * 0.55);
    float a = v * 1.86;
    float r = pow(max(sin(min(a, 1.5708)), 0), 0.86) * (1 - 0.32 * smoothstep(1.5, 1.86, a));
    float y = 0.80 * cos(a) + 0.10 * c;
    r *= 1 - 0.24 * c * v * v;
    float lap = abs(sin(u * 8));
    y -= 0.055 * lap * pow(v, 7);
    r *= 1 + 0.022 * cos(u * 16) * v * v;
    return float3(r * cos(u), y, r * sin(u));
}

float3 Pose(float3 p, Animal a)
{
    p.xz = mul(Turn(a.phase * 0.06 + a.size * 9), p.xz);
    p.yz = mul(Turn(a.lean.y), p.yz);
    p.xy = mul(Turn(a.lean.x), p.xy);
    return p;
}

float4 Project(float3 p, Animal a)
{
    float w = 1 - p.z * 0.16;
    float2 s = a.at.xy + p.xy * a.size / w;
    return float4(s.x / Aspect, s.y, 0.5, 1);
}

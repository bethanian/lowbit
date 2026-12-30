// Prepended to every shader by build.rs.
cbuffer Frame : register(b0)
{
    float2 Size;      // scene target, in texels
    float2 ArtSize;   // dithered output, in art pixels
    float Time;
    float Aspect;
    float2 Cursor;    // eased, -1..1
    float Kernel;
    float Amount;
    float Levels;
    float Gain;
    float4 Ramp[8];
    float4 Accent;
};

static const float Tau = 6.2831853;

float Hash(float2 p)
{
    float3 q = frac(p.xyx * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return frac((q.x + q.y) * q.z);
}

float Hash1(float n) { return Hash(float2(n, n * 1.37 + 7.1)); }

float2x2 Turn(float a)
{
    float s, c;
    sincos(a, s, c);
    return float2x2(c, -s, s, c);
}

float Noise(float2 p)
{
    float2 i = floor(p), f = p - i;
    f = f * f * (3 - 2 * f);
    return lerp(lerp(Hash(i), Hash(i + float2(1, 0)), f.x),
                lerp(Hash(i + float2(0, 1)), Hash(i + 1), f.x), f.y);
}

float Fbm(float2 p, int octaves)
{
    float sum = 0, amp = 0.5;
    for (int i = 0; i < octaves; i++)
    {
        sum += amp * Noise(p);
        p = mul(float2x2(1.6, 1.2, -1.2, 1.6), p) + 17.3;
        amp *= 0.5;
    }
    return sum;
}

// x: tone, y: accent, zw: how far the dither lattice has travelled, so pattern moves with the world.
float4 Emit(float tone, float accent, float2 lattice)
{
    return float4(saturate(tone * Gain), saturate(accent), (((int2)round(lattice)) & 63) / 255.0);
}

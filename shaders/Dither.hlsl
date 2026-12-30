Texture2D<float4> Scene : register(t0);
Texture2D<float> BlueNoise : register(t1);
SamplerState Linear : register(s0);

float Bayer(uint2 p, uint bits)
{
    uint value = 0, x = p.x ^ p.y, y = p.y;
    for (uint i = 0; i < bits; i++)
    {
        value = (value << 2) | (((x >> i) & 1) << 1) | ((y >> i) & 1);
    }
    return (value + 0.5) / (float)(1u << (2 * bits));
}

float Threshold(int2 p, int kernel)
{
    uint2 u = (uint2)(p & 63);
    if (kernel == 0) return Bayer(u, 2);
    if (kernel == 1) return Bayer(u, 3);
    if (kernel == 2) return BlueNoise.Load(int3(u, 0)) * 0.992 + 0.004;
    if (kernel == 3)
    {
        // Clustered dot on a 45 degree screen, 8px period.
        float2 c = cos((u + 0.5) * Tau / 8);
        return clamp(0.5 - 0.25 * (c.x + c.y) + (Bayer(u, 2) - 0.5) * 0.06, 0.01, 0.99);
    }
    // Engraver's hatch: strokes swell with tone, nicked by a fine lattice so ends taper.
    float stroke = abs(frac((u.x + u.y * 2 + 0.5) / 8.0) * 2 - 1);
    return clamp(lerp(stroke, Bayer(u, 3), 0.3), 0.01, 0.99);
}

// 5x7 glyphs of rising ink, packed top row first.
static const uint2 Glyphs[8] =
{
    uint2(0x00000000, 0x000), uint2(0x00000000, 0x006), uint2(0x000C6000, 0x006), uint2(0x000F8000, 0x000),
    uint2(0x084F9080, 0x000), uint2(0x0AEFBAA0, 0x000), uint2(0x15F52BEA, 0x000), uint2(0x3FFFFFFF, 0x01F)
};

float Glyph(int2 px, out int2 cell)
{
    cell = px / int2(6, 8);
    int2 q = px - cell * int2(6, 8);
    float tone = Scene.SampleLevel(Linear, (cell * float2(6, 8) + float2(3, 4)) / ArtSize, 0).x;
    uint index = (uint)min(7, tone * 7.99);
    uint bit = (uint)(q.y * 5 + q.x);
    uint2 g = Glyphs[index];
    uint on = bit < 30 ? (g.x >> bit) & 1 : (g.y >> (bit - 30)) & 1;
    return (q.x < 5 && q.y < 7) ? on : 0;
}

float4 Main(float4 pos : SV_Position) : SV_Target
{
    int2 px = (int2)pos.xy;
    float2 uv = pos.xy / ArtSize;
    float4 s = Scene.SampleLevel(Linear, uv, 0);
    int kernel = (int)Kernel;

    if (kernel == 5)
    {
        int2 cell;
        float on = Glyph(px, cell);
        float2 at = (cell * float2(6, 8) + float2(3, 4)) / ArtSize;
        float4 c = Scene.SampleLevel(Linear, at, 0);
        if (on < 0.5) return Ramp[0];
        return c.y > 0.4 ? Accent : Ramp[(int)clamp(round(c.x * (Levels - 1)), 1, Levels - 1)];
    }

    int2 lattice = (int2)round(Scene.Load(int3(uv * Size, 0)).zw * 255);
    float t = lerp(0.5, Threshold(px + lattice, kernel), Amount);
    if (s.y > t) return Accent;
    return Ramp[(int)floor(s.x * (Levels - 1) + t)];
}

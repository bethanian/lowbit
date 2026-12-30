// A night train that never arrives. Every range scrolls in whole art pixels with its own
// lattice offset: parallax without shimmer, and no raymarching at all.
static float Px;

float Ridge(float x, int octaves)
{
    float sum = 0, amp = 0.5;
    for (int i = 0; i < octaves; i++)
    {
        float n = 1 - abs(Noise(float2(x, i * 9.7 + 0.5)) * 2 - 1);
        sum += amp * n * n;
        x = x * 2.07 + 5.3; amp *= 0.48;
    }
    return sum;
}

float Pines(float x, float cell, float tall)
{
    float best = 0;
    for (int k = -1; k <= 1; k++)
    {
        float id = floor(x / cell) + k, r = Hash1(id);
        float dx = abs(x - (id + 0.2 + 0.6 * Hash1(id + 40)) * cell);
        float h = tall * (0.30 + 0.70 * r * r) * (0.12 + 1.1 * smoothstep(0.25, 0.75, Noise(float2(id * 0.16, 3))));
        float taper = saturate(1 - dx / (h * 0.19));
        best = max(best, h * taper - (frac(taper * 5) * 0.11 * h) * (taper < 0.95));
    }
    return best;
}

float4 Main(float4 pos : SV_Position) : SV_Target
{
    Px = 1 / ArtSize.y;
    float2 p = float2((pos.x / Size.x - 0.5) * Aspect, 1 - pos.y / Size.y);
    float travel = Time * 0.045;
    float lift = Cursor.y * 0.012;

    // Painted front to back, stopping at the first thing hit. Foreground forest, almost ink.
    [loop] for (int j = 1; j >= 0; j--)
    {
        float scroll = round((travel * (1.45 + j * 0.9) + Cursor.x * (0.02 + 0.02 * j)) / Px);
        float x = p.x + scroll * Px;
        float ground = (j ? 0.0 : 0.06) + (j ? 0.09 : 0.13) * Noise(float2(x * 1.6, 60 + j)) - lift * 2;
        float top = ground + Pines(x + j * 7, j ? 0.024 : 0.013, j ? 0.25 : 0.120);
        if (p.y < top)
        {
            float haze = j ? 0 : 0.15 * smoothstep(0.10, 0.0, p.y - ground + 0.02);
            return Emit((j ? 0.0 : 0.075) + haze, 0, float2(scroll, 0));
        }
    }

    float tone = 0, accent = 0;
    float2 lattice = 0;
    bool open = true;

    // Four ranges, near to far.
    [loop] for (int i = 3; i >= 0; i--)
    {
        float k = i / 3.0;
        float scroll = round((travel * lerp(0.05, 0.36, k * k) + Cursor.x * 0.02 * k) / Px);
        float x = p.x + scroll * Px;
        float baseline = lerp(0.47, 0.20, k) - lift * k;
        float freq = lerp(1.7, 1.15, k), amp = lerp(0.34, 0.33, k);
        float shape = Ridge(x * freq + i * 13.1 + 2, 6 - (i > 2)) - 0.12;
        float top = baseline + amp * shape * (0.75 + 0.5 * Noise(float2(x * 0.6, i * 5)));
        if (p.y < top)
        {
            float e = 2.5 * Px;
            float slope = (Ridge((x + e) * freq + i * 13.1 + 2, 4) - Ridge((x - e) * freq + i * 13.1 + 2, 4)) / (2 * e);
            float below = top - p.y;
            // Spurs run downhill from the crest; the moon side of each one catches.
            float2 g = float2(x * 7 + (Noise(float2(x * 5, i)) - 0.5) * below * 16, p.y * 6 + i * 9);
            float facet = smoothstep(-0.10, 0.10, Fbm(g + float2(0.10, 0.03), 5) - Fbm(g - float2(0.10, 0.03), 5) - slope * 0.035);
            float rock = lerp(0.27, 0.03, k) + facet * lerp(0.36, 0.17, k) * smoothstep(0.24, 0, below);
            float mist = smoothstep(0.03, 0.27, below + 0.05 * (Noise(float2(x * 3 + Time * 0.01, i)) - 0.5));
            tone = lerp(rock, lerp(0.50, 0.44, k), mist * 0.92);
            lattice = float2(scroll, 0);
            open = false;
            break;
        }
    }

    [branch] if (open)
    {
        // Sky: a big low moon behind slow strata.
        float2 m = p - float2(0.40 - Cursor.x * 0.004, 0.735);
        float r = length(m);
        tone = 0.05 + 0.34 * pow(saturate(1.05 - p.y), 1.7) + 0.17 * exp(-r * 4.2);
        float2 cell = floor(p / (9 * Px));
        float star = Hash(cell + 77);
        if (star > 0.945 && p.y > 0.5 && r > 0.22)
        {
            float2 at = (cell + 0.2 + 0.6 * float2(Hash(cell), Hash(cell + 5))) * 9 * Px;
            if (max(abs(p.x - at.x), abs(p.y - at.y)) < Px * 0.55) tone = 0.4 + 0.6 * frac(star * 37);
        }
        if (r < 0.128)
        {
            float z = sqrt(1 - r * r / 0.0164);
            float maria = smoothstep(0.42, 0.62, 0.62 * Fbm(m * 11 + 1.7, 3) + 0.38 * Fbm(m * 34 + 8, 3));
            tone = 0.98 - 0.36 * maria - 0.25 * (1 - z);
        }
        float strata = Fbm(float2(p.x * 1.1 + Time * 0.0035, p.y * 13), 4);
        float veil = smoothstep(0.50, 0.72, strata) * smoothstep(0.42, 0.6, p.y) * smoothstep(0.98, 0.72, p.y);
        tone = lerp(tone, 0.36 + 0.18 * exp(-r * 3), veil * 0.75);
    }

    // The viaduct.
    float run = round(travel / Px);
    float vx = p.x + run * Px, deck = 0.345 - lift;
    const float Bay = 0.150;
    float bay = floor(vx / Bay);
    float2 a = float2(vx - (bay + 0.5) * Bay, p.y - (deck - 0.085));
    bool hole = a.y > 0 ? length(a) < 0.058 : abs(a.x) < 0.058 - 0.05 * saturate(-a.y - 0.0) * 0.5;
    if (p.y < deck && !hole)
    {
        float course = frac(p.y / (5 * Px)) < 0.2 ? -0.05 : 0;
        float depthFade = smoothstep(0.05, 0.27, deck - p.y);
        float edge = a.x > 0 && a.y < 0 ? smoothstep(0.058 + 4 * Px, 0.058, a.x) : 0;
        tone = 0.09 + course + edge * 0.34 + (deck - p.y < 0.012 ? 0.34 : 0) + (abs(deck - 0.018 - p.y) < Px * 1.2 ? -0.14 : 0);
        tone = lerp(tone, 0.40, depthFade * 0.8);
        lattice = float2(run, 0);
    }

    // The train holds its place in the frame and lets the country pass.
    float front = 0.30 + 0.05 * sin(Time * 0.031), tx = front - p.x, ty = p.y - deck;
    const float Coach = 0.128;
    if (tx > -0.004 && tx < Coach * 5 + 0.104 && ty >= 0 && ty < 0.06)
    {
        bool body = false;
        float window = 0;
        if (tx < 0.10)
        {
            bool boiler = tx > 0.0 && tx < 0.068 && ty > 0.012 && ty < 0.033;
            bool cab = tx > 0.062 && tx < 0.094 && ty > 0.008 && ty < 0.045;
            bool roof = tx > 0.058 && tx < 0.098 && ty > 0.044 && ty < 0.049;
            bool stack = abs(tx - 0.012) < 0.0045 + 0.003 * step(0.046, ty) && ty < 0.051;
            bool dome = length(float2(tx - 0.038, ty - 0.032)) < 0.008;
            float wheel = min(length(float2(frac(tx / 0.021) * 0.021 - 0.0105, ty - 0.008)), 1);
            body = boiler || cab || roof || (stack && ty > 0.02) || dome || (wheel < 0.0085 && tx > 0.004 && tx < 0.094);
            window = (tx > 0.071 && tx < 0.084 && ty > 0.027 && ty < 0.038) || (tx < 0.004 && tx > -0.003 && abs(ty - 0.026) < 0.005);
        }
        else
        {
            float c = frac((tx - 0.10) / Coach) * Coach, id = floor((tx - 0.10) / Coach);
            body = c > 0.005 && c < Coach - 0.003 && ty > 0.009 && ty < 0.040 - 0.006 * step(Coach - 0.008, c);
            body = body || (ty < 0.012 && ty > 0.009);
            float bogie = min(abs(c - 0.022), abs(c - Coach + 0.022));
            body = body || (abs(bogie - 0.007) < 0.0055 && ty < 0.010);
            float w = frac((c - 0.012) / 0.0135);
            float wid = floor((c - 0.012) / 0.0135);
            window = c > 0.012 && c < Coach - 0.010 && w > 0.22 && w < 0.80 && ty > 0.022 && ty < 0.032 && Hash1(wid + id * 17) > 0.22;
        }
        if (body) { tone = ty > 0.037 ? 0.42 : 0.03; accent = 0; }
        if (window) { accent = 1; tone = 1; }
        lattice = 0;
    }
    // Light spilled on the parapet below the coaches.
    if (ty < 0 && ty > -0.013 && tx > 0.10 && tx < Coach * 5 + 0.10) accent = 0.42;

    // Steam: rises, tears, and is left behind.
    float age = tx - 0.012;
    if (age > -0.02 && age < 1.5)
    {
        float centre = 0.058 + 0.10 * (1 - exp(-max(age, 0) * 3.2)), wide = 0.010 + 0.075 * (1 - exp(-max(age, 0) * 2.4));
        float puff = Fbm(float2((p.x + travel * 1.0) * 15, ty * 17 - Time * 0.12), 4);
        float body = 1 - abs(ty - centre - (puff - 0.5) * wide) / wide;
        float steam = smoothstep(0.35, 0.85, body * 0.75 + puff * 0.62) * smoothstep(1.35, 0.1, age) * smoothstep(-0.012, 0.01, age);
        if (accent < 0.9) tone = lerp(tone, 0.58 + 0.42 * smoothstep(-0.2, 0.8, (ty - centre) / wide + puff - 0.4), saturate(steam) * 0.92);
    }

    return Emit(tone, accent, lattice);
}

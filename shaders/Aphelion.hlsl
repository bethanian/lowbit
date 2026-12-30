// Schwarzschild geodesics, integrated per art pixel. Units: horizon radius = 1.
static const float DiscIn = 2.7, DiscOut = 11.5, Bound = 12.5;

float Streaks(float r, float angle)
{
    // Value noise that wraps in angle; long along the orbit, fine across it.
    float sum = 0, amp = 0.56, rings = 1.7, spokes = 5;
    for (int o = 0; o < 4; o++)
    {
        float2 p = float2(r * rings, frac(angle / Tau) * spokes), i = floor(p), f = p - i;
        f = f * f * (3 - 2 * f);
        float y1 = fmod(i.y + 1, spokes);
        float a = lerp(Hash(float2(i.x, i.y) + o * 31), Hash(float2(i.x + 1, i.y) + o * 31), f.x);
        float b = lerp(Hash(float2(i.x, y1) + o * 31), Hash(float2(i.x + 1, y1) + o * 31), f.x);
        sum += amp * lerp(a, b, f.y);
        amp *= 0.55; rings *= 2.1; spokes *= 2;
    }
    return sum;
}

float Gas(float3 p, float r)
{
    // Two overlapping generations of the same flow, so shear never winds up over hours.
    const float Life = 90;
    float angle = atan2(p.z, p.x), w = 1.5 * pow(r, -1.5);
    float a = frac(Time / Life), b = frac(a + 0.5);
    float n = lerp(Streaks(r + 40, angle + w * (b - 0.5) * Life), Streaks(r, angle + w * (a - 0.5) * Life), 1 - abs(2 * a - 1));
    return smoothstep(0.26, 0.74, n);
}

float Stars(float3 d)
{
    float2 p = float2(atan2(d.z, d.x) * 34, d.y * 40), i = floor(p);
    float h = Hash(i);
    float2 at = 0.2 + 0.6 * float2(Hash(i + 3.7), Hash(i + 9.1));
    float px = 34.0 / Size.y;
    return h > 0.84 ? smoothstep(px * 1.0, px * 0.45, length((p - i - at) * float2(sqrt(1 - d.y * d.y), 0.85))) * lerp(0.35, 1, frac(h * 91)) : 0;
}

float4 Main(float4 pos : SV_Position) : SV_Target
{
    float2 screen = (pos.xy / Size * 2 - 1) * float2(Aspect, -1);
    float2 p = mul(Turn(0.30 + 0.03 * sin(Time * 0.021)), screen - float2(0.40, 0.08));

    float yaw = Time * 0.006 + Cursor.x * 0.10;
    float pitch = 0.135 + 0.035 * sin(Time * 0.027) + Cursor.y * 0.05;
    float3 eye = 17 * float3(cos(pitch) * sin(yaw), sin(pitch), cos(pitch) * cos(yaw));
    float3 fwd = -normalize(eye), right = normalize(cross(fwd, float3(0, 1, 0))), up = cross(right, fwd);
    float3 dir = normalize(p.x * right + p.y * up + 2.35 * fwd);

    float tone = 0, heat = 0, through = 1, nearest = 99;
    float b = dot(eye, dir), c = dot(eye, eye) - Bound * Bound, disc = b * b - c;
    bool captured = false;

    if (disc > 0)
    {
        float3 x = eye + dir * (-b - sqrt(disc));
        float3 h = cross(x, dir);
        float h2 = dot(h, h);
        [loop] for (int i = 0; i < 96; i++)
        {
            float r = length(x), r2 = r * r;
            nearest = min(nearest, r);
            if (r < 1.02) { captured = true; break; }
            if (r > Bound + 0.1 || through < 0.03) break;
            float step = clamp(0.11 * (r - 0.55), 0.05, 0.9);
            float3 last = x;
            dir += -1.5 * h2 * x / (r2 * r2 * r) * step;
            x += dir * step;
            if (last.y * x.y < 0)
            {
                float3 hit = lerp(last, x, last.y / (last.y - x.y));
                float d = length(hit);
                if (d > DiscIn && d < DiscOut)
                {
                    float gas = Gas(hit, d);
                    float body = smoothstep(DiscIn, DiscIn + 0.35, d) * smoothstep(DiscOut, 5.5, d);
                    float3 orbit = normalize(float3(-hit.z, 0, hit.x));
                    float beam = pow(saturate(1 + 0.62 * dot(orbit, -normalize(dir)) * sqrt(DiscIn / d) * 1.5), 2.2);
                    float glow = body * (0.22 + 1.1 * gas) * beam * pow(DiscIn / d, 0.85) * 1.25;
                    float opacity = saturate(body * (0.35 + gas));
                    tone += through * glow;
                    heat += through * smoothstep(5.4, 2.8, d) * smoothstep(0.35, 1.2, glow) * 0.85;
                    through *= 1 - opacity * 0.9;
                }
            }
        }
    }
    if (!captured) tone += through * Stars(normalize(dir));
    // The photon ring, held a hair wider than a pixel so it survives quantisation.
    tone += through * smoothstep(0.16, 0.0, abs(nearest - 1.56)) * 0.8 * !captured;

    // A dead moon in the foreground gives the disc its scale.
    float2 moon = float2(-Aspect + 0.24, -0.86) + Cursor * float2(-0.02, 0.012);
    float2 m = (screen - moon) / 0.62;
    float mm = dot(m, m);
    if (mm < 1)
    {
        float3 n = float3(m, sqrt(1 - mm));
        float lit = saturate(dot(n, normalize(float3(0.80, 0.52, -0.42))));
        float rough = Fbm(n.xy / (0.55 + n.z) * 5 + 3, 4);
        tone = pow(lit, 0.8) * (0.55 + 0.9 * rough);
        heat = 0;
    }
    return Emit(1 - exp(-tone * 1.5), heat, 0);
}

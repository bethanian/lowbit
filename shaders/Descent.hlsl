// An endless isometric stairwell. The camera moves in whole art pixels and the dither
// lattice moves with it, so masonry holds perfectly still while the well scrolls past.
static const float Reach = 11, Drop = 6, Lap = 12, Width = 1.5, View = 7.4;
static const float Run = Reach - Width, Slope = Drop / (2 * Run);
static const float3 Right = float3(0.7071068, 0, -0.7071068), Up = float3(-0.3535534, 0.8660254, -0.3535534);

float Arch(float2 p, float halfWidth, float height)
{
    p.x = abs(p.x);
    float shaft = max(p.x - halfWidth, max(p.y - height, -p.y));
    float2 q = p - float2(0, height);
    return p.y > height ? length(q) - halfWidth : shaft;
}

float Flight(float y, float s, float line0, float slope)
{
    // Level landings at the corner and at both ends.
    s = sign(s) * clamp(abs(s) - Width, 0, Run);
    float stepped = line0 + slope * (floor(s * 2) + 0.5) * 0.5;
    float smoothLine = line0 + slope * s;
    float lap = Lap * round((y - smoothLine) / Lap);
    return max(y - lap - stepped, smoothLine - 0.85 - (y - lap));
}

float Wall(float s, float y, float depth)
{
    float floorId = floor(y / 6), bay = floor(s / 3.7);
    float2 q = float2(s - (bay + 0.5) * 3.7, y - floorId * 6);
    float h = Hash(float2(bay + 50, (floorId - 3 * floor(floorId / 3)) + 11));
    float plane = depth;
    float opening = h < 0.55 ? Arch(q - float2(0, 0.9), 0.95, 2.6)
                  : h < 0.8 ? min(Arch(q - float2(-0.62, 1.7), 0.36, 1.7), Arch(q - float2(0.62, 1.7), 0.36, 1.7))
                  : length(q - float2(0, 3.0)) - 0.85;
    float d = max(plane, -max(opening, -(depth + (h < 0.55 ? 2.6 : 1.1))));
    float trim = max(depth - 0.13, opening - 0.24);
    d = min(d, max(trim, -opening));
    float pier = max(abs(abs(q.x) - 1.85) - 0.24, depth - 0.34);
    float course = max(abs(q.y - 5.6) - 0.16, depth - 0.46);
    return min(d, min(pier, course));
}

float Map(float3 p)
{
    bool left = p.z > p.x;
    float s = left ? -p.z : p.x, depth = min(p.x, p.z);
    float d = Wall(s, p.y, depth);
    if (depth < Width + 1.5)
    {
        float a = Flight(p.y, s, -Drop * 0.5, -Slope);
        float b = Flight(p.y, s, -Drop * 1.5, Slope);
        float stair = max(min(a, b), max(depth - Width, abs(s) - Reach - Width));
        d = min(d, stair);
    }
    // A balcony every second lap, short enough never to hide the wanderer.
    float3 q = p;
    q.y -= 2 * Lap * round((p.y + 4) / (2 * Lap)) - 4;
    float span = max(abs(q.z - 8.6) - 0.75, max(q.y, -q.y - 2.6));
    float2 under = float2(frac(p.x / 4.4) * 4.4 - 2.2, q.y + 2.7);
    span = max(span, -(length(under / float2(1, 1.05)) - 1.85));
    span = min(span, max(abs(abs(q.z - 8.6) - 0.68) - 0.09, abs(q.y - 0.16) - 0.18));
    return min(d, max(span, p.x - 2.6));
}

float3 Normal(float3 p)
{
    const float2 e = float2(0.012, -0.012);
    return normalize(e.xyy * Map(p + e.xyy) + e.yyx * Map(p + e.yyx) + e.yxy * Map(p + e.yxy) + e.xxx * Map(p + e.xxx));
}

float Shadow(float3 p, float3 l)
{
    float t = 0.12, open = 1;
    [loop] for (int i = 0; i < 28 && t < 14; i++)
    {
        float d = Map(p + l * t);
        if (d < 0.015) return 0;
        open = min(open, 14 * d / t);
        t += max(d * 0.85, 0.09);
    }
    return saturate(open);
}

// The way down, by distance walked: two flights to a lap, 20 units each, half a unit to a tread.
static const float Trail = 40;

float3 Path(float walked, float side)
{
    float flight = floor(walked / 20), l = walked - flight * 20;
    float turn = (flight - 2 * floor(flight / 2)) > 0.5 ? -1 : 1;
    float s = turn * (l < 10 ? l - Reach : l - 9);
    float along = turn * sign(s) * clamp(abs(s) - Width, 0, Run);
    float y = -Drop * (flight + 0.5) - Slope * along;
    float lane = 1 + side;
    return s < 0 ? float3(lane, y, -s) : float3(s, y, lane);
}

// Height of the tread under a point on the path.
float Tread(float3 p)
{
    float s = p.z > p.x ? -p.z : p.x;
    s = sign(s) * clamp(abs(s) - Width, 0, Run);
    float rise = Slope * (floor(s * 2) + 0.5) * 0.5;
    float a = -Drop * 0.5 - rise, b = -Drop * 1.5 + rise;
    a += Lap * round((p.y - a) / Lap);
    b += Lap * round((p.y - b) / Lap);
    if (abs(a - p.y) > 0.3) return b;
    return abs(b - p.y) > 0.3 ? a : max(a, b);
}

float2 Flat(float3 p) { return float2(dot(p, Right), dot(p, Up)); }

float Limb(float2 p, float2 a, float2 b, float r)
{
    float2 ab = b - a, ap = p - a;
    return length(ap - ab * saturate(dot(ap, ab) / max(dot(ab, ab), 1e-5))) - r;
}

// Two bones from a to b; the joint bends towards `bend`.
float Bones(float2 p, float2 a, float2 b, float bone, float bend, float r)
{
    float2 d = b - a;
    float l = max(length(d), 1e-4);
    b = a + d * min(1, bone * 1.98 / l);
    float h = sqrt(max(bone * bone - 0.25 * min(l * l, bone * bone * 3.92), 0));
    float2 joint = (a + b) * 0.5 + float2(-d.y, d.x) / l * h * bend;
    return min(Limb(p, a, joint, r), Limb(p, joint, b, r * 0.92));
}

// A foot stays put for most of its cycle, then lifts, reaches past the edge and drops a tread.
float2 Foot(float walked, float offset, float side, out float swing)
{
    float c = (walked * 2 - offset) * 0.5, i = floor(c), u = c - i;
    float from = (2 * i + offset + 0.5) * 0.5;
    float w = saturate((u - 0.54) / 0.46);
    swing = sin(w * 3.14159);
    float3 a = Path(from, side), b = Path(from + 1, side);
    a.y = Tread(a); b.y = Tread(b);
    float3 at = Path(from + smoothstep(0, 1, w), side);
    at.y = lerp(a.y, b.y, smoothstep(0.35, 1, w)) + 0.17 * swing * (1 - 0.35 * w);
    return Flat(at);
}

struct Wanderer { float body; float glass; float cage; };

Wanderer Stick(float2 p, float walked, float face)
{
    const float R = 0.036;
    float beat = walked * 2;                      // one footfall per unit
    float drop = cos(frac(beat - 0.10) * Tau);    // heaviest just after each foot lands
    float stride = sin(beat * 3.14159);

    float2 ground = Flat(Path(walked, 0));
    float2 hip = ground + float2(0.02 * face, 0.545 - 0.030 * drop);
    float2 neck = hip + float2((0.075 + 0.012 * drop) * face, 0.42 - 0.008 * drop);
    float2 head = neck + float2((0.035 + 0.014 * drop) * face, 0.150);
    float sa, sb;
    float2 near = Foot(walked, 0, 0.07, sa), far = Foot(walked, 1, -0.07, sb);
    near.y += R; far.y += R;

    Wanderer o;
    float d = length(p - head) - 0.118;
    d = min(d, Limb(p, hip, neck, R * 1.1));
    d = min(d, Bones(p, hip, near, 0.300, face, R));
    d = min(d, Bones(p, hip, far, 0.300, face, R));
    d = min(d, Limb(p, near, near + float2(0.085 * face, 0.035 * sa - 0.012), R * 0.9));
    d = min(d, Limb(p, far, far + float2(0.085 * face, 0.035 * sb - 0.012), R * 0.9));

    // Free arm swings against the legs; the other carries the lantern out in front.
    float2 shoulder = neck - float2(0, 0.05);
    float2 hand = shoulder + float2((-0.05 - 0.17 * stride) * face, -0.33 + 0.06 * abs(stride));
    d = min(d, Bones(p, shoulder, hand, 0.185, -face, R * 0.9));
    float2 grip = shoulder + float2(0.315 * face, -0.055 - 0.018 * drop + 0.012 * stride);
    d = min(d, Bones(p, shoulder, grip, 0.180, -face, R * 0.9));

    // The lantern hangs from the grip and lags a quarter beat behind the body.
    float swing = 0.20 * sin(beat * 3.14159 - 0.9) + 0.07 * sin(beat * Tau - 1.4);
    float2 q = mul(Turn(swing), p - grip);
    o.cage = min(Limb(q, 0, float2(0, -0.09), 0.012), min(Limb(q, float2(-0.055, -0.10), float2(0.055, -0.10), 0.016),
                 Limb(q, float2(-0.050, -0.265), float2(0.050, -0.265), 0.016)));
    float2 box = abs(q - float2(0, -0.182)) - float2(0.052, 0.066);
    o.glass = max(box.x, box.y);
    o.body = d;
    return o;
}

float4 Main(float4 pos : SV_Position) : SV_Target
{
    float3 fwd = -float3(0.6123724, 0.5, 0.6123724);
    float3 right = Right, up = Up;
    float2 screen = (pos.xy / Size * 2 - 1) * float2(Aspect, -1);

    float walked = frac(Time / 76) * Trail, flight = floor(walked / 20), into = walked - flight * 20;
    // He faces the way he walks, and swings round through the camera at each landing.
    float way = flight > 0.5 ? -1 : 1;
    float face = way * clamp(min(into, 20 - into) * 4, 0, 1);
    float3 feet = Path(walked, 0);
    float y = feet.y, s = feet.z > feet.x ? -feet.z : feet.x;

    float unit = 2 * View / ArtSize.y;
    float drop = round((y - 0.6) * up.y / unit), pan = round((s * 0.7071 * 0.35 + Cursor.x * 0.5) / unit);
    drop += round(Cursor.y * 0.35 / unit);
    float3 focus = up * (drop * unit) + right * (pan * unit);
    float3 ro = focus + (screen.x * right + screen.y * up) * View - fwd * 34;
    float t = 0;

    float flicker = 0.94 + 0.06 * Noise(float2(Time * 5, 3));
    float3 ahead = s < 0 ? float3(0, 0, -way) : float3(way, 0, 0);
    float3 lamp = feet + ahead * 0.38 * abs(face) + float3(0.12, 0.72, 0.12);

    float d = 0;
    [loop] for (int i = 0; i < 110; i++)
    {
        d = Map(ro + fwd * t);
        if (d < 0.012 || t > 90) break;
        t += d * 0.86;
    }
    float3 p = ro + fwd * t, n = Normal(p);
    float3 moon = normalize(float3(0.62, 0.86, 0.20));
    float lit = saturate(dot(n, moon));
    if (lit > 0) lit *= Shadow(p + n * 0.03, moon);
    float ao = saturate(0.35 + Map(p + n * 0.55) / 0.55 * 0.65);
    float well = smoothstep(-1.25, 0.95, screen.y);
    float grain = Hash(floor(float2(p.x + p.z, p.y * 2.0) * 1.5 + floor(p.y * 2) * 0.37)) - 0.5;
    float tone = (0.05 + 0.13 * n.y + 0.07 * n.x + 0.09 * n.z + 0.95 * lit) * ao * (1 + grain * 0.22) * lerp(0.16, 1.05, well);

    float3 toLamp = lamp - p;
    float reach2 = dot(toLamp, toLamp);
    float glow = saturate(dot(n, toLamp) / sqrt(reach2) * 0.8 + 0.25) * 2.2 / (1 + reach2 * 1.25) * ao;
    glow *= smoothstep(16, 4, reach2) * flicker;

    // The wanderer, posed in screen space but depth-tested against the well.
    float2 at = float2(dot(ro, right), dot(ro, up)), near = at - Flat(feet);
    [branch] if (abs(near.x) < 0.75 && near.y > -0.4 && near.y < 1.45 && dot(feet - ro, fwd) < t + 1.0)
    {
        Wanderer w = Stick(at, walked, face);
        float px = unit;
        // A warm edge keeps him legible when the well behind him is as dark as he is.
        if (w.body < px * 1.25) { tone = max(tone, 0.5); glow = max(glow, 0.55); }
        if (min(w.body, w.cage) < 0) { tone = 0; glow = 0; }
        if (w.glass < 0) { tone = 1; glow = w.glass < -0.030 ? 0 : 1.1; }
    }
    return Emit(tone, glow * 0.92, float2(pan, -drop));
}

#include "Jelly.hlsli"
struct Out { float4 pos : SV_Position; float2 uv : UV; nointerpolation float2 kind : K; };
static const uint Threads = 72, Arms = 8, Segments = 40;

float3 Strand(uint k, float v, Animal a)
{
    bool arm = k < Arms;
    float r = Hash1(k + 3);
    float u = arm ? (k + 0.5) * Tau / Arms : k * Tau / (Threads - Arms);
    float3 root = arm ? float3(0.13 * cos(u), 0.34, 0.13 * sin(u)) : Bell(u, 0.985, a.phase);
    float len = arm ? 2.3 + 0.6 * r : 1.7 + 2.4 * r * r;
    // Each point remembers where the bell was: the wave runs down the strand.
    float lag = a.phase * 1.6 - v * (arm ? 4.2 : 5.5);
    float sway = v * (arm ? 0.17 : 0.24);
    float3 p = root;
    p.y -= len * v * (1 - 0.06 * Squeeze(a.phase - v));
    p.xz *= 1 - (arm ? -0.5 : 0.42) * smoothstep(0, 0.8, v);
    p.x += sway * sin(lag + r * 1.6) + 0.42 * v * v * sin(Time * 0.11 + a.size * 7);
    p.z += sway * cos(lag * 0.83 + r * 4);
    if (arm) p.xz += 0.045 * float2(sin(v * 46 + k * 2 - a.phase), cos(v * 39 + k)) * smoothstep(0, 0.15, v) * (1 - v * 0.5);
    p.x -= Cursor.x * 0.30 * v * v;
    return p;
}

Out Main(uint id : SV_VertexID, uint inst : SV_InstanceID)
{
    Animal a = Pick(inst / Threads);
    uint k = inst % Threads;
    float v = (id / 2) / (float)Segments, side = (id & 1) ? 1 : -1;
    float4 p = Project(Pose(Strand(k, v, a), a), a), q = Project(Pose(Strand(k, v + 0.01, a), a), a);
    float2 dir = (q.xy - p.xy) * float2(Aspect, 1);
    dir = normalize(dir + 1e-5);
    bool arm = k < Arms;
    float wide = arm ? 0.085 * a.size * (1 - v) * (0.75 + 0.35 * sin(v * 60 + k)) : 0.006 * a.size;
    wide = max(wide, 0.85 / Size.y);
    p.xy += float2(-dir.y / Aspect, dir.x) * wide * side;
    Out o;
    o.pos = p;
    o.uv = float2(side, v);
    float solid = arm ? 0.50 : 0.32 + 0.25 * Hash1(k + 9);
    o.kind = float2(solid * a.light * (arm ? 1 : saturate(a.size * 3.2 + 0.1)), arm);
    return o;
}

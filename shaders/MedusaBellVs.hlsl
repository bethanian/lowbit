#include "Jelly.hlsli"
struct Out { float4 pos : SV_Position; float3 normal : N; float2 uv : UV; nointerpolation float light : L; };
static const uint Around = 96, Down = 28;
static const uint2 Corner[6] = { uint2(0, 0), uint2(1, 0), uint2(0, 1), uint2(0, 1), uint2(1, 0), uint2(1, 1) };

Out Main(uint id : SV_VertexID, uint inst : SV_InstanceID)
{
    Animal a = Pick(inst);
    uint quad = id / 6;
    uint2 g = uint2(quad % Around, quad / Around) + Corner[id % 6];
    float u = g.x * Tau / Around, v = max(g.y / (float)Down, 0.004);
    float3 p = Bell(u, v, a.phase);
    float3 du = Bell(u + 0.02, v, a.phase) - p, dv = Bell(u, v + 0.01, a.phase) - p;
    Out o;
    o.normal = Pose(normalize(cross(dv, du)), a);
    o.pos = Project(Pose(p, a), a);
    o.uv = float2(u, v);
    o.light = a.light;
    return o;
}

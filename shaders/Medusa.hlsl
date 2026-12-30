// Backdrop only: the animals are procedural geometry, see MedusaBell and MedusaThread.
float4 Main(float4 pos : SV_Position) : SV_Target
{
    float2 p = (pos.xy / Size * 2 - 1) * float2(Aspect, -1);
    float2 q = p - float2(0.9, 2.3);
    float angle = atan2(q.x, -q.y);
    float shafts = Noise(float2(angle * 9 + Time * 0.013, 1)) * 0.6 + Noise(float2(angle * 19 - Time * 0.02, 5)) * 0.4;
    float tone = 0.30 * smoothstep(-0.9, 1.6, p.y + 0.35 * p.x) * (0.35 + shafts);
    return Emit(tone * tone * 1.7, 0, 0);
}

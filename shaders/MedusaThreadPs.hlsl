float4 Main(float4 pos : SV_Position, float2 uv : UV, nointerpolation float2 kind : K) : SV_Target
{
    float edge = kind.y > 0.5 ? 0.35 + 0.65 * pow(abs(uv.x), 3) : 1;
    return float4(kind.x * edge * pow(1 - uv.y, 1.15) * Gain, 0, 0, 0);
}

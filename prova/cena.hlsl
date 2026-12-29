// Os shaders da prova. Nossos, sem parte de jogo nenhum.
#define RAIZ "RootFlags(ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT), RootConstants(num32BitConstants=4, b0), UAV(u0), SRV(t0), DescriptorTable(SRV(t1)), " \
             "StaticSampler(s0, filter=FILTER_MIN_MAG_MIP_LINEAR)"

cbuffer Quadro : register(b0) { uint semente; float giro; uint lado; uint sobra; };
RWStructuredBuffer<uint> saida : register(u0);
StructuredBuffer<uint> cores : register(t0);
Texture2D<float4> desenho : register(t1);
SamplerState linear_ : register(s0);

[RootSignature(RAIZ)]
[numthreads(64, 1, 1)]
void Preencher(uint3 id : SV_DispatchThreadID) {
    uint x = id.x * 747796405u + semente;
    x = ((x >> ((x >> 28) + 4)) ^ x) * 277803737u;
    saida[id.x] = (x >> 22) ^ x;
}

struct V { float4 pos : SV_Position; float2 uv : UV; nointerpolation uint i : I; };

[RootSignature(RAIZ)]
V Vertice(float2 canto : CANTO, uint inst : SV_InstanceID) {
    float s = sin(giro + inst), c = cos(giro + inst);
    float2 p = mul(canto * 0.6, float2x2(c, -s, s, c)) + float2(inst * 0.5 - 0.5, inst * 0.2 - 0.2);
    V v;
    v.pos = float4(p, 0.25 + 0.25 * inst, 1);
    v.uv = canto * 0.5 + 0.5;
    v.i = inst;
    return v;
}

float4 Pixel(V v) : SV_Target {
    uint c = cores[((uint)v.pos.x / 8 + ((uint)v.pos.y / 8) * lado) & 4095];
    float3 cor = float3(c & 255, (c >> 8) & 255, (c >> 16) & 255) / 255;
    return float4(lerp(desenho.Sample(linear_, v.uv).rgb, cor, 0.35 + 0.1 * v.i), 1);
}

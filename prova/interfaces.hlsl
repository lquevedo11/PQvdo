// Os shaders do `fruki interfaces`. Nossos, sem parte de jogo nenhum.
#define RAIZ "RootConstants(num32BitConstants=1, b0), UAV(u0)"
cbuffer C : register(b0) { uint semente; };
RWStructuredBuffer<uint> saida : register(u0);

[RootSignature(RAIZ)]
[numthreads(64, 1, 1)]
void Encher(uint3 id : SV_DispatchThreadID) { saida[id.x] = (id.x + semente) * 2654435761u ^ id.x; }

struct V { float4 pos : SV_Position; float2 uv : UV; };

[RootSignature(RAIZ)]
V Vertice(uint i : SV_VertexID) {
    V v;
    v.uv = float2(i & 1, i >> 1);
    v.pos = float4(v.uv * 1.6 - 0.8, 0, 1);
    return v;
}

[RootSignature(RAIZ)]
float4 Pixel(V v) : SV_Target {
    uint x = ((uint)v.pos.x * 7 + (uint)v.pos.y * 13 + semente) & 255;
    return float4(x / 255.0, v.uv, 1);
}

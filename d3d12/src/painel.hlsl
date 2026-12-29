// O painel por cima do quadro: um retângulo com a textura já pronta, em alfa
// pré-multiplicado.
#define RAIZ "RootConstants(num32BitConstants=6, b0), DescriptorTable(SRV(t0), visibility=SHADER_VISIBILITY_PIXEL)"
cbuffer C : register(b0) { float4 onde; float2 origem; };
Texture2D<float4> painel : register(t0);

[RootSignature(RAIZ)]
float4 Vertice(uint i : SV_VertexID) : SV_Position {
    return float4(i & 1 ? onde.z : onde.x, i & 2 ? onde.w : onde.y, 0, 1);
}
[RootSignature(RAIZ)]
float4 Pixel(float4 p : SV_Position) : SV_Target { return painel.Load(int3(p.xy - origem, 0)); }

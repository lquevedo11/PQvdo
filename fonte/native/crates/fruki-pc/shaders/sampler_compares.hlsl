// Compares through one sampler (src/render/sampler_places.rs, `meet`).
//
//   dxc -T cs_6_0 -E main -Fo sampler_compares.dxil sampler_compares.hlsl
Texture2D<float> from : register(t0);
RWStructuredBuffer<float> to : register(u0);
SamplerComparisonState how : register(s0);

[numthreads(1, 1, 1)]
void main() {
    to[0] = from.SampleCmpLevelZero(how, float2(0.5, 0), 0.5);
}

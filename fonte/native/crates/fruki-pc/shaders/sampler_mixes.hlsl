// Reads through one sampler (src/render/sampler_places.rs, `meet`).
//
//   dxc -T cs_6_0 -E main -Fo sampler_mixes.dxil sampler_mixes.hlsl
Texture2D<float> from : register(t0);
RWStructuredBuffer<float> to : register(u0);
SamplerState how : register(s0);

[numthreads(1, 1, 1)]
void main() {
    to[0] = from.SampleLevel(how, float2(0.5, 0), 0);
}

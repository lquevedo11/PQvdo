// 93cbd0fbe56c13e3: a shorter program for a pass of the title that costs much, for NVIDIA's cards (src/render/renewed.rs, `SHORT`).
// By recompdev (Tequila, commit 7a1051a2; GPL-3.0-or-later; NOTICE.md). It binds what the pack's own binds.
//
// 93cbd0fbe56c13e3, compute: luminance-weighted downsample, 14x14 outputs plus a one-texel border.
cbuffer Roots : register(b0, space0) { uint4 c[2]; }
cbuffer Params : register(b128, space1) { float4 k[4096]; }
ByteAddressBuffer exposure : register(t128, space1);
Texture2D<float4> source : register(t0, space2);
SamplerState linearSampler : register(s0, space0);
RWTexture2D<float4> result : register(u0, space2);

// One plane per component so consecutive lanes use consecutive banks.
struct Tile {
    float r[256], g[256], b[256], w[256];
    void put(uint i, float4 v) { r[i] = v.r; g[i] = v.g; b[i] = v.b; w[i] = v.w; }
    float4 get(uint i) { return float4(r[i], g[i], b[i], w[i]); }
};
groupshared Tile centers, corners;

// HDR samples and reciprocals can be nonfinite. Both zeros suppress the product.
float3 scaled(float3 rgb, float factor) {
    return select(or(rgb == 0, factor == 0), 0.0, rgb * factor);
}

float4 weighted(float2 uv, float scale) {
    const float3 rgb = source.SampleLevel(linearSampler, uv, 0).rgb;
    precise float3 v = scaled(rgb, scale);
    const float luma = mad(0.0721, v.b, mad(0.2125, v.r, 0.7154 * v.g));
    const float w = rcp(mad(k[1].w, luma, 1.0));
    return float4(scaled(rgb, w), w);
}

// Keep (a+b)+c together without propagating precise into the luma FMads.
float4 squareSum(float4 a, float4 b, float4 c0, float4 d) {
    return mad(-1, -c0, a + b) + d;
}

[numthreads(16, 16, 1)]
void main(uint3 group : SV_GroupID, uint3 local : SV_GroupThreadID, uint i : SV_GroupIndex) {
    const int2 p = int2(group.xy * 14 + local.xy) - 1;
    const float scale = asfloat(exposure.Load((c[1].z & 3) << 2));
    // Integer + 1/2 cannot be zero. At a corner the zero coordinate still needs its guard.
    const float2 uv = k[1].xy * ((float2)p + 0.5);
    const float2 edge = select(p == 0, 0.0, k[1].xy * (float2)p);
    const float4 m = weighted(uv, scale), corner = weighted(edge, scale);
    centers.put(i, m);
    corners.put(i, corner);
    GroupMemoryBarrierWithGroupSync();
    if (any(local.xy - 1u >= 14u)) return;

    const float4 nw = squareSum(centers.get(i-17), m, centers.get(i-16), centers.get(i-1));
    const float4 ne = squareSum(centers.get(i-16), m, centers.get(i-15), centers.get(i+1));
    const float4 sw = squareSum(centers.get(i-1), m, centers.get(i+15), centers.get(i+16));
    const float4 se = squareSum(centers.get(i+1), m, centers.get(i+16), centers.get(i+17));
    const float4 mid = squareSum(corners.get(i+16), corner, corners.get(i+1), corners.get(i+17));

    float3 sum = scaled(nw.rgb, rcp(nw.w));
    sum = mad(ne.rgb, rcp(ne.w), sum);
    sum = mad(sw.rgb, rcp(sw.w), sum);
    sum = mad(se.rgb, rcp(se.w), sum);
    const float3 color = mad(0.125, sum, mad(0.5, scaled(mid.rgb, rcp(mid.w)), -0.0));
    const float3 valid = all(isfinite(color)) ? clamp(color, 0, 65535) : 0;
    result[p] = float4(select(valid == 0, 0.0, k[0].rgb * valid), k[0].a);
}

// 84cab312955c0693: a shorter program for a pass of the title that costs much, for NVIDIA's cards (src/render/renewed.rs, `SHORT`).
// By recompdev (Tequila, commit 7a1051a2; GPL-3.0-or-later; NOTICE.md). It binds what the pack's own binds.
//
// Two grids of luminance-weighted samples, half a texel apart.
// A 16x16 group supplies the 1-texel apron of a 14x14 output tile.
cbuffer UserData : register(b0) { uint4 ud[2]; }
cbuffer Filter : register(b128, space1) { float4 k[12]; }
ByteAddressBuffer exposure : register(t128, space1);
Texture2D<float4> ramp : register(t0, space2);
Texture2D<float4> scene : register(t1, space2);
SamplerState linearClamp : register(s0);
RWTexture2D<float4> outputImage : register(u0, space2);

float3 product(float3 a, float3 b)
{
    return select(or(a == 0.0f, b == 0.0f), 0.0f, a * b);
}

float4 weighted(float2 uv, float gain)
{
    float3 rgb = scene.SampleLevel(linearClamp, uv, 0).rgb;
    float3 c = product(gain, rgb);
    float luma = mad(0.0721f, c.b, mad(0.2125f, c.r, mad(0.7154f, c.g, -0.0f)));
    float w = 1.0f / mad(k[1].w, luma, 1.0f);
    return float4(product(w, rgb), w);
}

// Keep all eight planes contiguous in lane order. The two grids use the same
// neighbour offsets for colour and weight. The centre stays in registers.
groupshared float tile[8][256];

void put(uint plane, uint i, float4 v)
{
    tile[plane][i] = v.r;
    tile[plane + 1][i] = v.g;
    tile[plane + 2][i] = v.b;
    tile[plane + 3][i] = v.w;
}

float4 get(uint plane, uint i)
{
    return float4(tile[plane][i], tile[plane + 1][i], tile[plane + 2][i], tile[plane + 3][i]);
}

float4 box(float4 first, float4 centre, float4 third, float4 last)
{
    // Round at the same three additions for all four components.
    float4 sum = mad(-third, -1.0f, first + centre);
    return mad(-last, -1.0f, sum);
}

float3 mix3(float3 a, float3 b, float t)
{
    return mad(b - a, t, a);
}

float3 gradient(float t, float3 sampleRGB, float3 scale, float3 a, float3 b, float3 c,
                float4 shape, float offset, float pivot)
{
    a = max(k[11].x, mad(scale.x, sampleRGB.x, a));
    b = max(k[11].x, mad(scale.y, sampleRGB.y, b));
    c = max(k[11].x, mad(scale.z, sampleRGB.z, c));
    float3 mid = mad(pivot, mad(c + a, 0.5f, -b), b);
    float left = or(shape.x == 0.0f, t == 0.0f) ? 0.0f : shape.x * t;
    float right = saturate(t - shape.y);
    right = right == 0.0f ? 0.0f : right * shape.z;
    float3 lo = mix3(a, mid, saturate(shape.w + saturate(left)));
    return mix3(lo, mix3(mid, c, saturate(saturate(right) - offset)), t);
}

[numthreads(16, 16, 1)]
void main(uint3 group : SV_GroupID, uint3 tid : SV_GroupThreadID, uint i : SV_GroupIndex)
{
    int2 pixel = int2(group.xy * 14 + tid.xy) - 1;
    float2 uv = (float2(pixel) + 0.5f) * k[1].xy;
    float2 corner = select(pixel == 0, 0.0f, float2(pixel) * k[1].xy);
    float gain = exposure.Load<float>((ud[1].z & 3u) << 2);
    float4 a = weighted(uv, gain);
    float4 b = weighted(corner, gain);
    put(0, i, a);
    put(4, i, b);
    GroupMemoryBarrierWithGroupSync();
    if (any(tid.xy - 1u >= 14u)) return;

    float4 north = get(0, i - 16), west = get(0, i - 1);
    float4 east = get(0, i + 1), south = get(0, i + 16);
    float4 nw = box(get(0, i - 17), a, north, west);
    float4 ne = box(north, a, get(0, i - 15), east);
    float4 sw = box(west, a, get(0, i + 15), south);
    float4 se = box(east, a, south, get(0, i + 17));
    float4 inner = box(get(4, i + 16), b, get(4, i + 1), get(4, i + 17));
    float3 sum = product(nw.rgb, 1.0f / nw.w);
    sum = mad(ne.rgb, 1.0f / ne.w, sum);
    sum = mad(sw.rgb, 1.0f / sw.w, sum);
    sum = mad(se.rgb, 1.0f / se.w, sum);
    float3 filtered = mad(0.125f, sum, mad(0.5f, product(inner.rgb, 1.0f / inner.w), -0.0f));
    float3 rgb = select(all(isfinite(filtered)), clamp(filtered, 0.0f, 65535.0f), 0.0f);
    rgb = select(rgb == 0.0f, 0.0f, k[0].rgb * rgb);

    float3 y = gradient(uv.y, ramp.Load(int3(2, 0, 0)).rgb, float3(k[5].zw, k[6].x),
                        k[2].xyz, k[3].xyz, k[4].xyz, float4(k[5].y, k[3].w, k[5].x, k[2].w), k[4].w, k[10].z);
    float3 x = gradient(uv.x, ramp.Load(int3(3, 0, 0)).rgb, float3(k[9].w, k[10].xy),
                        k[6].yzw, k[7].yzw, k[8].yzw, float4(k[9].z, k[8].x, k[9].y, k[7].x), k[9].x, k[10].w);
    outputImage[pixel] = float4(product(product(rgb, y), x), k[0].w);
}

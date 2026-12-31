// Points that flash in what shines, brought down before NVIDIA's upscaler gets the picture (src/render/calm.rs).
//
// Compiled: dxc -T cs_6_0 -E main -Fo calm.dxil calm.hlsl
//
// For each pixel: where it was in the picture before, by how it moved. With nothing there (another depth, out of the picture) it stays as it is. Else
// the bound is `most` times the brightest of the 3x3 there. A pixel brighter than that is brought down to it, in its own colour, unless all of its
// neighbours are as bright (the light changed, no point) or it was brought down in the `release` pictures before (a light that stays).
cbuffer Constants : register(b0) {
    uint2 render;
    float2 scale;
    float most;
    // How much what was there before weighs against what is there now.
    float weight;
    // One over the exposure the picture was multiplied with.
    float light;
    float near;
    uint marks;
    uint release;
};
#define VALID 1u
#define INVERTED 2u
Texture2D<float4> colour : register(t0);
Texture2D<float4> depth : register(t1);
Texture2D<float4> vectors : register(t2);
RWTexture2D<float4> ours : register(u0);
// A word a pixel: how bright (15 bits of a half float), brought down in how many pictures in a row (3), how deep (13 of a half float).
RWTexture2D<uint> before : register(u1);
RWTexture2D<uint> after : register(u2);

bool is_number(float4 v) {
    return all((asuint(v) & 0x7f800000u) != 0x7f800000u);
}

float luma(float3 c) {
    return max(dot(c, float3(0.2126, 0.7152, 0.0722)), 0.0) * light;
}

float bright_of(uint word) {
    return f16tof32(word & 0x7fffu);
}

// Whether all 8 neighbours of `p` are brighter than `bound`.
bool all_as_bright(int2 p, int2 last, float bound) {
    bool all_are = true;
    [unroll] for (int y = -1; y <= 1; y++) {
        [unroll] for (int x = -1; x <= 1; x++) {
            if (x != 0 || y != 0) {
                float4 c = colour.Load(int3(clamp(p + int2(x, y), int2(0, 0), last), 0));
                all_are = all_are && is_number(c) && luma(c.rgb) > bound;
            }
        }
    }
    return all_are;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= render))
        return;
    int2 p = int2(id.xy), last = int2(render) - 1;
    float4 c = colour.Load(int3(p, 0));
    float d = depth.Load(int3(p, 0)).x;
    // (Compared as it is kept: its lowest bit has no room.)
    uint deep = f32tof16(saturate((marks & INVERTED) != 0u ? d : 1.0 - d)) >> 1;
    float z = f16tof32(deep << 1);
    bool sound = is_number(c);
    float l = sound ? luma(c.rgb) : 0.0;
    float kept = l;
    uint row = 0u;
    float2 moved = vectors.Load(int3(p, 0)).xy * scale;
    float2 at = float2(p) + 0.5 + moved;
    if ((marks & VALID) != 0u && sound && is_number(moved.xyxy) && all(at >= 0.0) && all(at < float2(render))) {
        int2 q = int2(at);
        uint word = before[q];
        float was = f16tof32((word >> 18) << 1);
        if (abs(z - was) <= near * max(z, was)) {
            float brightest = 0.0;
            [unroll] for (int y = -1; y <= 1; y++)
                [unroll] for (int x = -1; x <= 1; x++)
                    brightest = max(brightest, bright_of(before[clamp(q + int2(x, y), int2(0, 0), last)]));
            float bound = most * brightest;
            uint so_far = (word >> 15) & 7u;
            if (l > bound && so_far < release && !all_as_bright(p, last, bound)) {
                c.rgb *= bound / l;
                l = bound;
                row = so_far + 1u;
            }
            kept = weight * bright_of(word) + (1.0 - weight) * l;
        }
    }
    ours[p] = c;
    // (Held inside half floats: an endless one would never bound again.)
    after[p] = (f32tof16(min(kept, 65000.0)) & 0x7fffu) | (row << 15) | (deep << 18);
}
// The engine's picture and movements for AMD's FSR, without what would stay in what it keeps of earlier frames and spread there: a value that is not a
// number or endless, and light less than nothing (src/render/fsr_clean.rs). All else goes on bit for bit.
// After PengVIn's sanitize.comp (GPL-3.0), written anew.
// Compiled: dxc -T cs_6_0 -E main -Fo fsr_clean.dxil fsr_clean.hlsl
cbuffer Constants : register(b0) {
    uint2 size;
    uint2 vectors_size;
};
Texture2D<float4> color_in : register(t0);
Texture2D<float2> vectors_in : register(t1);
RWTexture2D<float4> color_out : register(u0);
RWTexture2D<float2> vectors_out : register(u1);
// So many were found since the start: points without a number for their light, points of less than none, movements without one.
RWByteAddressBuffer found : register(u0, space1);

// (By its bits: a compiler may take every number for a finite one.)
bool finite(float v) {
    return (asuint(v) & 0x7f800000u) != 0x7f800000u;
}

bool finite(float3 v) {
    return finite(v.x) && finite(v.y) && finite(v.z);
}

// The mean of what is well around it; if nothing is: as bright as can be where it was endless, else black.
float3 instead(int2 at, float3 c) {
    float3 sum = 0;
    float count = 0;
    for (int y = -1; y <= 1; ++y) {
        for (int x = -1; x <= 1; ++x) {
            int2 q = at + int2(x, y);
            if (any(q < 0) || any(q >= int2(size)))
                continue;
            float3 beside = color_in[q].rgb;
            if (finite(beside)) {
                sum += max(beside, 0);
                count += 1;
            }
        }
    }
    if (count > 0)
        return sum / count;
    uint3 bits = asuint(c);
    return float3(bits.x == 0x7f800000u ? 65504.0 : 0, bits.y == 0x7f800000u ? 65504.0 : 0, bits.z == 0x7f800000u ? 65504.0 : 0);
}

void count(uint at, bool bad) {
    uint all = WaveActiveCountBits(bad);
    if (all != 0 && WaveIsFirstLane())
        found.InterlockedAdd(at, all);
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    int2 at = int2(id.xy);
    bool endless = false, less = false, lost = false;
    if (all(id.xy < size)) {
        float4 c = color_in[at];
        endless = !finite(c.rgb);
        less = !endless && any(c.rgb < 0);
        if (endless)
            c.rgb = instead(at, c.rgb);
        else if (less)
            c.rgb = max(c.rgb, 0);
        color_out[at] = float4(c.rgb, finite(c.a) ? c.a : 1);
    }
    if (all(id.xy < vectors_size)) {
        float2 moved = vectors_in[at];
        lost = !(finite(moved.x) && finite(moved.y));
        vectors_out[at] = lost ? float2(0, 0) : moved;
    }
    count(0, endless);
    count(4, less);
    count(8, lost);
}

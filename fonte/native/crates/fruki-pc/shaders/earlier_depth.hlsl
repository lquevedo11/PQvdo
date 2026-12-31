// A frame's depth as the camera of the frame before saw it. AMD's frame generation takes a place to have been as far away in the last frame as it
// is now; the road that comes out from under a car driving on is nearer by then than the car, so it was before it, for the library, and is drawn with
// the car's back on it. What stands still was where the two cameras say; what moved otherwise by its movement keeps its depth.
// So does the shadow under a car, which has the car's movement here (shadow_motion.hlsl).
// Compiled: dxc -T cs_6_0 -E main -Fo earlier_depth.dxil earlier_depth.hlsl
cbuffer Frame : register(b0) {
    row_major float4x4 to_earlier;
    // What was drawn, the part of the movements' texture that is used, and what makes pixels of that of a movement.
    uint2 size, vectors_size;
    float2 scale;
};
Texture2D<float> depth_in : register(t0);
Texture2D<float2> vectors : register(t1);
RWTexture2D<float> depth_out : register(u0);

float2 raw(float2 uv) {
    return vectors.Load(int3(uv * float2(vectors_size), 0));
}

// In pixels of what was drawn.
float2 moves(float2 v) {
    return v * scale / float2(vectors_size) * float2(size);
}

bool stands_still(float2 uv, float depth, out float was_depth) {
    float4 was = mul(float4(uv.x * 2 - 1, 1 - uv.y * 2, depth, 1), to_earlier);
    float2 stands = (was.xy / was.w * float2(0.5, -0.5) + 0.5 - uv) * float2(size);
    was_depth = saturate(was.z / was.w);
    // (The picture itself is moved by parts of a pixel, and a movement has few digits.)
    return was.w > 0 && distance(stands, moves(raw(uv))) <= 1 + 0.06 * length(stands);
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= size))
        return;
    float depth = depth_in.Load(int3(id.xy, 0));
    float2 uv = (float2(id.xy) + 0.5) / float2(size);
    float was_depth;
    depth_out[id.xy] = stands_still(uv, depth, was_depth) ? was_depth : depth;
}

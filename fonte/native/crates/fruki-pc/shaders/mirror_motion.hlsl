// The movements that generators of pictures in between get (src/render/rr/mirrors.rs). A mirror's own is that of its surface, and what it shows does
// not go with that: it lies behind the mirror (rr_motion.hlsl). Where a place shows next to nothing but what it mirrors, it gets the movement of that.
// All other places keep the engine's, bit for bit.
// Compiled: dxc -T cs_6_0 -E main -Fo mirror_motion.dxil mirror_motion.hlsl
cbuffer Frame : register(b0) {
    // What was drawn, and what makes pixels of a movement.
    uint2 size;
    float2 scale;
    // From where a place is in this picture to where it was in the one before, if it stands still.
    row_major float4x4 to_before;
};
Texture2D<float2> vectors : register(t0);
// Of what is mirrored.
Texture2D<float2> mirrored : register(t1);
// The guides of Ray Reconstruction: colours, how much is mirrored, the way it faces and how rough it is.
Texture2D<float4> colours : register(t2);
Texture2D<float4> mirrors : register(t3);
Texture2D<float4> faces : register(t4);
Texture2D<float> depths : register(t5);
// The engine's layer of glass: the way it faces in three bytes, and its depth.
Texture2D<uint2> glass : register(t6);
RWTexture2D<float2> vectors_out : register(u0);

// A mirror is at most so rough, mirrors at least so much of the light, and so many times as much as it has colour of its own: a painted, wet or polished
// floor shows both, and a place has one movement.
static const float ROUGH = 0.1;
static const float MUCH = 0.5;
static const float TIMES = 10;
// Rougher than this or mirroring less, nothing is to be made out in it.
static const float ROUGHEST = 0.4;
static const float LEAST = 0.1;
// It is flat if it faces the same way everywhere, but for the last digit of what the engine keeps: what a curved one shows lies elsewhere than behind it.
static const float FLAT = 0.0015;
// So many pixels further than what it shows has moved in it, it still goes on.
static const float EDGE = 2;

static const uint NOTHING = 0, SOMETHING = 1, MIRROR = 2;

float light(float3 c) {
    return dot(c, float3(0.2126, 0.7152, 0.0722));
}

// What is to be made out there of what it mirrors.
uint shows(int2 at, out float4 face) {
    face = 0;
    if (any(at < 0) || any(at >= int2(size)))
        return NOTHING;
    face = faces[at];
    float much = light(mirrors[at].rgb);
    if (face.w > ROUGHEST || much < LEAST)
        return NOTHING;
    if (face.w > ROUGH || much < MUCH || much < TIMES * light(colours[at].rgb))
        return SOMETHING;
    // (Through glass one sees what is behind it as well. Nearer is more.)
    uint2 pane = glass[at];
    return (pane.x & 0xffffff) == 0 || asfloat(pane.y) < depths[at] * 0.999 ? MIRROR : SOMETHING;
}

bool same_mirror(int2 at, float3 way) {
    float4 face;
    return shows(at, face) == MIRROR && distance(face.xyz, way) <= FLAT;
}

// How what is mirrored moves is reckoned from the camera alone, as if the mirror stood still. One that a car carries, or the back of a lorry driven behind,
// shows it elsewhere: there that would be further off than the movement of the mirror itself.
bool stands_still(int2 at, float2 own) {
    float2 here = ((float2(at) + 0.5) / float2(size) - 0.5) * float2(2, -2);
    float4 was = mul(float4(here, depths[at], 1), to_before);
    float2 stands = (was.xy / was.w - here) * float2(0.5, -0.5) * float2(size);
    // (As in earlier_depth.hlsl.)
    return was.w > 0 && distance(stands, own * scale) <= 1 + 0.06 * length(stands);
}

// The places of a square look around together, one way each, or it would be a hundred reads for every one: whether the mirror goes on alike, nearby
// (bits 0 to 7, one for each way) and further off (8 to 15), and whether anything speaks against it.
static const uint SIDE = 4;
static const uint TORN = 1 << 16;
groupshared uint seen[64 / (SIDE * SIDE)];
static const int2 WAYS[8] = { int2(1, 0), int2(-1, -1), int2(0, 1), int2(1, -1), int2(-1, 0), int2(1, 1), int2(0, -1), int2(-1, 1) };

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID, uint3 within : SV_GroupThreadID) {
    uint square = within.y / SIDE * (8 / SIDE) + within.x / SIDE;
    uint which = within.y % SIDE * SIDE + within.x % SIDE;
    if (which == 0)
        seen[square] = 0;
    GroupMemoryBarrierWithGroupSync();

    int2 at = int2(id.xy);
    float2 own = vectors[at];
    float2 with = own;
    float4 face;
    if (shows(at, face) == MIRROR) {
        float2 moved = mirrored[at];
        float2 way = (moved - own) * scale;
        float far = length(way);
        if (far > 0.5 && far < 65504 && stands_still(at, own)) {
            with = moved;
            uint found = 0;
            // What is mirrored here was there in the mirror a frame ago. Where that is past the mirror's edge, or what comes from the other side would be,
            // it is the edge that has to stay whole.
            int2 there = int2(round(way * (1 + EDGE / far)));
            if (!same_mirror(at + ((within.x + within.y) % 2 == 0 ? there : -there), face.xyz))
                found = TORN;
            int near = max(4, int(size.y) / 180);
            int2 beside = at + WAYS[which % 8] * near * (which < 8 ? 1 : 4);
            float4 other;
            uint what = shows(beside, other);
            float turned = distance(face.xyz, other.xyz);
            // A curved one; or a wet street that mirrors like this only here: what goes on beside this patch would be torn from it.
            if (what != NOTHING && turned < 0.3 && (what == SOMETHING || turned > FLAT))
                found |= TORN;
            // (Where one mirrored thing ends and another begins, those on this side are alike.)
            if (what == MIRROR && turned <= FLAT && (which >= 8 || length((mirrored[beside] - moved) * scale) <= 1 + 0.25 * far))
                found |= 1u << which;
            InterlockedOr(seen[square], found);
        }
    }
    GroupMemoryBarrierWithGroupSync();

    // (A corner of a mirror has three.)
    uint all = seen[square];
    vectors_out[at] = all < TORN && countbits(all & all >> 8) >= 3 ? with : own;
}

#ifndef FRUKI_MOTOR_LIGHT_NEARBY_INCLUDED
#define FRUKI_MOTOR_LIGHT_NEARBY_INCLUDED

// For the program that gathers the indirect light over the frames (34fb51b8a0312e82), whose views and samplers these name as it does.
//
// The title looks for a point's light in the four texels of the frame before that it came from. Where none of them fits it shows this frame's few
// rays as they are; and it keeps a light for a frame or two only where that of the nearest probe is unsteady (the four bits its gathering leaves
// for each point). Leaves have both all the time, for they move, are thin, and have probes on them that do the same. By day the sky lights
// them evenly and nobody sees it; at night, by a few lamps, they flicker.
//
// the base's own, for the diffuse light alone. Leaves keep what the title finds in its four texels for `LEAVES_KEEP` frames; where it finds nothing,
// they take light of the frame before from a texel or two further on (`light_nearby`). All else, and leaves without any, take the mean of this
// frame's round the point (`light_round`).
//
// For all else that is so not in the first frame alone, but as long as the light is of `EARLY` frames or fewer: of two frames half is still this
// frame's few rays, and of three a third. A road a moving car uncovers has no more than that beside the car, and showed them as dark grain.
//
// Light from nearby is for leaves alone. The ground a wheel has just left finds some within those two texels only along the wheel's edge as it was,
// and has none further in: with it a thin ring stood where the wheel had been. (That the ring is gone so was seen in the game by pixzl, who found the
// cause as well and whose patch has the mean for all else.)

/// The kind of surface leaves are.
static const uint LEAVES = 3u;
static const int LEAVES_KEEP = 8;
/// So many frames light from nearby counts at most; the second for a point with reflections, whose own frames go by the same number.
static const int NEARBY_KEEPS = 8;
static const int NEARBY_KEEPS_MIRRORED = 4;
/// So many frames a light that is not on leaves is evened out with those round it, the last two of them less and less.
static const int EARLY = 6;

/// Light as the title mixes it: what is brighter than one counts for less.
float3 light_pressed(float3 c) { return select(c > 1.0f, sqrt(c), c); }
float3 light_released(float3 c) { return select(c > 1.0f, c * c, c); }

/// The mean of the last frame's light (pressed) in the texels round the four whose upper left one is `corner`, by depth, kind and direction as the
/// title tests them; w: of how many frames it is, 0 if there is none.
float4 light_nearby(float2 from, float2 corner, float2 texel, float2 last, uint kind, float3 N, float z, float depthScale, float depthBias, float exposure)
{
    // The four themselves first: a leaf turns, so for leaves a direction that is far from the same will do.
    static const float2 PLACES[5] = { float2(0.0f, 0.0f), float2(-2.0f, -2.0f), float2(2.0f, 2.0f), float2(2.0f, -2.0f), float2(-2.0f, 2.0f) };
    const float least = select(kind == LEAVES, 0.0f, 0.75f);
    const float invZ = 1.0f / max(9.99999975e-06f, z);
    float4 sum = 0.0f;
    float weights = 0.0f;
    for (uint i = 0u; i < 5u; ++i)
    {
        const float2 at = corner + PLACES[i];
        const float2 uv = (at + 1.0f) * texel;
        // (Gather order: the lower left, the lower right, the upper right, the upper left.)
        const float4 x = at.x + float4(0.0f, 1.0f, 1.0f, 0.0f);
        const float4 y = at.y + float4(1.0f, 1.0f, 0.0f, 0.0f);
        const float4 depths = abs(prevDepthTex.GatherRed(s0, uv));
        const uint4 meta = asuint(prevMetaTex.GatherRed(s0, uv));
        const bool4 there = and(and(and(x >= 0.0f, x < last.x), and(y >= 0.0f, y < last.y)), and(depths != 0.0f, (meta >> 6u) == kind));
        const float4 off = depths - z;
        float4 w = select(there, 1.0f - saturate(min(abs(off), abs(off + depthBias)) * invZ * depthScale), 0.0f);
        if (!any(w > 0.0f))
        {
            continue;
        }
        const float4 ex = mad(prevNormTex.GatherRed(s0, uv), 2.0f, -1.0f);
        const float4 ey = mad(prevNormTex.GatherGreen(s0, uv), 2.0f, -1.0f);
        const float4 nz = 1.0f - abs(ex) - abs(ey);
        const float4 t = saturate(-nz);
        const float4 ox = ex + select(ex >= 0.0f, -t, t);
        const float4 oy = ey + select(ey >= 0.0f, -t, t);
        const float4 alike = (ox * N.x + oy * N.y + nz * N.z) * rsqrt(ox * ox + oy * oy + nz * nz);
        const float4 dx = x - from.x;
        const float4 dy = y - from.y;
        w = select(alike >= least, w / (1.0f + dx * dx + dy * dy), 0.0f);
        const float all = w.x + w.y + w.z + w.w;
        if (all > 0.0f)
        {
            // (What is no number counts as dark here, and does not spread.)
            const float4 r = max(prevDiffTex.GatherRed(s1, uv) * exposure, 0.0f);
            const float4 g = max(prevDiffTex.GatherGreen(s1, uv) * exposure, 0.0f);
            const float4 b = max(prevDiffTex.GatherBlue(s1, uv) * exposure, 0.0f);
            sum.x += dot(w, select(r > 1.0f, sqrt(r), r));
            sum.y += dot(w, select(g > 1.0f, sqrt(g), g));
            sum.z += dot(w, select(b > 1.0f, sqrt(b), b));
            sum.w += dot(w, (float4)(meta & 15u));
            weights += all;
        }
        if (i == 0u && weights > 0.25f)
        {
            break;
        }
    }
    return weights > 0.0f ? sum / weights : 0.0f;
}

/// This frame's light (pressed) of a point whose light is of `frames` frames, with that round it of what is of its kind; `own`: the point's.
/// Leaves take what is at their depth, nine points. All else takes what lies in its plane and faces as it does: twenty-five points in the first two
/// frames, then nine, for this frame's light counts for less and the points cost most where much of the picture is new at once. `pos`: the point from the camera, as `ray` times its depth `z`; `right` and `down`: what the ray is
/// more by, a point further on.
float3 light_round(int2 pix, int2 last, uint kind, float3 N, float3 pos, float z, float3 ray, float3 right, float3 down, float2 toDepth, float3 own, float exposure,
    int frames)
{
    const bool leaves = kind == LEAVES;
    const int side = leaves || frames > 2 ? 3 : 5;
    const int apart = leaves || frames > 2 ? 2 : 3;
    const float invZ = 1.0f / max(9.99999975e-06f, z);
    float4 sum = float4(own, 1.0f);
    for (int i = 0; i < side * side; ++i)
    {
        const int2 off = apart * (int2(i % side, i / side) - side / 2);
        const int2 at = pix + off;
        if (all(off == 0) || any(at < 0) || any(at > last))
        {
            continue;
        }
        const float depth = depthTex.Load(int3(at, 0)).x;
        const uint flags = gbufMatTex.Load(int3(at, 0)).y;
        const uint low = flags & 7u;
        const uint its = (low & 3u) == 1u ? 1u : low == 2u ? 2u : (low == 3u || (flags & 64u) != 0u) ? 3u : 0u;
        if (depth == 0.0f || its != kind)
        {
            continue;
        }
        const float away = toDepth.x / ((toDepth.y + 1.0f) - depth);
        float w;
        if (leaves)
        {
            w = 1.0f - saturate(20.0f * invZ * abs(away - z));
        }
        else
        {
            // (Two hundredths of the depth out of the plane is too far, and so is a direction sixty degrees off.)
            const float3 there = away * (ray + (float)off.x * right + (float)off.y * down);
            const uint3 n8 = uint3(255.0f * gbufNormTex.Load(int3(at, 0)).xyz);
            const uint n24 = n8.x | (n8.y << 8u) | (n8.z << 16u);
            const float alike = dot(N, decode_oct(mad(0.000488400517f, float2(n24 & 4095u, (n24 >> 12u) & 4095u), -1.0f)));
            w = (1.0f - saturate(50.0f * invZ * abs(dot(N, there - pos)))) * saturate(4.0f * alike - 2.0f);
        }
        if (w > 0.0f)
        {
            sum += w * float4(light_pressed(max(curDiffTex.Load(int3(at, 0)).xyz * exposure, 0.0f)), 1.0f);
        }
    }
    return lerp(own, sum.xyz / sum.w, leaves ? 1.0f : saturate((float)(EARLY + 1 - frames) / 3.0f));
}

#ifdef FRUKI_MOTOR_LIGHT_ONCE
// In `light_round` every point reads those round it for itself, up to four textures each. Of a group of 8 by 4 points most want the same ones: 32 times
// eight are 96 places, 32 times twenty-four are 320. Here the group reads each place once into its own memory, with all that does not depend on who asks
// worked out, and every point adds up from there what it would have read: the same places in the same order, by the same sums.

/// The places a group reads for all of its points: those round it for nine points each, and for twenty-five.
static const uint PLACES_OF_NINE = 96u;
static const uint PLACES_OF_ALL = 320u;
/// The rows read at a time. (The sixteen rows for twenty-five points come in two halves, for half the memory.)
static const uint ROUND_ROWS = 8u;
/// What stands for a place that is not in the picture or has nothing in it: no kind of surface.
static const uint NOBODY = 4u;

groupshared uint round_kind[160];
groupshared float round_away[160];
groupshared float3 round_faces[160];
groupshared float3 round_light[160];

/// `light_round` for the points of a group that ask (`asks`), and `own` for the others. All of a group have to come here, for they wait for each other; its 32
/// points are one wave, so one count holds for all of them. `lane`: which of the group's points this is.
float3 light_round_once(bool asks, uint lane, int2 pix, int2 last, uint kind, float3 N, float3 pos, float z, float3 ray, float3 right, float3 down, float2 toDepth, float3 own,
    float exposure, int frames)
{
    const bool leaves = kind == LEAVES;
    const bool wide = !leaves && frames <= 2;
    const int side = wide ? 5 : 3;
    const int apart = wide ? 3 : 2;
    const uint wides = WaveActiveCountBits(asks && wide);
    const uint others = WaveActiveCountBits(asks && !wide);
    // How far round the group it reads: as far as twenty-five points go, or nine, or not at all, whichever takes the fewest places. (Each asks for eight or
    // twenty-four. It is counted as if all four textures were read of each, where a point by itself leaves two of them out for what is of another kind.)
    const uint nines = min(8u * others, PLACES_OF_NINE);
    const int reach = 24u * wides + nines > PLACES_OF_ALL ? 6 : (8u * others > PLACES_OF_NINE ? 2 : 0);
    const uint parts = reach == 6 ? 2u : (reach == 2 ? 1u : 0u);
    const uint across = 8u + 2u * (uint)reach;
    const int2 place = pix & int2(7, 3);
    const int2 from = pix - place - reach;
    const bool shares = asks && apart * (side / 2) <= reach;
    const float invZ = 1.0f / max(9.99999975e-06f, z);
    float4 sum = float4(own, 1.0f);
    int row = 0;
    for (uint part = 0u; part < parts; ++part)
    {
        for (uint n = lane; n < ROUND_ROWS * across; n += 32u)
        {
            const int2 at = from + int2(n % across, n / across + ROUND_ROWS * part);
            const float depth = depthTex.Load(int3(at, 0)).x;
            const uint flags = gbufMatTex.Load(int3(at, 0)).y;
            const uint low = flags & 7u;
            const uint its = (low & 3u) == 1u ? 1u : low == 2u ? 2u : (low == 3u || (flags & 64u) != 0u) ? 3u : 0u;
            const uint3 n8 = uint3(255.0f * gbufNormTex.Load(int3(at, 0)).xyz);
            const uint n24 = n8.x | (n8.y << 8u) | (n8.z << 16u);
            round_kind[n] = any(at < 0) || any(at > last) || depth == 0.0f ? NOBODY : its;
            round_away[n] = toDepth.x / ((toDepth.y + 1.0f) - depth);
            round_faces[n] = decode_oct(mad(0.000488400517f, float2(n24 & 4095u, (n24 >> 12u) & 4095u), -1.0f));
            round_light[n] = light_pressed(max(curDiffTex.Load(int3(at, 0)).xyz * exposure, 0.0f));
        }
        GroupMemoryBarrierWithGroupSync();
        if (shares)
        {
            // (A point's rows that lie in the lower half wait for it.)
            for (; row < side; ++row)
            {
                const int y = place.y + reach + apart * (row - side / 2) - (int)(ROUND_ROWS * part);
                if (y >= (int)ROUND_ROWS)
                {
                    break;
                }
                for (int column = 0; column < side; ++column)
                {
                    const int2 off = apart * (int2(column, row) - side / 2);
                    const uint i = across * (uint)y + (uint)(place.x + reach + off.x);
                    if (all(off == 0) || round_kind[i] != kind)
                    {
                        continue;
                    }
                    const float away = round_away[i];
                    float w;
                    if (leaves)
                    {
                        w = 1.0f - saturate(20.0f * invZ * abs(away - z));
                    }
                    else
                    {
                        const float3 there = away * (ray + (float)off.x * right + (float)off.y * down);
                        const float alike = dot(N, round_faces[i]);
                        w = (1.0f - saturate(50.0f * invZ * abs(dot(N, there - pos)))) * saturate(4.0f * alike - 2.0f);
                    }
                    if (w > 0.0f)
                    {
                        sum += w * float4(round_light[i], 1.0f);
                    }
                }
            }
        }
        // (The lower half goes where the upper one is read.)
        GroupMemoryBarrierWithGroupSync();
    }
    if (asks && !shares)
    {
        return light_round(pix, last, kind, N, pos, z, ray, right, down, toDepth, own, exposure, frames);
    }
    return lerp(own, sum.xyz / sum.w, leaves ? 1.0f : saturate((float)(EARLY + 1 - frames) / 3.0f));
}
#endif

#endif

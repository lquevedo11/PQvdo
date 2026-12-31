// SPDX-License-Identifier: GPL-3.0-or-later
// The motion of shadows that go over the ground, for AMD's frame generation (src/render/fsr_generated.rs): Classic's `shadowmotion.hlsl`, which began as
// LarpCity's `fg_shadow_motion` in the form Amelo32's larp gave it (d3b3ea8c3f). Here it reads the finished picture, looks at one place of each square of
// `each` by `each` (a pixel below is such a place), and writes movements of its own, for all of what was drawn.
//
//   dxc -T cs_6_0 -E main -D PASS=0 -Fo shadow_motion_light.dxil shadow_motion.hlsl
//   dxc -T cs_6_0 -E main -D PASS=1 -Fo shadow_motion_changes.dxil shadow_motion.hlsl
//   dxc -T cs_6_0 -E main -D PASS=2 -Fo shadow_motion_picks.dxil shadow_motion.hlsl
//   dxc -T cs_6_0 -E main -D PASS=3 -Fo shadow_motion_vectors.dxil shadow_motion.hlsl
//
// What moves is told from the light alone. Each place of the ground is followed by its own vector and its light now is
// divided by its light in the last frame: the ground's pattern is in both and falls out, and what is left is the light that
// changed. A shadow that moves by `m` over ground that moves by `own` darkens a strip before it and lights one behind it,
// and both are exactly as long as `m - own`. So along that way the quotient is a box one step long, wherever the pixel
// stands in it, and nothing on either side. The move of a body nearby whose step makes that box is the shadow's.
cbuffer Constants : register(b0) {
    int2 size;       // the part of our textures this frame uses
    float2 texel;    // one over the size of our textures
    float2 mv_scale; // a vector times it is the move, in pixels, from a pixel to its place in the last frame
    int2 drawn;      // the render size
    int each;        // so many of its pixels to one of ours, across and down
    uint inverted;   // 1: a larger depth is nearer
    uint colours;    // how the picture's are kept: 0 sRGB, 1 PQ, 2 as they are
};
// Pixels above which two places move otherwise.
static const float DIFFERENT = 1.0;
// Where a pixel is in what was drawn.
int3 drawn_at(int2 p) {
    return int3(p * each + each / 2, 0);
}
// Pixels to one of a picture 360 high: lengths given for that are as large a part of a larger one.
static const float K = max(size.y / 360.0, 1.0);
// What stands where nothing is picked: the largest half, no vector of the title's. The change of light is beside it.
static const float NOTHING = 65504.0;
// In the first texel after pass 1, beside what all of the picture's light changed by: the change of light and the depth are
// still there, and no picks.
static const float CHANGES = -65504.0;
// Below this change of light (log2) nothing is looked for.
static const float CHANGE = 0.25;
// Above this misfit a move is not taken, and what part of the strip around must have found it.
static const float LIMIT = 0.35;
static const float SHARE = 0.3;
// Below this one no other is looked for.
static const float GOOD = 0.06;
static const float STRICT = 0.25;
// Fewer places than this around are no strip.
static const float ENOUGH = 3.0;
static const float SHARED = 0.3;
static const float UNFOUND = 0.15;
// What a place counts for in it that a body or the last picture's end had hidden.
static const float SHUT = 5.0;
// Places of a step that must be in sight to find a move by them.
static const float SEEN = 2.0;
// Moves less apart than this part of the step are one: a limb's end moves faster than its root.
static const float ALIKE = 0.3;
// Pixels: moves less apart than this are the same body's.
static const float SAME = 0.1;
// How far past the shadow's edge, in parts of the change, a place still goes with it.
static const float EDGE = 0.25;
// Change of light (log2) from which a place beside the strip goes with it.
static const float FILL = 1.0;
// A body this much farther than the place (its depth over the place's) does not cast there.
static const float FAR_OFF = 0.4;
// How near, in pixels of a picture 360 high, a body must have stood to where the ground was to have hidden it.
static const float STOOD = 10.0;
// What a body that moves the other way counts for in the misfit.
static const float AGAINST = 0.3;
// The light around that changes by this part of a pixel's own change, and how many of sixteen to either side are noise.
static const float NOISE = 0.35;
static const float NOISY = 2.0;

#if PASS == 0
// The picture's luminance as log2, a box of 5x5 in a picture 360 high and as large a part of a larger one: a change of light
// counts by its ratio, and noise mostly averages out, as does what the vectors
// miss a fine pattern by. A group reads each place once: the picture may be larger than what was drawn.
Texture2D<float4> color : register(t0);
RWTexture2D<float> luma_out : register(u0);
SamplerState linear_clamp : register(s0);
// The most the box goes to either side of its texel.
#define REACH 6
#define ACROSS (8 + 2 * REACH)
groupshared float lumas[ACROSS][ACROSS];
groupshared float rows[ACROSS][8];

// A picture's colour as light.
float3 light_of(float3 c) {
    if (colours == 0) {
        return pow(c, 2.2);
    }
    if (colours == 1) {
        float3 p = pow(saturate(c), 1.0 / 78.84375);
        return pow(max(p - 0.8359375, 0.0) / (18.8515625 - 18.6875 * p), 1.0 / 0.1593017578125) * 125.0;
    }
    return c;
}

[numthreads(8, 8, 1)]
void main(uint3 group : SV_GroupID, uint3 at : SV_GroupThreadID, uint index : SV_GroupIndex) {
    int reach = clamp(int(2.0 * K + 0.5), 2, REACH);
    uint across = 8 + 2 * reach;
    int2 corner = int2(group.xy) * 8 - reach;
    uint i;
    int k;
    [loop] for (i = index; i < across * across; i += 64) {
        int2 q = int2(i % across, i / across);
        float3 c = color.SampleLevel(linear_clamp, (float2(clamp(corner + q, int2(0, 0), size - 1)) + 0.5) * each / float2(drawn), 0.0).rgb;
        // (A NaN fails every comparison.)
        c = (c.x >= 0.0 && c.x < 65504.0 && c.y >= 0.0 && c.y < 65504.0 && c.z >= 0.0 && c.z < 65504.0) ? c : float3(0.0, 0.0, 0.0);
        lumas[q.y][q.x] = dot(light_of(c), float3(0.2126, 0.7152, 0.0722));
    }
    GroupMemoryBarrierWithGroupSync();
    [loop] for (i = index; i < across * 8; i += 64) {
        uint x = i % 8, y = i / 8;
        float row = 0.0;
        [loop] for (k = 0; k <= 2 * reach; ++k) {
            row += lumas[y][x + k];
        }
        rows[y][x] = row;
    }
    GroupMemoryBarrierWithGroupSync();
    int2 p = int2(group.xy) * 8 + int2(at.xy);
    if (all(p < size)) {
        float sum = 0.0;
        [loop] for (k = 0; k <= 2 * reach; ++k) {
            sum += rows[at.y + k][at.x];
        }
        float wide = 2.0 * reach + 1.0;
        luma_out[p] = log2(sum / (wide * wide) + 1e-4);
    }
}

#elif PASS == 1
// The change of light of each place, followed by its own vector, and how near it is.
Texture2D<float> luma_now : register(t0);
Texture2D<float> luma_last : register(t1);
Texture2D<float2> vectors : register(t2);
Texture2D<float> depths : register(t3);
RWTexture2D<float2> changes_out : register(u0);
SamplerState linear_clamp : register(s0);

// What stands for the change of a place that was out of the picture, or whose vector is no number.
static const float NONE = 1000.0;
// All of the picture's light changes together where so many of the 64 places looked at do, by less apart than this (log2) and by
// more than this. That is the exposure, which the title may have put into the colour already.
#define MOST 40u
static const float TOGETHER = 0.12;
static const float EXPOSED = 0.04;
groupshared float places[64];
groupshared float middle;
groupshared uint known, together;

float change_of(int2 p) {
    float2 at = float2(p) + 0.5 + vectors.Load(drawn_at(p)) * mv_scale;
    return all(at >= 0.0) && all(at < float2(size))
        ? luma_now.Load(int3(p, 0)) - luma_last.SampleLevel(linear_clamp, clamp(at, 0.5, float2(size) - 0.5) * texel, 0.0)
        : NONE;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID, uint3 cell : SV_GroupThreadID, uint index : SV_GroupIndex) {
    // Each group finds it anew from the same places, all over the picture: the one in the middle of them by their change.
    float mine = change_of(int2((float2(cell.xy) + float2(frac(cell.y * 0.618), frac(cell.x * 0.618)) * 0.9) * float2(size) / 8.0));
    places[index] = mine;
    if (index == 0) {
        middle = NONE;
        known = 0;
        together = 0;
    }
    GroupMemoryBarrierWithGroupSync();
    if (mine != NONE) {
        InterlockedAdd(known, 1u);
    }
    uint below = 0;
    [unroll] for (uint i = 0; i < 64; ++i) {
        below += places[i] < mine || (places[i] == mine && i < index) ? 1u : 0u;
    }
    GroupMemoryBarrierWithGroupSync();
    if (mine != NONE && below == known / 2) {
        middle = mine;
    }
    GroupMemoryBarrierWithGroupSync();
    if (abs(mine - middle) < TOGETHER) {
        InterlockedAdd(together, 1u);
    }
    GroupMemoryBarrierWithGroupSync();
    float all_of_it = together >= MOST && middle != NONE && abs(middle) > EXPOSED ? middle : 0.0;

    int2 p = int2(id.xy);
    if (any(p >= size)) {
        return;
    }
    float change = change_of(p);
    change = change == NONE ? 0.0 : change - all_of_it;
    float depth = depths.Load(drawn_at(p));
    float near = inverted != 0u ? depth : 1.0 - depth;
    changes_out[p] = all(p == 0) ? float2(CHANGES, all_of_it) : float2(change, near);
}

#elif PASS == 2
// Runs twice. First each place whose light changed finds the move whose step makes the box, out of those of the bodies
// around. Then the strip agrees on one: the move most of it found is tried where another or none was.
Texture2D<float> luma_now : register(t0);
Texture2D<float> luma_last : register(t1);
Texture2D<float2> vectors : register(t2);
Texture2D<float2> given : register(t3);
RWTexture2D<float2> picked_out : register(u0);
SamplerState linear_clamp : register(s0);

static const float2 DIRS[16] = {
    float2(1.0, 0.0), float2(0.7071, 0.7071), float2(0.0, 1.0), float2(-0.7071, 0.7071),
    float2(-1.0, 0.0), float2(-0.7071, -0.7071), float2(0.0, -1.0), float2(0.7071, -0.7071),
    float2(0.9239, 0.3827), float2(0.3827, 0.9239), float2(-0.3827, 0.9239), float2(-0.9239, 0.3827),
    float2(-0.9239, -0.3827), float2(-0.3827, -0.9239), float2(0.3827, -0.9239), float2(0.9239, -0.3827)
};
static const int2 NEXT[5] = { int2(0, 0), int2(-3, 0), int2(3, 0), int2(0, -3), int2(0, 3) };
// Places looked at in one step to either side.
#define STEPS 8
// Moves tried at most, and the places they are looked for at: how many, the nearest and the farthest.
#define MOVES 4
#define TURNS 64
#define NEAREST 4.0
#define FARTHEST (0.6 * size.y)
// Bodies whose move is tried by less, how many parts of it, and how much less each is than the one before.
#define BODIES 2
#define PARTS 4
static const float PART = 0.13;
// Parts of the picture's height: a shadow that goes over the ground by less is not looked for by its step. The edge of a lamp's beam, which is no body's
// shadow, goes by as little.
static const float LEAST = 0.0139;
// The same for one that is seen to stay with its body (`carried`): at a town's speeds that is all there is to tell it by.
static const float LEAST_CARRIED = 0.0028;
// The shortest step tried so, in pixels, and what it counts for in the misfit.
static const float SHORT = 4.0;
static const float LESS = 0.05;
// The part of the misfit that counts where the picture cuts the step off.
static const float CUT = 0.6;
// How far apart, in parts of the picture's height, the places are by which a surface is flat, how many of eight ways it
// must go on so at least, and how many it may not. Ways that leave the picture say nothing.
static const float FLAT = 0.022;
static const float EVEN = 3.0;
static const float ODD = 1.0;
// How much nearer, in parts of itself, ground gets over twice that.
static const float SLOPING = 0.04;
// The most a body's vectors may change over 12 pixels of a picture 360 high, in steps of the shadow.
static const float BEND = 0.6;
// The rings the strip agrees over, in pixels of a picture 360 high, and how many of them are near.
#define AROUND 5
#define CLOSE 2
static const float AROUND_RADII[AROUND] = { 2.0, 5.0, 10.0, 22.0, 45.0 };

bool inside(float2 at) {
    return all(at >= 0.0) && all(at < float2(size));
}
bool usable(float2 move) {
    return abs(move.x) < 16384.0 && abs(move.y) < 16384.0;
}
float2 move_at(int2 q) {
    return vectors.Load(drawn_at(clamp(q, int2(0, 0), size - 1))) * mv_scale;
}
// What all of the picture's light changed by, as pass 1 has it.
static float exposed;
// The change of light at `q`, which moves by `own`; as pass 1 has it.
float change_at(int2 q, float2 own) {
    float2 at = float2(q) + 0.5 + own;
    return inside(at) ? luma_now.Load(int3(q, 0)) - luma_last.SampleLevel(linear_clamp, clamp(at, 0.5, float2(size) - 0.5) * texel, 0.0) - exposed : 0.0;
}

// The light that changes along the step on one side of a pixel, over what changes at it (which is the first); BLIND where
// the body stands before it or stood in the last frame, or the picture ends, and past that.
static const float BLIND = 1000.0;
struct Side { float at[STEPS + 1]; };

Side look(float2 from, float2 end, float2 move, float c, bool first) {
    Side s;
    s.at[0] = 1.0;
    bool blind = false;
    [unroll] for (int k = 1; k <= STEPS; ++k) {
        float2 at = lerp(from, end, k / float(STEPS));
        int2 q = int2(at);
        float2 there = move_at(q);
        float2 had = given.Load(int3(q, 0));
        blind = blind || !inside(at) || distance(there, move) < DIFFERENT || (!first && all(had == float2(NOTHING, 0.0)));
        s.at[k] = blind ? BLIND : (first ? had.x : change_at(q, there)) / c;
    }
    return s;
}

// The place whose step ends at `from`: its own vector is not that one's where the ground runs away from the eye.
float2 step_behind(float2 from, float2 own, float2 move) {
    float2 behind = from - own + move;
    float2 there = move_at(int2(behind));
    return inside(behind) && distance(there, move) >= DIFFERENT ? from - there + move : behind;
}

// The part of the shadow's logarithm at its edge, where half of what is around lies in it.
float edge_of(float full) {
    return (1.0 - log2(1.0 + exp2(-full))) / max(full, 0.05);
}

// How badly the step of `move` explains the change `c` at `p`: 0 not at all badly, 1 and more not to be taken.
//
// What changes at a place is the shadow there less the shadow a step ahead. Added up step by step, then, the changes give
// the shadow back, however soft its edge is: from the pixel on, away from the light, it must be as deep all along, or, where
// the shadow is narrower than its step, end once.
float misfit(int2 p, float2 own, float c, float2 move, bool first) {
    float2 from = float2(p) + 0.5;
    float2 ahead = from + own - move;
    float2 behind = step_behind(from, own, move);
    // The light is ahead of a place the shadow came to, and behind one it left.
    Side light = look(from, c < 0.0 ? ahead : behind, move, c, first);
    Side dark = look(from, c < 0.0 ? behind : ahead, move, c, first);
    float shade[STEPS + 1];
    bool known[STEPS + 1];
    float deep = 1.0, least = 1.0, count = 0.0;
    int k;
    [unroll] for (k = 0; k <= STEPS; ++k) {
        known[k] = dark.at[k] != BLIND && light.at[STEPS - k] != BLIND;
        shade[k] = dark.at[k] + light.at[STEPS - k];
        count += known[k] ? 1.0 : 0.0;
        least = min(least, min(dark.at[k], light.at[k]));
    }
    [unroll] for (k = 0; k < STEPS; ++k) {
        deep = max(deep, known[k] && known[k + 1] ? 0.5 * (shade[k] + shade[k + 1]) : 0.0);
    }
    float edge = edge_of(deep * abs(c)) * deep;
    // Near an edge the shadow has not its depth yet: the first places count for nothing.
    float wide = 0.0, of = 0.0;
    [unroll] for (k = 2; k <= STEPS; ++k) {
        wide += known[k] ? abs(shade[k] - deep) : 0.0;
        of += known[k] ? deep : 0.0;
    }
    // The shadow ends at one of the places: as deep before it, and nothing past it.
    float narrow = 1000.0, before = 0.0;
    [unroll] for (int end = 2; end < STEPS; ++end) {
        float past = 0.0;
        [unroll] for (k = end + 1; k <= STEPS; ++k) {
            past += known[k] ? abs(shade[k]) : 0.0;
        }
        narrow = min(narrow, before + past);
        before += known[end] ? abs(shade[end] - deep) : 0.0;
    }
    float by = min(wide, narrow + 0.1 * of) / max(of, 0.1);
    if (count < 5.0) {
        // Too little is in sight. What the strip around found may still go for it.
        by = first ? (count >= SEEN ? by : 9.0) : max(of > 0.0 ? by : 0.0, 0.1);
    }
    bool here = light.at[STEPS] == BLIND || (1.0 + light.at[STEPS] >= edge - EDGE && light.at[STEPS] <= edge + EDGE);
    return here && least < 0.35 * deep ? by : 9.0;
}
// Whether `move`'s body stood, in the last frame, where the ground of `p` was: where the pixel was then, the body was, and
// a body there then is, now, one move further. The light that was there is the body's and says nothing of a shadow.
// `near` is how near the place is, 0 where that is not known: a body well behind it did not cover it.
bool covered_by(int2 p, float2 own, float2 move, float near) {
    float2 body = float2(p) + 0.5 + own - move;
    float step = distance(own, move);
    bool covered = false;
    [unroll] for (uint i = 0; i < 5; ++i) {
        int2 at = int2(floor(body + NEXT[i] * K));
        float2 there = move_at(at);
        // A limb does not move all alike: what counts is that what is there now stood where the ground was.
        bool stood = distance(there, move) < DIFFERENT
            || (distance(there, own) > 0.5 * step && distance(float2(at) + 0.5 + there, float2(p) + 0.5 + own) < STOOD * K);
        covered = covered || (inside(float2(at)) && stood && (near == 0.0 || given.Load(int3(at, 0)).y > 0.8 * near));
    }
    return covered;
}

// A shadow under a car looks out from under it by less than the road goes by in a frame. The ground there was behind the car
// in the last picture, so no light of its own is left to compare; but the shadow itself is there in both, at the same place
// from the body, and ends at the same place. That tells it from the road's own marks, which are somewhere else each time.
//
// Whether what is dark at `p` goes with `move`: down the way the ground comes out from under the body it is lit again, now
// and in the last picture alike.
#define DOWN 7
static const float DOWN_STEP = 0.016;   // parts of the picture's height between two places looked at
static const float DEEP = 0.6;          // how much darker (log2) than the lit ground it must be
static const float LIKE = 0.35;         // how much of that the two pictures may differ by
static const float FITS = 0.4;          // and of what they differ by if the shadow stays on the ground
static const float EDGE_STEP = 0.007;   // the same between two places the shadow's soft edge is looked for at
float last_at(float2 at) {
    return luma_last.SampleLevel(linear_clamp, clamp(at, 0.5, float2(size) - 0.5) * texel, 0.0) + exposed;
}
bool carried(float2 from, float2 own, float2 move) {
    float2 way = move - own;
    float far = length(way);
    if (far < LEAST_CARRIED * size.y || !inside(from) || !inside(from + move) || distance(move_at(int2(from)), move) < DIFFERENT) {
        return false;
    }
    way /= far;
    float here = luma_now.Load(int3(int2(from), 0)), had = last_at(from + move);
    float with_body = 0.0, with_ground = 0.0;
    uint ends = 0;
    [unroll] for (int side = -1; side <= 1; ++side) {
        float2 to = normalize(way + 0.45 * side * float2(-way.y, way.x));
        bool end = false, open = true;
        [unroll] for (int k = 1; k <= DOWN; ++k) {
            float2 at = from + to * (k * DOWN_STEP * size.y);
            open = open && inside(at) && inside(at + move) && distance(move_at(int2(at)), move) >= DIFFERENT;
            float now = luma_now.Load(int3(int2(at), 0)) - here, was = last_at(at + move) - had;
            end = end || (open && min(now, was) >= DEEP && abs(now - was) <= LIKE * max(now, was) && abs(here - had) <= LIKE * min(now, was));
            if (open) {
                with_body = max(with_body, abs(now - was));
                with_ground = max(with_ground, abs(change_at(int2(at), move_at(int2(at)))));
            }
        }
        ends += end ? 1 : 0;
    }
    // By a step hardly longer than from one place looked at to the next, a shadow that stays on the ground seems to go along too.
    return ends >= 2 && with_body < FITS * with_ground;
}

// How far, 0 to 1, the light now goes against `move`: a step to one side of the strip lies in the light and a step to the
// other in the shadow. A body that moves the other way leaves a strip as long, with its ends changed over.
float against(int2 p, float2 own, float2 move, float c) {
    float2 from = float2(p) + 0.5;
    float2 to = c < 0.0 ? own - move : move - own;
    float2 light = from + to, dark = from - to;
    if (!inside(light) || !inside(dark)) {
        return 0.5;
    }
    return saturate(0.5 - (luma_now.Load(int3(int2(light), 0)) - luma_now.Load(int3(int2(dark), 0))) / (2.0 * abs(c)));
}

// Whether the pixel is on something wide and flat, as ground and walls are: over a plane the depth goes evenly on the
// screen. A light that changes on an arm, a leg or a wheel is no shadow to be moved.
bool flat_at(int2 p, float near) {
    float even = 0.0, odd = 0.0;
    [unroll] for (uint i = 0; i < 8; ++i) {
        int2 by = int2(round(DIRS[i] * FLAT * size.y));
        if (inside(float2(p + by * 2))) {
            bool on = abs(near + given.Load(int3(p + by * 2, 0)).y - 2.0 * given.Load(int3(p + by, 0)).y) < 0.004 * near;
            even += on ? 1.0 : 0.0;
            odd += on ? 0.0 : 1.0;
        }
    }
    return even >= EVEN && odd <= ODD;
}

// How much the vectors change over 12 pixels (of a picture 360 high) of what `q` is on, `raw` there. A body goes as one; still ground and walls, which
// cast nothing that moves, go the faster the nearer, and what turns goes otherwise at every place.
float bend_at(int2 q, float2 raw, float near) {
    float most = 0.0;
    [unroll] for (int axis = 0; axis < 2; ++axis) {
        float least = 1000.0;
        [unroll] for (int side = -1; side <= 1; side += 2) {
            int2 at = clamp(q + (axis == 0 ? int2(1, 0) : int2(0, 1)) * side * int(6.0 * K), int2(0, 0), size - 1);
            if (abs(given.Load(int3(at, 0)).y - near) <= 0.05 * near) {
                least = min(least, length((vectors.Load(drawn_at(at)) - raw) * mv_scale) * 2.0);
            }
        }
        most = max(most, least == 1000.0 ? 0.0 : least);
    }
    return most;
}

// Whether the light around a pixel changes as much to the brighter as to the darker, as noise does and no shadow.
bool noisy(int2 p, float c) {
    float brighter = 0.0, darker = 0.0;
    [unroll] for (uint i = 0; i < 16; ++i) {
        int2 q = clamp(p + int2(round(DIRS[i] * (i < 8 ? 7.0 : 18.0) * K)), int2(0, 0), size - 1);
        float there = given.Load(int3(q, 0)).x;
        brighter += there > NOISE * abs(c) ? 1.0 : 0.0;
        darker += there < -NOISE * abs(c) ? 1.0 : 0.0;
    }
    return min(brighter, darker) >= NOISY;
}

// Whether `misfit` may take `move`, by four of its places.
bool may_be(int2 p, float2 own, float2 move, float c) {
    float2 from = float2(p) + 0.5;
    float2 to_ahead = own - move;
    float2 to_behind = step_behind(from, own, move) - from;
    float2 ends[4] = { to_ahead, 0.5 * to_ahead, 0.5 * to_behind, to_behind };
    float4 at = 0.0;
    [unroll] for (int i = 0; i < 4; ++i) {
        at[i] = inside(from + ends[i]) ? given.Load(int3(int2(from + ends[i]), 0)).x / c : 0.0;
    }
    float light = c < 0.0 ? at.x : at.w, dark = c < 0.0 ? at.w : at.x;
    float middle = at.y + at.z;
    float deep = max(1.0, max(middle, 1.0 + max(light, dark)));
    return light < 0.6 * deep && (middle > 0.6 * deep || dark < -0.4);
}
// Whether all of the step of `move` is in the picture. Where it is not, less of it always seems to do, and there is less to
// average the noise over: the whole of it is then let off a part of its misfit.
bool in_sight(int2 p, float2 own, float2 move) {
    float2 from = float2(p) + 0.5;
    return inside(from + own - move) && inside(from - own + move);
}

// Whether `q` is on ground: from there on down the picture it goes on evenly, and is nearer the lower it is. It casts nothing on
// what stands on it, whose light may change too: a car's window mirrors the street.
bool ground_at(int2 q) {
    int by = int(FLAT * size.y);
    int from = min(q.y, size.y - 1 - 2 * by);
    float a = given.Load(int3(q.x, from, 0)).y, b = given.Load(int3(q.x, from + by, 0)).y, c = given.Load(int3(q.x, from + 2 * by, 0)).y;
    return abs(a + c - 2.0 * b) < 0.004 * b && c - a > SLOPING * b;
}
// The same, and `q` itself, `near` there, on it where the picture ends too soon below for places of its own.
bool on_ground(int2 q, float near) {
    int by = int(FLAT * size.y);
    int from = min(q.y, size.y - 1 - 2 * by);
    float a = given.Load(int3(q.x, from, 0)).y, c = given.Load(int3(q.x, from + 2 * by, 0)).y;
    return ground_at(q) && abs(lerp(a, c, (q.y - from) / (2.0 * by)) - near) < 0.01 * near;
}


// The vector of the body the ground of `p` comes out from under, where the shadow there goes with that body. `dark`: it may go with another.
#define UP 14
static const float UP_STEP = 0.018;     // parts of the picture's height between two places a body is looked for at
static const float BEHIND = 0.6;        // how near the body must be, over the place: a shadow also falls towards the eye
float2 from_under(int2 p, float near, out bool dark) {
    float2 own = move_at(p);
    float2 pick = float2(NOTHING, 0.0);
    float far = length(own);
    // Most of the ground is in no shadow: none lies darker than what comes after it, and that is seen by four places.
    dark = false;
    [branch] if (far >= LEAST_CARRIED * size.y && usable(own)) {
        float here = luma_now.Load(int3(p, 0));
        [unroll] for (int k = 1; k <= 4; ++k) {
            float2 at = float2(p) + 0.5 - own / far * (min(2 * k, DOWN) * DOWN_STEP * size.y);
            dark = dark || (inside(at) && luma_now.Load(int3(int2(at), 0)) - here >= DEEP);
        }
    }
    dark = dark && on_ground(p, near);
    [branch] if (dark) {
        bool met = false;
        [loop] for (int k = 1; k <= UP && !met; ++k) {
            float2 at = float2(p) + 0.5 + own / far * (k * UP_STEP * size.y);
            if (!inside(at)) {
                break;
            }
            float2 raw = vectors.Load(drawn_at(int2(at)));
            float2 move = raw * mv_scale;
            met = usable(move) && distance(move, own) >= max(LEAST_CARRIED * size.y, 0.3 * far)
                && given.Load(int3(int2(at), 0)).y > BEHIND * near && !ground_at(int2(at));
            if (met && carried(float2(p) + 0.5, own, move)) {
                pick = raw;
            }
        }
    }
    return pick;
}

float2 find(int2 p, float2 mine) {
    float c = mine.x;
    bool dark;
    float2 pick = from_under(p, mine.y, dark);
    if (pick.x != NOTHING) {
        return pick;
    }
    pick = float2(NOTHING, c);
    [branch] if (abs(c) >= CHANGE && !flat_at(p, mine.y)) {
        pick.y = 0.0;
    } else if (abs(c) >= CHANGE && !noisy(p, c)) {
        float2 own = move_at(p);
        // The surface the pixel is on: over a plane the depth goes evenly on the screen.
        float2 slope = 0.0;
        int2 l = max(p - int(4.0 * K), 0), h = min(p + int(4.0 * K), size - 1);
        float a = given.Load(int3(l.x, p.y, 0)).y, b = given.Load(int3(h.x, p.y, 0)).y;
        float e = given.Load(int3(p.x, l.y, 0)).y, f = given.Load(int3(p.x, h.y, 0)).y;
        // The side that goes on evenly: the other may be past an edge.
        slope.x = abs(mine.y - a) < abs(b - mine.y) ? (mine.y - a) / max(p.x - l.x, 1) : (b - mine.y) / max(h.x - p.x, 1);
        slope.y = abs(mine.y - e) < abs(f - mine.y) ? (mine.y - e) / max(p.y - l.y, 1) : (f - mine.y) / max(h.y - p.y, 1);
        float best = LIMIT;
        float2 tried[MOVES] = (float2[MOVES])0;
        uint tries = 0;
        float2 bodies[BODIES] = (float2[BODIES])0;
        uint met = 0;
        float2 last[2] = { own, own };
        bool covered = false;
        // Sixteen pixels in a square look at other places each, and share what they found when the strip agrees.
        float start = frac(((p.x & 3) + (p.y & 3) * 4) * 0.618034) * 6.283185;
        [loop] for (uint n = 0; n < TURNS && tries < MOVES && !covered && best > GOOD; ++n) {
            // A spiral by the golden angle: no body between two rings, nor between two rays.
            float turn = start + n * 2.399963;
            int2 q = p + int2(round(float2(cos(turn), sin(turn)) * NEAREST * exp2(n * log2(FARTHEST / NEAREST) / (TURNS - 1.0))));
            float2 raw = vectors.Load(drawn_at(q));
            float2 move = raw * mv_scale;
            bool other = inside(float2(q)) && usable(move) && distance(move, own) >= DIFFERENT;
            [unroll] for (uint j = 0; j < MOVES; ++j) {
                other = other && !(j < tries && distance(tried[j], move) < 0.5);
            }
            // The same body again, most often: what is asked of it below was.
            other = other && distance(last[0], move) >= SAME && distance(last[1], move) >= SAME;
            // What casts it stands before the surface, whose own pixels move otherwise only by their distance, and not far off.
            if (other) {
                float there = given.Load(int3(q, 0)).y;
                other = there > FAR_OFF * mine.y && there - (mine.y + dot(slope, float2(q - p))) >= 0.02 * max(there, mine.y) && !ground_at(q);
            }
            if (other && bend_at(q, raw, given.Load(int3(q, 0)).y) > BEND * distance(move, own)) {
                other = false;
            }
            if (other) {
                last[1] = last[0];
                last[0] = move;
                covered = covered_by(p, own, move, mine.y);
                bool known = met >= BODIES;
                [unroll] for (uint b = 0; b < BODIES; ++b) {
                    known = known || (b < met && distance(bodies[b] * mv_scale, move) < 0.15 * distance(move, own));
                }
                if (!known) {
                    bodies[met++] = raw;
                    // (Beside what the ground comes out from under.)
                    if (dark && !covered && carried(float2(p) + 0.5, own, move)) {
                        return raw;
                    }
                }
                if (!covered && may_be(p, own, move, c)) {
                    tried[tries++] = move;
                    float by = misfit(p, own, c, move, true);
                    if (by < best) {
                        by += AGAINST * against(p, own, move, c);
                    }
                    if (by < best) {
                        best = by;
                        pick = raw;
                    }
                }
            }
        }
        // A shadow that falls far from a body near the eye goes the same way over the picture and by less.
        if (!covered && pick.x == NOTHING) {
            float2 still = vectors.Load(drawn_at(p));
            [loop] for (uint k = 0; k < met * PARTS; ++k) {
                float2 raw = bodies[k / PARTS];
                bool whole = in_sight(p, own, raw * mv_scale);
                raw = still + (raw - still) * (whole ? 1.0 - PART * (k % PARTS + 1.0) : 1.0);
                float2 move = raw * mv_scale;
                if ((whole || k % PARTS == 0) && distance(move, own) >= SHORT && may_be(p, own, move, c)) {
                    float by = whole ? misfit(p, own, c, move, true) + LESS : misfit(p, own, c, move, true) * CUT;
                    if (by < best) {
                        by += AGAINST * against(p, own, move, c);
                    }
                    if (by < best) {
                        best = by;
                        pick = raw;
                    }
                }
            }
        }
        if (pick.x != NOTHING && distance(pick * mv_scale, own) < LEAST * size.y) {
            pick = float2(NOTHING, c);
        }
        pick = covered ? float2(NOTHING, 0.0) : pick;
    }
    return pick;
}

// What the strip around found, where it explains this place too.
float2 agreed(int2 p, float2 mine) {
    float2 pick = mine;
    // The strip under a body stays with it, its soft edge too; and so does the ground that has come out from under the shadow
    // and half way between the two pictures would still lie in it.
    float2 way = move_at(p);
    float far = max(length(way), 1e-3);
    [loop] for (int n = 0; n < 6; ++n) {
        float2 at = float2(p) + 0.5 + way * (n < 3 ? 0.0 : 0.5) + way / far * ((n % 3) * EDGE_STEP * size.y);
        float2 found = inside(at) ? given.Load(int3(int2(at), 0)) : float2(NOTHING, 0.0);
        float2 there = move_at(int2(at));
        if (found.x != NOTHING && distance(way, found * mv_scale) >= LEAST_CARRIED * size.y && distance(way, there) < 0.35 * far
            && carried(at, there, found * mv_scale)) {
            return found;
        }
    }
    if (mine.x != NOTHING || abs(mine.y) >= CHANGE) {
        float2 own = move_at(p);
        float c = change_at(p, own);
        float2 moves[MOVES] = (float2[MOVES])0;
        float votes[MOVES] = (float[MOVES])0;
        uint found = 0;
        float all_of = 0.0;
        if (mine.x != NOTHING) {
            moves[0] = mine;
            votes[0] = 1.0;
            all_of = 1.0;
            found = 1;
        }
        [loop] for (uint r = 0; r < AROUND; ++r) {
            [loop] for (uint d = 0; d < 8; ++d) {
                int2 q = p + int2(round(DIRS[r & 1 ? (d < 4 ? d * 2 + 8 : (d - 4) * 2 + 9) : d] * AROUND_RADII[r] * (r < CLOSE ? K : size.y / 360.0)));
                float2 there = inside(float2(q)) ? given.Load(int3(q, 0)) : float2(NOTHING, 0.1);
                float weight = r < CLOSE ? 1.0 : 0.5;
                if (there.x != NOTHING) {
                    bool had = false;
                    [unroll] for (uint j = 0; j < MOVES; ++j) {
                        if (j < found && !had && distance(moves[j] * mv_scale, there * mv_scale) < max(DIFFERENT, ALIKE * distance(there * mv_scale, own))) {
                            votes[j] += weight;
                            had = true;
                        }
                    }
                    if (!had && found < MOVES) {
                        moves[found] = there;
                        votes[found] = weight;
                        ++found;
                    }
                    all_of += weight;
                } else if (r < CLOSE && abs(there.y) >= CHANGE) {
                    all_of += UNFOUND * weight;
                } else if (r < 3 && there.y == 0.0) {
                    all_of += SHUT * weight;
                }
            }
        }
        // The three that most found.
        pick = float2(NOTHING, c);
        float best = LIMIT;
        [loop] for (uint turn = 0; turn < 3; ++turn) {
            uint most = 0;
            [unroll] for (uint j = 1; j < MOVES; ++j) {
                most = votes[j] > votes[most] ? j : most;
            }
            if (votes[most] >= ENOUGH && votes[most] >= SHARE * all_of) {
                float2 move = moves[most] * mv_scale;
                float by = distance(move, own) < DIFFERENT || covered_by(p, own, move, 0.0) ? 9.0 : misfit(p, own, c, move, false);
                float share = votes[most] / all_of;
                by = by < STRICT + SHARED * share ? by - share + 2.0 * AGAINST * against(p, own, move, c) : 9.0;
                if (by < best) {
                    best = by;
                    pick = moves[most];
                }
            }
            votes[most] = 0.0;
        }
    }
    return pick;
}

// Whether the picture around `p` goes on from the last one by `move`, rather than by its own movements.
#define WIDE 12.0                       // pixels, of a picture 360 high, to the farthest places looked at
static const float RATHER = 0.3;
bool goes_by(int2 p, float2 move) {
    float by_move = 0.0, by_own = 0.0;
    [unroll] for (int i = 0; i < 9; ++i) {
        int2 q = clamp(p + int2(i % 3 - 1, i / 3 - 1) * int(WIDE * K), int2(0, 0), size - 1);
        by_move += abs(change_at(q, move));
        by_own += abs(change_at(q, move_at(q)));
    }
    return by_move < RATHER * by_own;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    int2 p = int2(id.xy);
    if (any(p >= size)) {
        return;
    }
    float2 mine = given.Load(int3(p, 0));
    float2 corner = given.Load(int3(0, 0, 0));
    exposed = corner.y;
    if (all(p == 0)) {
        picked_out[p] = float2(NOTHING, corner.y);
    } else if (corner.x == CHANGES) {
        picked_out[p] = find(p, mine);
    } else {
        float2 pick = agreed(p, mine);
        // On ground that stands still on the screen paint is seen sharply, and so is an interface before it: they would be torn along a shadow's edge.
        if (pick.x != NOTHING && length(move_at(p)) < DIFFERENT && !goes_by(p, pick * mv_scale)) {
            pick = float2(NOTHING, 0.0);
        }
        picked_out[p] = pick;
    }
}

#else
// The picks into the vectors: a lone one goes, and a hole between those that agree is filled.
Texture2D<float2> picked : register(t0);
Texture2D<float2> vectors : register(t1);
Texture2D<float> depths : register(t2);
RWTexture2D<float2> vectors_out : register(u0);

float near_at(int2 q) {
    float depth = depths.Load(int3(clamp(q, int2(0, 0), drawn - 1), 0));
    return inverted != 0u ? depth : 1.0 - depth;
}
// Whether what was drawn at `here` lies on the surface at `q`: over a plane the depth goes evenly on the screen. (To the side that goes on more
// evenly: the other may be past an edge.)
bool on_surface(int2 here, int2 q) {
    int by = 2 * each;
    float near = near_at(q);
    float2 before = near - float2(near_at(q - int2(by, 0)), near_at(q - int2(0, by)));
    float2 after = float2(near_at(q + int2(by, 0)), near_at(q + int2(0, by))) - near;
    float2 slope = float2(abs(before.x) < abs(after.x) ? before.x : after.x, abs(before.y) < abs(after.y) ? before.y : after.y) / by;
    return abs(near_at(here) - near - dot(slope, float2(here - q))) <= 0.02 * near;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    int2 here = int2(id.xy);
    if (any(here >= drawn)) {
        return;
    }
    float2 own = vectors.Load(int3(here, 0));
    vectors_out[here] = own;
    int2 p = min(here / each, size - 1);
    float2 around[9];
    uint picks = 0;
    [unroll] for (uint n = 0; n < 9; ++n) {
        around[n] = picked.Load(int3(clamp(p + int2(int(n % 3) - 1, int(n / 3) - 1), int2(0, 0), size - 1), 0));
        picks += around[n].x != NOTHING ? 1 : 0;
    }
    // The row at the strip's edge, whose light changes with it, goes with it too.
    bool edge = around[4].x == NOTHING && abs(around[4].y) >= FILL;
    if (picks < (around[4].x != NOTHING ? 4 : edge ? 3 : 6)) {
        return;
    }
    // The one nearest to all of them.
    float least = 1e9;
    uint chosen = 4;
    [unroll] for (uint i = 0; i < 9; ++i) {
        float apart = 0.0;
        [unroll] for (uint j = 0; j < 9; ++j) {
            apart += around[j].x != NOTHING ? min(distance(around[j] * mv_scale, around[i] * mv_scale), 8.0) : 0.0;
        }
        if (around[i].x != NOTHING && apart < least) {
            least = apart;
            chosen = i;
        }
    }
    // (Something's edge may go through the square, and all may stand still: the pixel has to move as what the pick is for, and lie on it.)
    int3 there = drawn_at(clamp(p + (around[4].x != NOTHING ? int2(0, 0) : int2(int(chosen % 3) - 1, int(chosen / 3) - 1)), int2(0, 0), size - 1));
    if (length((own - vectors.Load(there)) * mv_scale) <= DIFFERENT + 0.06 * length(own * mv_scale) && on_surface(here, there.xy)) {
        vectors_out[here] = around[chosen];
    }
}
#endif

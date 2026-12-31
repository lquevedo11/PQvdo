// 4fb416369fc50b6e: a shorter program for a pass of the title that costs much, for NVIDIA's cards (src/render/renewed.rs, `SHORT`): it chooses,
// for one point of view, the pieces of objects that face it, stand in its view and are not behind what is already drawn.
// Copyright (C) 2026 the Coroq contributors (commit 0e1fd45f, its meshlets.hlsli put in; NOTICE.md).
// SPDX-License-Identifier: GPL-3.0-or-later
// Ours: the registers and the places of the shifts are those of the pack's own, and a view of constants is read as one.

#define LAST_SLOT 606782
#define LAST_BYTE 0x7fffffc0
#define LAST_ENTRY 134217727
#define TILE 32.0
#define PER_AXIS 0.0317460299
#define PER_STEP 0.000488400517

ByteAddressBuffer shiftBuf : register(t253, space1);
// How far apart the rows of each view of the heap lie, in its lower 30 bits: nought for one of constants.
ByteAddressBuffer rowBuf : register(t255, space1);
Texture2D<float4> farTex : register(t1, space2);
RWByteAddressBuffer countBuf : register(u0, space2);
RWBuffer<float4> listBuf : register(u1, space2);

struct Place
{
    float3 x;
    float3 y;
    float3 z;
    float3 at;
};

struct Piece
{
    float3 middle;
    float reach;
    float3 way;
    float spread;
    bool faces;
};

struct Square
{
    int2 from;
    int2 count;
    int finer;
    float per;
    float2 size;
};

// (A view here may be one of constants, which is read by rows of 16 bytes and begins where the title's begins.)
struct Block
{
    uint slot;
    bool raw;
    uint shift;
};

struct Page { uint4 rows[4096]; };

Block Opened(uint slot)
{
    Block block;
    block.slot = min(slot, LAST_SLOT);
    block.raw = (rowBuf.Load(block.slot << 2) & 0x3fffffff) != 0;
    block.shift = shiftBuf.Load(block.slot << 2);
    return block;
}

uint In(uint at, uint shift) { return min(max(at, at + shift), LAST_BYTE); }

// Rows from `at` on, a multiple of 16.
uint4 Row(Block block, uint at)
{
    [branch] if (block.raw)
    {
        ByteAddressBuffer bytes = ResourceDescriptorHeap[block.slot];
        return bytes.Load4(In(at, block.shift));
    }
    ConstantBuffer<Page> page = ResourceDescriptorHeap[block.slot];
    return page.rows[at >> 4];
}

// The four words from `at` on, 12 over a multiple of 16.
uint4 Late(Block block, uint at)
{
    [branch] if (block.raw)
    {
        ByteAddressBuffer bytes = ResourceDescriptorHeap[block.slot];
        return bytes.Load4(In(at, block.shift));
    }
    ConstantBuffer<Page> page = ResourceDescriptorHeap[block.slot];
    return uint4(page.rows[at >> 4].w, page.rows[(at >> 4) + 1].xyz);
}

float3 Turned(Place place, float3 v) { return mad(v.z, place.z, mad(v.y, place.y, v.x * place.x)); }

Place PlaceAt(Block block, uint at)
{
    float4 a = asfloat(Row(block, at));
    float4 b = asfloat(Row(block, at + 16));
    float4 c = asfloat(Row(block, at + 32));
    Place place;
    place.x = a.xyz;
    place.y = b.xyz;
    place.z = c.xyz;
    place.at = float3(a.w, b.w, c.w);
    return place;
}

float2 Tile(uint packed) { return float2(int(packed << 16) >> 16, int(packed) >> 16); }

float3 FromCamera(float3 at, float4 camera)
{
    float2 tile = trunc(at.xy / TILE);
    return float3(mad(TILE, tile - Tile(asuint(camera.w)), mad(-TILE, tile, at.xy - camera.xy)), at.z - camera.z);
}

float Squared(float3 v) { return mad(v.z, v.z, mad(v.y, v.y, v.x * v.x)); }

Piece Read(Place place, uint4 words)
{
    Piece piece;
    float step = float(1u << ((words.z >> 28) + 7));
    float3 cell = float3(words.z & 4095, (words.z >> 12) & 4095, words.w & 4095);
    piece.middle = Turned(place, mad(step * PER_STEP, cell, -step)) + place.at;
    piece.reach = sqrt(max(max(Squared(place.x), Squared(place.y)), Squared(place.z))) * f16tof32(words.x >> 16);

    uint turn = words.w >> 14;
    piece.faces = turn != 0;
    float2 a = mad(PER_AXIS, float2(turn & 63, (turn >> 6) & 63), -1.0);
    float up = (1.0 - abs(a.x)) - abs(a.y);
    float fold = saturate(-up);
    a += select(a >= 0.0, -fold, fold);
    float3 way = float3(a, up) * rsqrt(mad(up, up, mad(a.x, a.x, a.y * a.y)));
    way = Turned(place, way);
    piece.way = way * rsqrt(mad(way.z, way.z, mad(way.x, way.x, way.y * way.y)));
    piece.spread = mad(PER_AXIS, float(turn >> 12), -1.0);
    return piece;
}

bool FacesUs(Piece piece, float3 eye, float3 sun, bool toSun)
{
    float3 to = toSun ? sun : piece.middle - eye;
    float along = mad(to.z, piece.way.z, mad(to.x, piece.way.x, to.y * piece.way.y));
    return !piece.faces || (toSun ? along > piece.spread : along < mad(piece.spread, -sqrt(Squared(to)), piece.reach));
}

float Past(float4 plane, float3 at)
{
    float per = rsqrt(mad(plane.z, plane.z, mad(plane.w, plane.w, mad(plane.x, plane.x, plane.y * plane.y))));
    return mad(at.z, per * plane.z, mad(per, plane.w, mad(at.x, per * plane.x, at.y * (per * plane.y))));
}

bool InView(Piece piece, float4 view[4], float4 lens[4])
{
    float3 at = mad(piece.middle.z, view[2].xyz, mad(piece.middle.y, view[1].xyz, piece.middle.x * view[0].xyz)) + view[3].xyz;
    float4 depth = float4(lens[0].w, lens[1].w, lens[2].w, lens[3].w);
    float4 across = float4(lens[0].x, lens[1].x, lens[2].x, lens[3].x);
    float4 up = float4(lens[0].y, lens[1].y, lens[2].y, lens[3].y);
    float least = min(min(Past(depth + across, at), Past(depth - across, at)), min(Past(depth - up, at), Past(depth + up, at)));
    return piece.reach > 0.0 && least >= -piece.reach;
}

float Whole(float x) { return asfloat(asuint(x) & 0x7f800000); }

int Doublings(float x) { return int((asuint(x) + 0x7fffff) >> 23) - 127; }

float Halved(int times) { return asfloat(uint(max(127 - times, 0)) << 23); }

Square Covered(float2 least, float2 most, float2 screen)
{
    Square square;
    square.size = float2(Whole(screen.x * 0.5), Whole(screen.y * 0.5));
    float2 first = floor(square.size * float2(mad(least.x, 0.5, 0.5), mad(most.y, -0.5, 0.5)));
    float2 last = ceil(square.size * float2(mad(most.x, 0.5, 0.5), mad(least.y, -0.5, 0.5)));
    int level = max(Doublings(max(last.x - first.x, last.y - first.y)) - 1, 0);
    square.finer = max(level - 1, 0);
    square.per = Halved(square.finer);
    square.from = int2(floor(square.per * first));
    square.count = int2(ceil(square.per * last)) - square.from;
    if (any(square.count > 4))
    {
        square.finer = level;
        square.per = Halved(level);
        square.from = int2(floor(square.per * first));
        square.count = int2(ceil(square.per * last)) - square.from;
    }
    return square;
}

int3 FirstTexel(Square square)
{
    uint2 held;
    uint levels;
    farTex.GetDimensions(0, held.x, held.y, levels);
    uint kept = min(uint(min(square.finer, 12)), max(levels, 1) - 1);
    float2 texels = float2(max(held >> kept, 1));
    return int3(int2(floor(mad((float2(square.from) + 0.5) * rcp(floor(square.per * square.size)), texels, -0.5))), kept);
}

bool Uncovered(Piece piece, float4 sight[4], float2 screen)
{
    float3 low = piece.middle - piece.reach;
    float3 high = piece.middle + piece.reach;
    float4 xs[2] = {sight[0] * low.x, sight[0] * high.x};
    float nearest = -1.0;
    float2 least = 1.0;
    float2 most = -1.0;
    [unroll] for (uint i = 0; i < 8; ++i)
    {
        float4 at = mad(sight[2], i & 4 ? high.z : low.z, mad(sight[1], i & 2 ? high.y : low.y, xs[i & 1])) + sight[3];
        float per = rcp(at.w);
        nearest = max(nearest, at.z <= at.w ? at.z * per : 1.0);
        least = min(least, at.xy * per);
        most = max(most, at.xy * per);
    }
    if (!(nearest < 1.0))
        return true;

    Square square = Covered(least, most, screen);
    int3 corner = FirstTexel(square);
    int4 x = corner.x + min(int4(0, 1, 2, 3), square.count.x - 1);
    int4 y = corner.y + min(int4(0, 1, 2, 3), square.count.y - 1);
    float shut = 1.0;
    [unroll] for (uint j = 0; j < 16; ++j)
        shut = min(shut, farTex.Load(int3(x[j & 3], y[j >> 2], corner.z)).x);
    return nearest >= (all(square.count > 0) ? shut : 1.0);
}

uint Counted(bool kept, uint at)
{
    uint count = WaveActiveCountBits(kept);
    uint first = 0;
    if (count != 0 && WaveIsFirstLane())
        countBuf.InterlockedAdd(at, count, first);
    return WaveReadLaneFirst(first) + WavePrefixCountBits(kept);
}

void List(bool kept, uint counter, uint start, uint name)
{
    uint at = start + Counted(kept, counter);
    if (kept)
        listBuf[min(at, LAST_ENTRY)] = asfloat(name).xxxx;
}

bool Kept(Piece piece, uint tests, float3 eye, float3 sun, bool toSun, float4 view[4], float4 lens[4], float4 sight[4], float2 screen)
{
    bool kept = (!(tests & 1) || FacesUs(piece, eye, sun, toSun)) && (!(tests & 2) || InView(piece, view, lens));
    if (kept && (tests & 4))
        kept = Uncovered(piece, sight, screen);
    return kept;
}

cbuffer UserData : register(b0, space0) { uint4 ud[3]; };
cbuffer SightCb : register(b128, space1) { float4 sightCb[4096]; };
ByteAddressBuffer frameBuf : register(t128, space1);
ByteAddressBuffer batchBuf : register(t0, space2);
Buffer<float4> startBuf : register(t2, space2);

[numthreads(64, 1, 1)]
void main(uint3 group : SV_GroupID, uint thread : SV_GroupIndex)
{
    uint4 batch = batchBuf.Load4(In((ud[1].y + group.x + ud[2].y) << 4, (ud[2].z >> 28) & 12));
    uint bucket = (batch.z >> 24) << 10 | batch.y >> 22;
    uint counter = In(bucket * (ud[1].z & 0x3ffffff), (ud[2].z >> 26) & 12);
    uint start = asuint(startBuf.Load(bucket).x);
    if (start == 0xffffffff)
    {
        Counted(true, counter);
        return;
    }
    Block things = Opened(batch.y & 0x1fffff);
    Block mesh = Opened(batch.x & 0x1fffff);
    uint index = (batch.w & 0xffff) + thread;
    uint count = Row(mesh, 0).x & 0x1ffff;
    uint4 words = Late(mesh, 12 + (index << 4));
    if (count <= index)
        return;

    uint tests = batch.x >> 21;
    bool kept = !(tests & 7);
    if (!kept)
    {
        Place place = PlaceAt(things, (batch.z & 0xffffff) << (batch.y & 0x200000 ? 6 : 4));
        place.at = FromCamera(place.at, sightCb[13]);
        float4 view[4] = {sightCb[0], sightCb[1], sightCb[2], sightCb[3]};
        float4 lens[4] = {sightCb[4], sightCb[5], sightCb[6], sightCb[7]};
        float4 sight[4] = {sightCb[22], sightCb[23], sightCb[24], sightCb[25]};
        float2 screen = asfloat(frameBuf.Load2(((ud[2].z & 3) << 2) + 0x44));
        bool toSun = (tests | ud[1].z >> 23) & 8;
        kept = Kept(Read(place, words), tests, 0.0, sightCb[10].xyz, toSun, view, lens, sight, screen);
    }
    List(kept, counter, (start << 4) & 0x7fff0, (batch.w & 0xffff0000) | index);
}

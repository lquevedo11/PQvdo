// one_view.hlsli: where each lane reads a view of its own out of the view heap, the wave opens one view at a time.
//
// `NonUniformResourceIndex` leaves it to the driver to sort out lanes that want different views at once. RX 7000 cards are lost in the sun's shadows
// by rays, whose programs open the textures and buffers of whatever each lane's ray met. In front of such a program this file sorts them itself: the
// first lane that waits names the next view, its number is bounded behind that, every lane that waits for the same one reads it and is through, and
// so on until none waits. So no view is opened by the number of a lane that has no work, or by one nobody has bounded.
//
// The build (`fruki-pack`, `build.rs`) compiles each source that includes `sun_uv_alpha.hlsli` or `trace_shadow_rays.hlsli` once more with this file
// in front, and an RX 7000 card's pack takes that form where the player asks for it (FRUKI_MOTOR_RADEON_ONE_VIEW=1). The sources stay as they are:
// `NonUniformResourceIndex(slot)` is an `OwnSlot` here, the functions they open views with give it back as it is, and it reads as the view would. On
// trial: nobody has run it on such a card yet.
#ifndef FRUKI_MOTOR_ONE_VIEW_INCLUDED
#define FRUKI_MOTOR_ONE_VIEW_INCLUDED

#define LANE_RAW OwnSlot
#define LANE_RAW_AT(slot) own_slot(slot)
#define LANE_PICTURE OwnSlot
#define LANE_PICTURE_AT(slot) own_slot(slot)
#include "view_heap_layout.hlsli"

// `read` of `view`, the `kind` at the lane's own `slot`. (The first lane is asked once more behind the test. There `next` is `slot` for all that come
// so far, a compiler may write the one for the other, and the view would be opened by a number that is not said to be one for all.)
#define ONE_VIEW(kind, read) \
    for (;;) \
    { \
        uint next = WaveReadLaneFirst(slot); \
        [branch] if (slot == next) \
        { \
            kind view = ResourceDescriptorHeap[min(WaveReadLaneFirst(next), NULL_SLOT)]; \
            read; \
            break; \
        } \
    }

// A lane's own place in the heap, read as the raw buffer or the picture that is there: what the sources ask of either, and no more.
struct OwnSlot
{
    uint slot;

    uint Load(uint at) { uint got = 0u; ONE_VIEW(ByteAddressBuffer, got = view.Load(at)) return got; }
    uint2 Load2(uint at) { uint2 got = 0u; ONE_VIEW(ByteAddressBuffer, got = view.Load2(at)) return got; }
    template<typename T> T Load(uint at) { T got = (T)0; ONE_VIEW(ByteAddressBuffer, got = view.Load<T>(at)) return got; }
    void GetDimensions(out uint bytes) { bytes = 0u; ONE_VIEW(ByteAddressBuffer, view.GetDimensions(bytes)) }

    float4 SampleLevel(SamplerState by, float2 uv, float level) { float4 got = 0.0f; ONE_VIEW(Texture2D<float4>, got = view.SampleLevel(by, uv, level)) return got; }
    void GetDimensions(out uint width, out uint height) { width = 0u; height = 0u; ONE_VIEW(Texture2D<float4>, view.GetDimensions(width, height)) }
};

// The same as a buffer with a format, whose `Load` gives something else.
struct OwnTexels
{
    uint slot;

    float4 Load(int at) { float4 got = 0.0f; ONE_VIEW(Buffer<float4>, got = view.Load(at)) return got; }
};

OwnSlot own_slot(uint slot) { OwnSlot own; own.slot = slot; return own; }
OwnTexels own_texels(OwnSlot own) { OwnTexels texels; texels.slot = own.slot; return texels; }

// The names the sources open views by. (Theirs, for a slot all lanes have, take a number and stay.)
OwnSlot heap_srv_raw(OwnSlot own) { return own; }
OwnSlot heap_ByteAddressBuffer(OwnSlot own) { return own; }
OwnSlot heap_tex2d(OwnSlot own) { return own; }
OwnSlot heap_Texture2D_float4(OwnSlot own) { return own; }
OwnTexels heap_buf(OwnSlot own) { return own_texels(own); }
OwnTexels heap_Buffer_float4(OwnSlot own) { return own_texels(own); }

// (`trace_shadow_rays.hlsli` has it for a texture, and asks for the finest level alone.)
uint2 spvTextureSize(OwnSlot own, uint level, out uint levels)
{
    uint slot = own.slot;
    uint2 size = 0u;
    levels = 0u;
    ONE_VIEW(Texture2D<float4>, view.GetDimensions(level, size.x, size.y, levels))
    return size;
}

#define NonUniformResourceIndex(slot) own_slot(slot)

#endif

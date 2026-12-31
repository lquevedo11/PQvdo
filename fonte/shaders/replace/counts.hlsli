// counts.hlsli: counts in a buffer whose view the title made as one of 32-bit integers (`RWBuffer<uint>`).
//
// The console's atomics take no notice of a view's format. The host's do: a raw access through a typed view is not
// defined, and what a card does with it is its own affair. The table of strides (fruki_shader::emit::SLOT_STRIDES, t255
// space1) marks such views: bit 31 for integers, bit 30 for signed ones, the stride below them. Through one of those
// the count is a typed one at the element, through any other view it is raw, as the translation has it
// (`with_typed_counts`). A typed view begins at an element, so its shift is 0.
#ifndef FRUKI_MOTOR_COUNTS_INCLUDED
#define FRUKI_MOTOR_COUNTS_INCLUDED

#define FRUKI_MOTOR_COUNT(NAME, OP)                                                            \
    uint NAME(ByteAddressBuffer strides, uint slot, uint at, uint value)                  \
    {                                                                                     \
        uint before = 0u;                                                                 \
        uint view = strides.Load<uint>(min(slot, 2097151u) * 4);                          \
        [branch] if ((view & 0xBFFFFFFFu) != 0x80000004u)                                 \
        {                                                                                 \
            RWByteAddressBuffer raw = ResourceDescriptorHeap[slot];                       \
            raw.OP(at, value, before);                                                    \
        }                                                                                 \
        else if ((view & 0x40000000u) != 0u)                                              \
        {                                                                                 \
            RWBuffer<int> counts = ResourceDescriptorHeap[slot];                          \
            int was = 0;                                                                  \
            OP(counts[at >> 2u], int(value), was);                                        \
            before = uint(was);                                                           \
        }                                                                                 \
        else                                                                              \
        {                                                                                 \
            RWBuffer<uint> counts = ResourceDescriptorHeap[slot];                         \
            OP(counts[at >> 2u], value, before);                                          \
        }                                                                                 \
        return before;                                                                    \
    }

FRUKI_MOTOR_COUNT(counted_add, InterlockedAdd)
FRUKI_MOTOR_COUNT(counted_max, InterlockedMax)

#endif

// heap_counts.hlsli: counts in the title's buffers of 32-bit integers with a format (`RWBuffer<uint>`), through the view heap.
//
// The renderer's view of such a buffer is a typed one, and Direct3D 12 does not define a raw atomic through that. NVIDIA's and AMD's cards
// do it; an Arc B580 loses what lies past the first quarter of the buffer. So the build compiles each source that includes this file a
// second time, with FRUKI_MOTOR_TYPED_COUNTS, for Intel's cards (`fruki-pack`, `Ours::code`). The usual form has the raw ones, as before.
//
// HEAP_COUNTS(raw, slot) stands for `raw(slot)`, the source's own function that opens a raw view, where atomics are called on it, and
// HEAP_COUNTS_VIEW for its type. A typed view begins on the title's own first element, so its slot has no shift.
//
// After Mandy's heap_atomics.hlsli by OreoFR (commit f01546813, GPL-3.0-or-later).
#ifndef FRUKI_MOTOR_HEAP_COUNTS_INCLUDED
#define FRUKI_MOTOR_HEAP_COUNTS_INCLUDED

#ifndef FRUKI_MOTOR_TYPED_COUNTS
#define HEAP_COUNTS_VIEW RWByteAddressBuffer
#define HEAP_COUNTS(raw, slot) raw(slot)
#else
void typed_add(uint slot, uint at, uint value, out uint was)
{
    RWBuffer<uint> view = ResourceDescriptorHeap[slot];
    InterlockedAdd(view[at >> 2u], value, was);
}

struct TypedCounts
{
    uint slot;
    void InterlockedAdd(uint at, uint value, out uint was) { typed_add(slot, at, value, was); }
};

TypedCounts typed_counts(uint slot)
{
    TypedCounts view;
    view.slot = slot;
    return view;
}

#define HEAP_COUNTS_VIEW TypedCounts
#define HEAP_COUNTS(raw, slot) typed_counts(slot)
#endif

#endif

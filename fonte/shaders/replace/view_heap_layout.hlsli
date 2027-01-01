#ifndef FRUKI_MOTOR_VIEW_HEAP_LAYOUT_INCLUDED
#define FRUKI_MOTOR_VIEW_HEAP_LAYOUT_INCLUDED

// The build supplies the descriptor count for each installed variant.
// Match descriptor::host::title_end and its reserved single and staged regions.
#ifndef FRUKI_MOTOR_VIEW_HEAP_SIZE
#define FRUKI_MOTOR_VIEW_HEAP_SIZE 1000000u
#endif
static const uint NULL_SLOT = FRUKI_MOTOR_VIEW_HEAP_SIZE - 1u;
static const uint TITLE_LIMIT = NULL_SLOT - 1u - (1u << 17u) - (1u << 18u);
static const uint HEAP_VIEW_SLOT = TITLE_LIMIT + 1u;

// A view whose slot is a lane's own, kept in a variable. (`one_view.hlsli`, in front of this file, has another.)
#ifndef LANE_RAW
#define LANE_RAW ByteAddressBuffer
#define LANE_RAW_AT(slot) ResourceDescriptorHeap[NonUniformResourceIndex(slot)]
#define LANE_PICTURE Texture2D<float4>
#define LANE_PICTURE_AT(slot) ResourceDescriptorHeap[NonUniformResourceIndex(slot)]
#endif

#endif

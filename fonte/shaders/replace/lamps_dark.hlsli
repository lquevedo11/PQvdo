// What a lamp's shadow is kept as, eight bits to a pixel of a tile: how much of the light comes through (0 to 63) over how many frames that was
// gathered for (0 to 3). Whatever lights the picture takes all eight for how much comes through: full shadow lets 1 to 3 parts of 255 by, and 7
// where the last sixty-third never went away. A tile that is dark all over has no eight bits, and lets nothing by. Beside a strong lamp the one is
// grey and the other black, in squares of 8 by 8 pixels.
//
// With FRUKI_MOTOR_LAMPS_DARK full shadow is nought there, and a nought read back was gathered for as long as any. Without it nothing changes.
#ifndef LAMPS_DARK_HLSLI
#define LAMPS_DARK_HLSLI
#ifdef FRUKI_MOTOR_LAMPS_DARK
uint lamp_kept(uint bits) { return bits < 8u ? 0u : bits; }
uint lamp_frames(uint bits) { return bits == 0u ? 3u : (bits & 3u); }
#else
uint lamp_kept(uint bits) { return bits; }
uint lamp_frames(uint bits) { return bits & 3u; }
#endif
#endif

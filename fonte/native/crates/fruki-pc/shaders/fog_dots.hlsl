// Takes the lone dots that one kind of card makes out of the fog the engine has just traced (src/render/smooth/fog.rs).
//
//   dxc -T cs_6_0 -E main -Gis -Fo fog_dots.dxil fog_dots.hlsl
//
// The engine traces its fog in tiles of 8 by 4 points, and there the first four of a tile come out far too blue. Its next step spreads every point
// over those around it, and then a dot looks like a light. Here it still has an edge, and one knows where to look: at the first four points in a row, or
// at two by two, whichever way such a card counts them. No other point is ever changed.
//
// A dot is far bluer, by its green, than every point of the ring around those eight. It takes the light, and the clearness, of the one in the ring that
// is as far away as it is. What passes through has to cross the ring, so a beam stays to the bit whichever way it goes; a light so small that all of it
// lies inside the ring does not, if it is that much bluer.
cbuffer Constants : register(b0) {
    // Which of the two numbers in `depths` says how far away a point is.
    uint second;
};
Texture2D<float2> depths : register(t0);
// (In place: what is read of other points is never one of those that are written.)
RWTexture2D<float4> light : register(u0);
RWTexture2D<float4> clear : register(u1);

// The dots seen are hundreds of times too blue. What the sun and the sky light differently is not eight times as blue from one point to the next.
static const float TIMES = 8.0;
// So far away it is the sky, wherever it is.
static const float SKY = 1e7;

float far(int2 p) {
    float2 d = depths[p];
    return second != 0 ? d.y : d.x;
}

// How blue a point is, by its green. (Black is 1.)
float hue(int2 p) {
    float2 c = light[p].gb;
    return (c.y + 1e-4) / (c.x + 1e-4);
}

[numthreads(4, 2, 1)]
void main(uint2 tile : SV_GroupID, uint2 lane : SV_GroupThreadID) {
    uint2 size;
    light.GetDimensions(size.x, size.y);
    int2 first = int2(tile) * int2(8, 4), p = first + int2(lane), from = p;
    // (Where there is no depth nothing was traced.)
    if (any(p >= int2(size)) || isnan(far(p))) return;
    float own = min(far(p), SKY), bluest = 0.0, off = 1e9;
    for (int y = -1; y <= 2; ++y) {
        for (int x = -1; x <= 4; ++x) {
            int2 q = first + int2(x, y);
            if ((x >= 0 && x < 4 && y >= 0 && y < 2) || any(q < 0) || any(q >= int2(size)) || isnan(far(q))) continue;
            bluest = max(bluest, hue(q));
            float apart = abs(min(far(q), SKY) - own);
            if (apart < off) {
                off = apart;
                from = q;
            }
        }
    }
    // (Light that is no number does not stay either: so no quick floats here, -Gis.)
    if (all(from == p) || hue(p) <= TIMES * bluest) return;
    light[p] = light[from];
    clear[p] = clear[from];
}

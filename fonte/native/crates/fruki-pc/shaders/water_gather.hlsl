// What water mirrors, gathered from the rays around each point (src/render/smooth/water.rs). After PengVIn's external/water.comp
// (GPL-3.0-or-later).
//
//   dxc -T cs_6_0 -E main -Fo water_gather.dxil water_gather.hlsl
//
// The engine sends one ray for each four points of its water and only blends the frames before over them. Here a point takes the light of the rays
// around it that fit the slope of its own wave, and of its own frames before what is not further from it than those rays are from each other.
// Points that are no water are left as they are.
cbuffer Constants : register(b0) {
    // From a point of the picture to its place: half the picture's width and height at a distance of one, then of depth.
    float4 projection;
    // The camera of the frame before: from a place seen by this one to that picture.
    float4 previous_x;
    float4 previous_y;
    float4 previous_z;
    // This one's axes, those across and up as long as half the picture at a distance of one.
    float4 right;
    float4 up;
    float4 forward;
    // By how much the engine holds bright light down.
    float weight;
    // There is no frame before.
    uint restarted;
    // The engine's two scales, if no memory of the card's has them.
    float in_scale_const;
    float out_scale_const;
    uint scales_const;
};
Texture2D<uint> rays : register(t0);
Texture2D<float2> distances : register(t1);
Texture2D<float4> radiance : register(t2);
Texture2D<float4> surfaces : register(t3);
Texture2D<float> depths : register(t4);
Texture2D<float4> adapted : register(t5);
Texture2D<float4> before : register(t6);
Texture2D<float4> surfaces_before : register(t7);
ByteAddressBuffer scales : register(t0, space1);
RWTexture2D<float4> after : register(u0);
RWTexture2D<uint> lit : register(u1);

static const uint UNTRACED = 1u << 29;
static const uint NONE = 0xffffffffu;
static const float FAR = 65504.0;
static const float SKY = 20000.0;
static const float3 LUMA = float3(0.2125, 0.7154, 0.0721);
// How many points across and down share a ray, and how many rays to each side of its own a point looks at.
static const int EACH = 2;
static const int2 REACH = int2(3, 2);
// How far the light of a ray carries, and that of the rays the frames before are held to, in rays.
static const float NEAR = 0.5;
static const float AROUND = 1.4;
// How many rays the frames before may count for, and how many those around do where few of the closest fit.
static const float MOST = 6.0;
static const float LEAN = 1e-4;
#define GROUP 4
#define SIDE_X 10
#define SIDE_Y 8
#define COUNT (SIDE_X * SIDE_Y)
// How much more of the water a point may cover down the picture than across.
static const float FLATTEST = 2.5;
// What a ray that does not fit the slope of a point still counts for.
static const float ANY = 0.003;
// How far a wave may move between two frames, in points.
static const float FASTEST = 6.0;

groupshared uint wet;
// Where a ray went, from the camera, and which of the points that share it sent it. Below 0 it has none.
groupshared float4 hits[COUNT];
// Its light, and how unlikely it was for the engine to send it that way.
groupshared float4 lights[COUNT];

struct Surface {
    float3 place;
    float3 normal;
    float alpha;
};

float3 octahedral(uint bits) {
    float2 xy = float2(bits & 4095u, (bits >> 12) & 4095u) * (2.0 / 4095.0) - 1.0;
    float3 n = float3(xy, 1.0 - abs(xy.x) - abs(xy.y));
    float fold = max(-n.z, 0.0);
    n.x += xy.x >= 0.0 ? -fold : fold;
    n.y += xy.y >= 0.0 ? -fold : fold;
    return normalize(n);
}

uint bytes(float3 encoded) {
    uint3 b = uint3(round(encoded * 255.0));
    return b.x | (b.y << 8) | (b.z << 16);
}

// R9G9B9E5, as the engine has it.
uint packed(float3 c) {
    c = clamp(c, 0.0, 65408.0);
    float peak = max(asfloat(0x37800000u), max(c.r, max(c.g, c.b)));
    uint bias = (asuint(peak) + 0x07804000u) & 0x7f800000u;
    precise float3 mantissa = c + asfloat(bias);
    uint3 m = asuint(mantissa) & 511u;
    return m.r | (m.g << 9) | (m.b << 18) | ((bias << 4) + 0x10000000u);
}

float2 size_of(Texture2D<float4> t) {
    float2 s;
    t.GetDimensions(s.x, s.y);
    return s;
}

float3 view_ray(float2 uv) {
    float2 clip = (uv * 2.0 - 1.0) * float2(1.0, -1.0);
    return clip.x * right.xyz + clip.y * up.xyz + forward.xyz;
}

float linear_depth(float depth) {
    return projection.w / (depth - projection.z);
}

bool surface_at(int2 q, float2 size, out Surface s) {
    s.place = 0.0;
    s.normal = float3(0.0, 0.0, 1.0);
    s.alpha = 1.0;
    // (Outside a texture all is nought, which is no water.)
    float4 has = surfaces.Load(int3(q, 0));
    float depth = depths.Load(int3(q, 0));
    if (all(has == 0.0) || !(depth > 0.0)) return false;
    float roughness = float(uint(round(has.a * 255.0)) & 63u) / 63.0;
    s.place = view_ray((float2(q) + 0.5) / size) * linear_depth(depth);
    s.normal = octahedral(bytes(has.rgb));
    s.alpha = max(roughness * roughness, 0.001);
    return true;
}

// How unlikely it is for a surface to send a ray to a place, from 1 at the middle of its lobe. The lobe falls with the square of this.
float unlikely(Surface s, float3 to) {
    float3 middle = normalize(to - s.place) - normalize(s.place);
    float along = dot(middle, s.normal), square = along * along;
    return along <= 0.0 ? 1e3 : 1.0 + (dot(middle, middle) - square) / (square * s.alpha * s.alpha);
}

float3 normal_at(Texture2D<float4> from, int2 q, int2 last, float3 other) {
    float4 has = from.Load(int3(clamp(q, int2(0, 0), last), 0));
    return all(has == 0.0) ? other : octahedral(bytes(has.rgb));
}

// How the way the water faces turns from one point to the next, and how far, squared, where it turns evenly: what changes with every point is
// ripples too fine to see, not a wave.
float turning(Texture2D<float4> from, int2 q, int2 last, float3 n, out float3 across, out float3 down) {
    float3 l = normal_at(from, q - int2(1, 0), last, n), r = normal_at(from, q + int2(1, 0), last, n);
    float3 u = normal_at(from, q - int2(0, 1), last, n), d = normal_at(from, q + int2(0, 1), last, n);
    across = (r - l) * 0.5;
    down = (d - u) * 0.5;
    float3 x = r + l - 2.0 * n, y = d + u - 2.0 * n;
    return max(max(dot(across, across) - dot(x, x) / 12.0, dot(down, down) - dot(y, y) / 12.0), 0.0);
}

float3 hold_down(float3 c, float k) { return c / (1.0 + k * dot(c, LUMA)); }
float3 let_go(float3 c, float k) { return c / max(1.0 - k * dot(c, LUMA), 0.001); }

void load(int at, int2 p, int2 count, float2 size, float k) {
    hits[at] = float4(0.0, 0.0, 0.0, -1.0);
    lights[at] = 0.0;
    if (any(p < 0) || any(p >= count)) return;
    uint ray = rays[p];
    if (ray == NONE || (ray & UNTRACED) != 0u) return;
    uint spot = (ray >> 24) & 3u;
    float3 colour = radiance[p].rgb;
    Surface s;
    // The engine leaves nought where it has no light for a ray, as for one that goes down into the water.
    if (all(colour == 0.0) || any(isnan(colour)) || any(isinf(colour))) return;
    if (!surface_at(p * EACH + int2(spot & 1u, spot >> 1), size, s)) return;
    float far = distances[p].x;
    float3 to = s.place + octahedral(ray) * (far > 0.0 && far < SKY ? far : SKY);
    hits[at] = float4(to, float(spot));
    lights[at] = float4(hold_down(max(colour, 0.0), k), unlikely(s, to));
}

// Where in the frame before the water faced the way it does here now, so that a wave takes its picture along.
float2 followed(float2 at, int2 last, float3 normal, float slack) {
    int2 q = int2(round(at));
    float3 then = normal_at(surfaces_before, q, last, normal), across, down;
    turning(surfaces_before, q, last, then, across, down);
    float3 miss = normal - then;
    float a = dot(across, across) + slack, b = dot(across, down), c = dot(down, down) + slack;
    float2 to = float2(dot(across, miss), dot(down, miss));
    float2 moved = float2(c * to.x - b * to.y, a * to.y - b * to.x) / (a * c - b * b);
    return float2(q) + moved * min(FASTEST / max(length(moved), 1e-6), 1.0);
}

[numthreads(8, 8, 1)]
void main(uint2 id : SV_DispatchThreadID, uint2 of : SV_GroupID, uint2 within : SV_GroupThreadID, uint index : SV_GroupIndex) {
    int2 q = int2(id);
    float2 size = size_of(surfaces);
    int2 last = int2(size) - 1;
    Surface s;
    bool water = surface_at(q, size, s) && all(q <= last);
    if (index == 0u) wet = 0u;
    GroupMemoryBarrierWithGroupSync();
    if (water) InterlockedOr(wet, 1u);
    GroupMemoryBarrierWithGroupSync();
    float2 scale = scales_const != 0u ? float2(in_scale_const, out_scale_const) : asfloat(scales.Load2(0));
    float k = scale.x * weight * adapted.Load(int3(0, 0, 0)).x;
    if (!(k > 0.0 && k < 1e30)) k = 0.0;
    if (wet != 0u) {
        uint2 count;
        rays.GetDimensions(count.x, count.y);
        int2 corner = int2(of) * GROUP - REACH;
        for (int i = int(index); i < COUNT; i += 64) load(i, corner + int2(i % SIDE_X, i / SIDE_X), int2(count), size, k);
    }
    GroupMemoryBarrierWithGroupSync();
    if (!water) {
        if (all(q <= last)) after[q] = 0.0;
        return;
    }
    float3 across, down;
    float rough = s.alpha * s.alpha, turns = turning(surfaces, q, last, s.normal, across, down);
    s.alpha = sqrt(rough + turns);
    // Water seen at a flat angle changes faster down the picture than across it.
    float flatness = clamp(length(s.place) / max(abs(s.place.z), 1e-3), 1.0, FLATTEST);
    float2 shape = float2(1.0 / flatness, flatness) * -0.5;
    int2 own = int2(within), middle = own / EACH + REACH;
    float2 spot = float2(own & 1) * 0.5 - 0.25;
    float4 sum = 0.0, mean = 0.0;
    float3 square = 0.0;
    [unroll] for (int y = -2; y <= 2; ++y) {
        // So flat that the rows furthest up and down hardly count.
        if (abs(y) == REACH.y && flatness == FLATTEST) continue;
        [unroll] for (int x = -3; x <= 3; ++x) {
            int at = (middle.y + y) * SIDE_X + middle.x + x;
            float4 hit = hits[at], light = lights[at];
            if (hit.w < 0.0) continue;
            float2 away = float2(x, y) + float2(int(hit.w) & 1, int(hit.w) >> 1) * 0.5 - 0.25 - spot;
            float part = min(light.a / unlikely(s, hit.xyz), 1.0), fits = part * part + ANY, far = dot(away * away, shape);
            if (abs(y) < REACH.y && abs(x) < REACH.x) sum += float4(light.rgb, 1.0) * fits * exp(far / (NEAR * NEAR));
            float w = fits * exp(far / (AROUND * AROUND));
            mean += float4(light.rgb, 1.0) * w;
            square += light.rgb * light.rgb * w;
        }
    }
    // Not one ray around: what the engine made of it stays.
    if (!(mean.a > 0.0)) {
        after[q] = 0.0;
        return;
    }
    mean.rgb /= mean.a;
    // Where no ray is close, the light of those around.
    float sure = sum.a + LEAN;
    float3 now = (sum.rgb + mean.rgb * LEAN) / sure;
    if (restarted == 0u) {
        float2 uv = (float2(q) + 0.5) / size;
        float z = dot(s.place, forward.xyz) / dot(forward.xyz, forward.xyz);
        float4 there = float4((uv * 2.0 - 1.0) * float2(1.0, -1.0) * projection.xy * z, z, 1.0);
        float2 at = (float2(dot(previous_x, there), dot(previous_y, there)) / dot(previous_z, there) * float2(0.5, -0.5) + 0.5) * size - 0.5;
        at = followed(at, last, s.normal, rough + 1e-7);
        int2 corner = int2(floor(at));
        float2 part = at - float2(corner);
        float slack = max(rough * 0.25 + turns, 1e-6);
        float4 old = 0.0;
        float total = 0.0, alike = 0.0;
        [unroll] for (int i = 0; i < 4; ++i) {
            int2 next = int2(i & 1, i >> 1), from = corner + next;
            if (any(from < 0) || any(from > last)) continue;
            float4 then = before.Load(int3(from, 0));
            if (!(then.a > 0.0)) continue;
            float3 turned = octahedral(bytes(surfaces_before.Load(int3(from, 0)).rgb)) - s.normal;
            float2 share = float2(next.x ? part.x : 1.0 - part.x, next.y ? part.y : 1.0 - part.y);
            float same = exp(-dot(turned, turned) / slack), w = (same + 1e-4) * share.x * share.y;
            old += float4(hold_down(then.rgb, k), then.a) * w;
            total += w;
            alike = max(alike, same);
        }
        if (total > 0.0) {
            old /= total;
            float3 loose = 2.0 * sqrt(max(square / mean.a - mean.rgb * mean.rgb, 0.0)) + 0.1 * mean.rgb;
            float kept = min(old.a, MOST) * alike;
            now = (clamp(old.rgb, mean.rgb - loose, mean.rgb + loose) * kept + now * sure) / (kept + sure);
            sure += kept;
        }
    }
    float held = scale.x * scale.y;
    if (!(held > 0.0 && held < 1e30)) held = 1.0;
    float3 colour = let_go(now, k);
    after[q] = float4(min(colour, FAR), sure);
    lit[q] = packed(colour * held);
}

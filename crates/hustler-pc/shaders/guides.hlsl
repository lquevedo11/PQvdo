// The guides of DLSS Ray Reconstruction (src/render/upscaler/rays.rs): what the engine drew into its G-buffer, as NVIDIA's denoiser wants it.
//
//   dxc -T cs_6_0 -E main -Fo guides.dxil guides.hlsl
//
// From LarpSandwich's larp-gpu/src/rrdecode.rs, which has it from larp, rickestrickster/larp, Fidelity and Foxhound's beer (GPL-3.0-or-later).
// Ours besides: the picture itself goes through here too, without the numbers that would stay in the denoiser's memory for good (color_out).

#define ROOT "RootConstants(num32BitConstants=40, b0), DescriptorTable(SRV(t0, numDescriptors=14), UAV(u0, numDescriptors=8))"
cbuffer Constants : register(b0)
{
    uint width;
    uint height;
    // HIT 1: a hit distance snapshot is bound; DEPTH_INVERTED 2: 1 near; DEPTH 4: depth is bound;
    // HIT_MIRROR 8: the snapshot holds the mirror image's view depth; SPECULAR_MV 16: write them
    uint flags;
    float near_plane;
    float far_plane;
    uint hit_width;
    uint hit_height;
    uint padding;
    float3 camera_right;
    float projection_x;
    float3 camera_up;
    float projection_y;
    float3 camera_forward;
    float padding2;
    // SPECULAR_MV: the last frame's camera axes in the world, w: this frame's eye along each
    // (a point x from this frame's eye is at dot(axis, x) + w in the last frame's view).
    float4 previous_right;
    float4 previous_up;
    float4 previous_forward;
    float2 previous_projection; // the last frame's view-to-clip [0][0] and [1][1]
    float2 mv_scale;            // a motion vector's value to render pixels (MV.Scale)
    uint layers;                // the LAYER_ bits (rays.rs)
    float water_bias;           // the water's roughness bias of the frame
    uint words_pitch;           // the reflection trace's hit words' texels across (0: not bound; not here yet)
    uint words_shift;           // and a pixel's texel is pixel >> words_shift
};

#define HIT 1u
#define DEPTH_INVERTED 2u
#define DEPTH 4u
#define HIT_MIRROR 8u
#define SPECULAR_MV 16u
#define LAYER_WATER 1u      // water_in, water_depth_in and water_hit_in are bound
#define LAYER_WATER_RAYS 2u // with LAYER_WATER: water_rays_in too
#define LAYER_GLASS 4u      // glass_in and glass_hit_in are bound
#define LAYER_GLASS_RAYS 8u // with LAYER_GLASS: glass_rays_in too
#define LAYER_ASIDE 16u     // the guides of what is behind the layers, whose place is only marked: 0 water, 0.5 glass in albedo_out.a

static const float FAR = 65504.0;

Texture2D<float4> albedo_in : register(t0);
Texture2D<float4> normals_in : register(t1);
Texture2D<float4> specular_in : register(t2);
// The reflections' hit distance (rays.rs): active guide size (half at GI-High, full at GI-Ultra), signed metres in red
// (with HIT_MIRROR the mirror image's view depth, signed).
Texture2D<float4> hit_in : register(t3);
Texture2D<float> depth_in : register(t4);
// The title's motion vectors at the render size (SPECULAR_MV).
Texture2D<float4> vectors_in : register(t5);
// The water (rays.rs): its surface (normal in rgb, roughness bits in alpha), depth, rays' distances and words.
Texture2D<float4> water_in : register(t6);
Texture2D<float> water_depth_in : register(t7);
Texture2D<float2> water_hit_in : register(t8);
Texture2D<uint> water_rays_in : register(t9);
// The glass: its layer (normal bits, roughness, depth), rays' distances and words.
Texture2D<uint2> glass_in : register(t10);
Texture2D<float2> glass_hit_in : register(t11);
Texture2D<uint> glass_rays_in : register(t12);
// The picture, as the upscaler is given it.
Texture2D<float4> color_in : register(t13);
RWTexture2D<float4> albedo_out : register(u0);
RWTexture2D<float4> normal_roughness_out : register(u1);
RWTexture2D<float4> specular_out : register(u2);
RWTexture2D<float> hit_distance_out : register(u3);
RWTexture2D<float2> specular_mv_out : register(u4);
// The reflection trace's hit words (three a texel) and the instances' pairs of transforms (not here yet):
// read only, null where words_pitch is 0.
RWStructuredBuffer<uint> hit_words : register(u5);
RWStructuredBuffer<uint> instance_pairs : register(u6);
RWTexture2D<float4> color_out : register(u7);

// Depth as rz: 1 at the near plane, 0 at the far one.
float rz_of(float d)
{
    return (flags & DEPTH_INVERTED) != 0u ? d : 1.0 - d;
}

// The distance along the view of rz; 0 at the far plane (the sky) and for no number.
float view_distance(float rz)
{
    bool ok = rz > 1e-6 && isfinite(rz);
    // Finite for an infinite far plane too (near/far = 0); planes come ordered from Rust.
    return ok ? near_plane / (rz + (1.0 - rz) * (near_plane / far_plane)) : 0.0;
}

float linear_depth(float d)
{
    return view_distance(rz_of(d));
}

// From the eye through the point `at` (pixels) of the screen: one along the view.
float3 ray_at(float2 at)
{
    float2 ndc = (at / float2(width, height) * 2.0 - 1.0) * float2(1.0, -1.0);
    return ndc.x / projection_x * camera_right + ndc.y / projection_y * camera_up + camera_forward;
}

// The title's 24-bit octahedral normal: green, blue, alpha bytes; 12 bits
// of u, then 12 of v, low byte first.
float3 oct24(float4 t)
{
    uint3 b = (uint3)round(saturate(t.yzw) * 255.0);
    uint u = b.x | ((b.y & 15u) << 8);
    uint v = (b.y >> 4) | (b.z << 4);
    float2 e = float2(u, v) * (2.0 / 4095.0) - 1.0;
    float3 n = float3(e, 1.0 - abs(e.x) - abs(e.y));
    float f = saturate(-n.z);
    n.x += n.x >= 0.0 ? -f : f;
    n.y += n.y >= 0.0 ? -f : f;
    return normalize(n);
}

// The same 24 bits as one word (the glass's), safe for a zero vector.
float3 oct_bits(uint p)
{
    float2 e = float2(p & 0xfffu, (p >> 12) & 0xfffu) * (2.0 / 4095.0) - 1.0;
    float3 n = float3(e, 1.0 - abs(e.x) - abs(e.y));
    float t = saturate(-n.z);
    n.x += n.x >= 0.0 ? -t : t;
    n.y += n.y >= 0.0 ? -t : t;
    float l = dot(n, n);
    return l > 1e-8 ? n * rsqrt(l) : float3(0.0, 0.0, 1.0);
}

float valid_sample(float value, float fallback)
{
    return isfinite(value) && value >= 0.0 ? value : fallback;
}

// Environment BRDF fit used by RR guide conversion. The input is
// the material's F0; NGX needs the view-dependent specular albedo.
float3 environment_brdf(float3 f0, float alpha, float n_dot_v)
{
    float nov = saturate(abs(n_dot_v));
    float3 x = float3(1.0, nov, nov * nov * nov);
    float3 y = float3(1.0, alpha, alpha * alpha * alpha);
    float2x2 bias_num = float2x2(0.99044, -1.28514, 1.29678, -0.755907);
    float3x3 bias_den = float3x3(1.0, 2.92338, 59.4188, 20.3225, -27.0302, 222.592, 121.563, 626.13, 316.627);
    float2x2 scale_num = float2x2(0.0365463, 3.32707, 9.0632, -9.04756);
    float3x3 scale_den = float3x3(1.0, 3.59685, -1.36772, 9.04401, -16.3174, 9.22949, 5.56589, 19.7886, -20.2123);
    float bias = dot(mul(bias_num, x.xy), y.xy) / dot(mul(bias_den, x), y);
    float scale = dot(mul(scale_num, x.xy), y.xy) / dot(mul(scale_den, float3(1.0, nov * nov, x.z)), y);
    bias *= saturate(f0.g * 50.0);
    return f0 * max(0.0, scale) + max(0.0, bias);
}

// Water or glass in front of a pixel's G-buffer surface (rays.rs):
// its depth as rz, its normal, roughness and reflectance (F0).
struct Layer
{
    bool on;
    bool glass;
    float rz;
    float3 normal;
    float roughness;
    float f0;
};

// The water surface's roughness bits: alpha's low six.
uint water_mask(float4 w)
{
    return (uint)(saturate(w.a) * 255.0 + 0.5) & 63u;
}

// The water's normal: 24 bits over red, green and blue, as the G-buffer's.
float3 water_normal(float4 w)
{
    uint3 b = (uint3)(saturate(w.rgb) * 255.0 + 0.5);
    return oct_bits(b.x | (b.y << 8) | (b.z << 16));
}

Layer no_layer(float rz)
{
    Layer l;
    l.on = false;
    l.glass = false;
    l.rz = rz;
    l.normal = float3(0.0, 0.0, 1.0);
    l.roughness = 1.0;
    l.f0 = 0.04;
    return l;
}

// The layer in front of pixel p's G-buffer surface at rz (0: the sky), if
// one is: the water where its surface is drawn and its depth is in front,
// the glass where its layer has a normal and its depth is in front; of the
// two, the nearer (the glass, as near).
Layer layer_at(int2 p, float rz)
{
    Layer l = no_layer(rz);
    int3 p3 = int3(p, 0);
    [branch] if ((layers & LAYER_WATER) != 0u)
    {
        float4 w = water_in.Load(p3);
        float wrz = rz_of(water_depth_in.Load(p3));
        uint mask = water_mask(w);
        if (any(w.rgb) && mask != 0u && wrz > 0.0 && wrz >= rz * 0.999)
        {
            l.on = true;
            l.rz = wrz;
            l.normal = water_normal(w);
            l.roughness = saturate((float)mask / 63.0 + water_bias);
            l.f0 = 0.02;
        }
    }
    [branch] if ((layers & LAYER_GLASS) != 0u)
    {
        uint2 g = glass_in.Load(p3);
        float grz = rz_of(asfloat(g.y));
        if ((g.x & 0xffffffu) != 0u && grz > 0.0 && grz >= rz * 0.999 && (!l.on || grz >= l.rz))
        {
            l.on = true;
            l.glass = true;
            l.rz = grz;
            l.normal = oct_bits(g.x & 0xffffffu);
            l.roughness = (float)((g.x >> 24) & 31u) / 31.0;
            l.f0 = 0.04;
        }
    }
    return l;
}

// A layer's ray at texel t: its distance (below 0: it left the scene), and
// whether it was traced this frame with a distance: by its word where the
// words are bound (the water's: not all ones, bit 29 clear; the glass's: bit
// 31 set, bit 29 clear), else by its distance not being 0.
float layer_ray(int2 t, bool glass, out bool traced)
{
    float d;
    uint word = 0u;
    bool words;
    [branch] if (glass)
    {
        d = glass_hit_in.Load(int3(t, 0)).x;
        words = (layers & LAYER_GLASS_RAYS) != 0u;
        if (words)
            word = glass_rays_in.Load(int3(t, 0));
        traced = !words || (word & 0xa0000000u) == 0x80000000u;
    }
    else
    {
        d = water_hit_in.Load(int3(t, 0)).x;
        words = (layers & LAYER_WATER_RAYS) != 0u;
        if (words)
            word = water_rays_in.Load(int3(t, 0));
        traced = !words || (word != 0xffffffffu && (word & 0x20000000u) == 0u);
    }
    traced = traced && d != 0.0 && (asuint(d) & 0x7f800000u) != 0x7f800000u;
    return d;
}

// The 24 texels around a layer's ray texel, nearest first.
static const int2 AROUND[24] = {
    int2(-1, 0), int2(1, 0), int2(0, -1), int2(0, 1),
    int2(-1, -1), int2(1, -1), int2(-1, 1), int2(1, 1),
    int2(-2, 0), int2(2, 0), int2(0, -2), int2(0, 2),
    int2(-2, -1), int2(-2, 1), int2(2, -1), int2(2, 1),
    int2(-1, -2), int2(1, -2), int2(-1, 2), int2(1, 2),
    int2(-2, -2), int2(2, -2), int2(-2, 2), int2(2, 2)
};

// A layer's rays' distance at pixel p (normal n): its texel's where its ray
// was traced this frame, else the nearest of the 24 texels around whose ray
// was, at a pixel of the layer (glass: facing within 18 degrees of n); FAR
// for a ray that left the scene, 0 for none (Beer's search).
float layer_distance(int2 p, bool glass, float3 n)
{
    uint2 size = uint2(width, height);
    uint2 grid = uint2(0u, 0u);
    [branch] if (glass)
        glass_hit_in.GetDimensions(grid.x, grid.y);
    else
        water_hit_in.GetDimensions(grid.x, grid.y);
    grid = max(grid, uint2(1u, 1u)); // (unbound: a null view reads 0, its distance 0, none)
    int2 centre = (int2)min((uint2)p * grid / size, grid - 1u);
    // A texel's pixels across: 1 at the render size, 2 at half of it.
    int2 step = (int2)max((size + grid / 2u) / grid, uint2(1u, 1u));
    bool own;
    float d = layer_ray(centre, glass, own);
    [branch] if (!own)
    {
        d = 0.0;
        [loop] for (uint i = 0u; i < 24u; ++i)
        {
            int2 t = centre + AROUND[i];
            int2 q = p + AROUND[i] * step;
            if (any(t < 0) || any(t >= (int2)grid) || any(q < 0) || any(q >= (int2)size))
                continue;
            bool traced;
            float o = layer_ray(t, glass, traced);
            [branch] if (traced)
            {
                bool of_layer;
                [branch] if (glass)
                {
                    uint2 g = glass_in.Load(int3(q, 0));
                    of_layer = (g.x & 0xffffffu) != 0u && rz_of(asfloat(g.y)) > 0.0;
                    if (of_layer)
                        of_layer = dot(n, oct_bits(g.x & 0xffffffu)) > 0.95;
                }
                else
                {
                    float4 w = water_in.Load(int3(q, 0));
                    of_layer = any(w.rgb) && water_mask(w) != 0u;
                }
                if (of_layer)
                {
                    d = o;
                    break;
                }
            }
        }
    }
    return d < 0.0 ? FAR : d;
}

// Where a point (from this frame's eye, world axes) was on the last frame's
// screen had it kept its place, in pixels; false behind that frame's eye.
bool previous_pixel(float3 x, out float2 at)
{
    float z = dot(previous_forward.xyz, x) + previous_forward.w;
    bool ahead = z > 1e-4;
    float2 ndc = float2(dot(previous_right.xyz, x) + previous_right.w, dot(previous_up.xyz, x) + previous_up.w)
                 * previous_projection / max(z, 1e-4);
    at = ahead ? float2(0.5 + 0.5 * ndc.x, 0.5 - 0.5 * ndc.y) * float2(width, height) : float2(0.0, 0.0);
    return ahead;
}

// The last frame's eye, from this frame's (in the world's axes): the rows
// hold this frame's eye along the last frame's axes.
float3 previous_eye()
{
    return -(previous_right.w * previous_right.xyz + previous_up.w * previous_up.xyz
             + previous_forward.w * previous_forward.xyz);
}

// Four words of the instances' pairs from word i.
float4 pair_row(uint i)
{
    return asfloat(uint4(instance_pairs[i], instance_pairs[i + 1u], instance_pairs[i + 2u], instance_pairs[i + 3u]));
}

// What the thing at h (from the eye) that pixel p's reflection ray hit moved
// by itself, from its place now to the last frame's: the motion of the
// ray-tracing instance the trace's hit words name at p's texel, between its
// transform now and the last frame's (not here yet; Fidelity's
// instance_motion). 0 where the words are not bound, the ray hit nothing, or
// the move is none or beyond 4 m.
float3 instance_motion(int2 p, float3 h)
{
    float3 moved = float3(0.0, 0.0, 0.0);
    [branch] if (words_pitch != 0u)
    {
        // (A texel past the words' rows reads 0: no hit.)
        uint2 t = (uint2)p >> words_shift;
        uint at = 3u * (t.y * words_pitch + min(t.x, words_pitch - 1u));
        uint instance = hit_words[at + 1u] >> 17;
        uint marks = hit_words[at + 2u];
        [branch] if ((marks & 0xa0000000u) == 0x80000000u && instance < instance_pairs[0])
        {
            uint i = 4u + 24u * instance;
            float4 n0 = pair_row(i);
            float4 n1 = pair_row(i + 4u);
            float4 n2 = pair_row(i + 8u);
            float4 b0 = pair_row(i + 12u);
            float4 b1 = pair_row(i + 16u);
            float4 b2 = pair_row(i + 20u);
            // The point in the instance's own space: the transform's inverse
            // (its rows' cofactors) of h less its translation.
            float3 c0 = cross(n1.xyz, n2.xyz);
            float volume = dot(n0.xyz, c0);
            float3 offset = h - float3(n0.w, n1.w, n2.w);
            float3 local = (c0 * offset.x + cross(n2.xyz, n0.xyz) * offset.y + cross(n0.xyz, n1.xyz) * offset.z) / volume;
            float3 was = float3(dot(b0.xyz, local) + b0.w, dot(b1.xyz, local) + b1.w, dot(b2.xyz, local) + b2.w);
            float3 step = was + previous_eye() - h;
            float reach = length(step);
            if (abs(volume) > 1e-12 && reach > 1e-4 * (1.0 + length(h)) && reach <= 4.0)
                moved = step;
        }
    }
    return moved;
}

// The specular motion vector at pixel p, in the units of the title's motion
// vectors: its own vector there plus how far the reflection's mirror image
// (on the view ray `ray`, one along the view, `hit` metres beyond the surface
// at view distance z, taken toward the surface as far as it is rough:
// Frostbite's specular dominant direction factor) moved on the last frame's
// screen from the surface itself; where the reflected thing is a moving
// ray-tracing instance (not under a layer: `plane`), with its motion mirrored
// across the surface (normal n). A flat mirror; the title's vector where
// that is not known (no surface, behind the last eye).
float2 specular_motion(int2 p, float z, float3 ray, float3 n, bool layer, float roughness, float hit)
{
    float2 mv = vectors_in.Load(int3(p, 0)).xy;
    float alpha = roughness * roughness;
    float smooth = saturate(1.0 - alpha);
    float follow = smooth * (sqrt(smooth) + alpha);
    float2 r = mv;
    [branch] if (z > 0.0 && follow > 0.0 && hit > 0.0)
    {
        float3 surface = z * ray;
        float3 dir = normalize(ray);
        float3 mirrored = float3(0.0, 0.0, 0.0);
        [branch] if (!layer && hit < FAR && roughness < 0.5 && dot(n, dir) < 0.0)
        {
            float3 thing = instance_motion(p, surface + reflect(dir, n) * hit);
            mirrored = thing - 2.0 * dot(thing, n) * n;
        }
        float3 image = surface + follow * (dir * min(hit, FAR) + mirrored);
        float2 from;
        float2 to;
        bool known = previous_pixel(surface, from);
        known = previous_pixel(image, to) && known;
        float2 moved = mv + (to - from) / mv_scale;
        if (known && all(isfinite(moved)))
            r = moved;
    }
    return r;
}

[RootSignature(ROOT)]
[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= width || id.y >= height)
        return;
    float4 picture = color_in[id.xy];
    color_out[id.xy] = float4(min(float3(valid_sample(picture.x, 0.0), valid_sample(picture.y, 0.0), valid_sample(picture.z, 0.0)), 65000.0), 1.0);
    bool smv = (flags & SPECULAR_MV) != 0u;
    bool has_depth = (flags & DEPTH) != 0u;
    float raw_depth = has_depth ? depth_in[id.xy] : 0.0;
    float3 alb = albedo_in[id.xy].rgb;
    float4 t = normals_in[id.xy];
    float3 s = specular_in[id.xy].rgb;
    bool clear = !any(alb) && !any(t) && !any(s);
    // Water or glass in front of the G-buffer's surface or the sky: the pixel's surface is the layer's.
    Layer layer = no_layer(0.0);
    [branch] if (has_depth && (layers & (LAYER_WATER | LAYER_GLASS)) != 0u)
        layer = layer_at(int2(id.xy), rz_of(raw_depth));
    float marked = 1.0;
    if ((layers & LAYER_ASIDE) != 0u)
    {
        marked = !layer.on ? 1.0 : layer.glass ? 0.5 : 0.0;
        layer = no_layer(0.0);
    }
    if (clear && !layer.on)
    {
        // A clear texel has no surface. Use neutral diffuse albedo and no
        // specular or normal guide, also when these textures were used last frame.
        albedo_out[id.xy] = float4(0.5, 0.5, 0.5, 1.0);
        normal_roughness_out[id.xy] = 0.0;
        specular_out[id.xy] = float4(0.0, 0.0, 0.0, 1.0);
        hit_distance_out[id.xy] = 64.0;
        // Nothing reflects there: the sky's own motion.
        if (smv)
            specular_mv_out[id.xy] = vectors_in.Load(int3(id.xy, 0)).xy;
        return;
    }
    alb = float3(valid_sample(alb.x, 0.0), valid_sample(alb.y, 0.0), valid_sample(alb.z, 0.0));
    if (!all(isfinite(t)) || any(t < 0.0))
        t = float4(0.0, 0.0, 8.0 / 255.0, 128.0 / 255.0); // Rough surface, normal near +Z.
    float3 normal = oct24(t);
    float rough = saturate(1.0 - t.x); // Red holds smoothness.
    s = saturate(float3(valid_sample(s.x, 0.0), valid_sample(s.y, 0.0), valid_sample(s.z, 0.0)));
    float3 squared = s * s;
    float3 f0 = squared * (2.0 - squared);
    if (layer.on)
    {
        normal = layer.normal;
        rough = layer.roughness;
        f0 = (float3)layer.f0;
        // Over the sky, the sky's albedo.
        if (clear)
            alb = float3(0.5, 0.5, 0.5);
    }
    float3 view_ray = ray_at(float2(id.xy) + 0.5);
    float3 ray = normalize(view_ray);
    float3 specular = environment_brdf(f0, rough * rough, dot(normal, -ray));
    // Behind a reflecting pane the room's diffuse albedo darkened (beer), so that Ray
    // Reconstruction is less likely to rebuild the room's edges over the reflection.
    if (layer.glass)
    {
        float fresnel = saturate(max(specular.r, max(specular.g, specular.b)));
        alb *= saturate(1.0 - saturate(fresnel * 2.5 + 0.35 * (1.0 - rough)));
    }
    albedo_out[id.xy] = float4(alb, marked);
    normal_roughness_out[id.xy] = float4(normal, rough);
    specular_out[id.xy] = float4(specular, 1.0);

    // The hit distance (after rickestrickster/larp's `DLSSD.SpecularHitDistance` fill, GPL-3.0): rough
    // surfaces (roughness 0.48 and up) hold a steady 64 m, so wide stochastic rays shimmer no history away;
    // glossy ones take a 5x5 harmonic mean of the active hit-distance snapshot around them, neighbours on another
    // depth left out (a linear-depth step over 4 %), faded in from 0.48 to 0.36. A layer takes its own rays'
    // distance, faded alike. The specular motion vectors take the mean unfaded (FAR beyond 64 m or unknown).
    float hit = 64.0;
    float mirror_hit = 0.0;
    float zc = has_depth ? linear_depth(raw_depth) : 0.0;
    [branch] if (layer.on)
    {
        float d = layer_distance(int2(id.xy), layer.glass, normal);
        if (d > 0.0)
        {
            hit = lerp(64.0, clamp(d, 0.12, 64.0), saturate((0.48 - rough) / 0.12));
            mirror_hit = d;
        }
        zc = view_distance(layer.rz);
    }
    else if ((flags & HIT) != 0u && (rough < 0.48 || smv) && hit_width > 0u && hit_height > 0u)
    {
        bool mirror = (flags & HIT_MIRROR) != 0u;
        int2 hit_max = int2(int(hit_width) - 1, int(hit_height) - 1);
        int2 full_max = int2(int(width) - 1, int(height) - 1);
        float2 uv = (float2(id.xy) + 0.5) / float2(width, height);
        int2 hc = clamp(int2(floor(uv * float2(hit_width, hit_height))), int2(0, 0), hit_max);
        float eps = zc > 0.0 ? max(zc * 0.04, 0.08) : 1e9;
        float inv_sum = 0.0;
        float w_sum = 0.0;
        [unroll] for (int dy = -2; dy <= 2; ++dy)
        {
            [unroll] for (int dx = -2; dx <= 2; ++dx)
            {
                int2 q = clamp(hc + int2(dx, dy), int2(0, 0), hit_max);
                float raw = hit_in.Load(int3(q, 0)).x;
                float d = abs(raw);
                if (!isfinite(raw) || d <= 0.001)
                    continue;
                float w = (dx == 0 && dy == 0) ? 3.0 : 1.0 / (1.0 + 0.5 * float(dx * dx + dy * dy));
                bool tested = has_depth && zc > 0.0 && (dx != 0 || dy != 0);
                [branch] if (tested || mirror)
                {
                    int2 dq = clamp(int2(((2u * uint2(q) + 1u) * uint2(width, height) - 1u) / (2u * uint2(hit_width, hit_height))), int2(0, 0), full_max);
                    float zq = has_depth ? linear_depth(depth_in.Load(int3(dq, 0))) : 0.0;
                    if (tested && (zq <= 0.0 || abs(zq - zc) > eps))
                        continue;
                    // GI Ultra: the mirror image's view depth; the hit distance is the stretch of
                    // the view ray beyond the surface (Fidelity's mirror_distance).
                    [branch] if (mirror)
                    {
                        if (d >= FAR)
                            d = FAR;
                        else if (zq > 0.0)
                            d = (d - zq) * length(ray_at(float2(dq) + 0.5));
                        else
                            d = 0.0;
                        if (!(d > 1e-3))
                            continue;
                    }
                }
                inv_sum += w / clamp(d, 0.12, 64.0);
                w_sum += w;
            }
        }
        if (inv_sum > 0.0)
        {
            float mean = clamp(w_sum / inv_sum, 0.12, 64.0);
            if (rough < 0.48)
                hit = lerp(64.0, mean, saturate((0.48 - rough) / 0.12));
            mirror_hit = mean >= 63.9 ? FAR : mean;
        }
    }
    hit_distance_out[id.xy] = hit;
    [branch] if (smv)
        specular_mv_out[id.xy] = specular_motion(int2(id.xy), zc, view_ray, normal, layer.on, rough, mirror_hit > 0.0 ? mirror_hit : FAR);
}

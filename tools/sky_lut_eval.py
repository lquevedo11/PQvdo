#!/usr/bin/env python
"""CPU evaluator of crates/hustler-pc/shaders/sky_lut.hlsl `main` (docs/PC_SKYLUT.md).

Reads the files LARP_PC_SKY_INPUTS=<folder> wrote (b10.bin, b11.bin, raw.bin,
tex.bin, tex_engine.bin, engine_lut.bin, ours_lut.bin, inputs.json), evaluates
the 16 threads of the dispatch with the HLSL's math in float32, and compares the
16 R10G10B10A2 texels with the engine's.

    python tools/sky_lut_eval.py <folder>            # every texture x sampler, summary + best table
    python tools/sky_lut_eval.py <folder> --trace 0  # also every intermediate of thread 0
    python tools/sky_lut_eval.py --selftest          # synthetic inputs, checks the evaluator runs

The shader's loads are byte-address loads (a load past the end of a buffer
reads 0, as a D3D12 root SRV buffer does within its view); the texture is
sampled at LOD 0 with either a linear or a point sampler, clamped. Floats are
rounded to 32 bits after every operation; `mad` is a fused multiply-add (one
rounding), `cos` and `exp2` are the library functions rounded to 32 bits (a GPU's
differ in the last bits; the texels are 10 bits, so that does not show).
"""
import json
import math
import os
import struct
import sys

_P = struct.Struct("<f")
INF = math.inf


def f32(x):
    try:
        return _P.unpack(_P.pack(x))[0]
    except OverflowError:
        return math.copysign(INF, x)


def K(x):
    return f32(x)


def bits(x):
    return struct.unpack("<I", _P.pack(x))[0]


def unbits(u):
    return _P.unpack(struct.pack("<I", u & 0xFFFFFFFF))[0]


def A(a, b):
    return f32(a + b)


def S(a, b):
    return f32(a - b)


def M(a, b):
    return f32(a * b)


def mad(a, b, c):
    # fused: the product of two float32 is exact in a double
    return f32(a * b + c)


def div(a, b):
    try:
        return f32(a / b)
    except ZeroDivisionError:
        if a != a or a == 0:
            return math.nan
        neg = (math.copysign(1, a) < 0) != (math.copysign(1, b) < 0)
        return -INF if neg else INF


def sqrt(a):
    if a != a or a < 0:
        return math.nan
    return f32(math.sqrt(a))


def rsqrt(a):
    s = sqrt(a)
    return div(1.0, s) if s == s else math.nan


def hmax(a, b):  # HLSL max: a NaN operand loses
    if a != a:
        return b
    if b != b:
        return a
    return a if a > b else b


def sat(a):
    if a != a:
        return 0.0
    return 0.0 if a < 0 else (1.0 if a > 1 else a)


def exp2(a):
    if a != a:
        return math.nan
    try:
        return f32(2.0 ** a)
    except OverflowError:
        return INF


def cos(a):
    if a != a or math.isinf(a):
        return math.nan
    return f32(math.cos(a))


def trunc(a):
    return float(math.trunc(a)) if math.isfinite(a) else a


def rnd(a):  # HLSL round(): to nearest, ties to even
    if not math.isfinite(a):
        return a
    return float(round(a))


def over(a, b):
    return 0.0 if a == 0.0 else M(a, b)


# ---- the byte-address loads ------------------------------------------------

def ld(buf, off, n):
    out = []
    for i in range(n):
        at = off + 4 * i
        out.append(_P.unpack_from(buf, at)[0] if at + 4 <= len(buf) else 0.0)
    return out


# ---- the texture and the sampler -------------------------------------------

def decode(w):
    return ((w & 1023) / 1023.0, ((w >> 10) & 1023) / 1023.0, ((w >> 20) & 1023) / 1023.0)


class Tex:
    def __init__(self, data, width, height, pitch):
        self.w, self.h = width, height
        self.words = []
        for y in range(height):
            row = struct.unpack_from("<%dI" % width, data, y * pitch)
            self.words.append([decode(v) for v in row])

    def at(self, x, y):
        return self.words[min(max(y, 0), self.h - 1)][min(max(x, 0), self.w - 1)]

    def sample(self, u, v, mode):
        if u != u:
            u = 0.0
        if v != v:
            v = 0.0
        u = min(max(u, -1.0e9), 1.0e9)  # +-infinity clamps to the edge texel
        v = min(max(v, -1.0e9), 1.0e9)
        if mode == "point":
            return self.at(int(math.floor(u * self.w)), int(math.floor(v * self.h)))
        x = u * self.w - 0.5
        y = v * self.h - 0.5
        x0, y0 = math.floor(x), math.floor(y)
        fx, fy = x - x0, y - y0
        x0, y0 = int(x0), int(y0)
        out = []
        for c in range(3):
            a = self.at(x0, y0)[c] * (1 - fx) + self.at(x0 + 1, y0)[c] * fx
            b = self.at(x0, y0 + 1)[c] * (1 - fx) + self.at(x0 + 1, y0 + 1)[c] * fx
            out.append(f32(a * (1 - fy) + b * fy))
        return tuple(out)


# ---- the shader ------------------------------------------------------------

PI = K(3.1415927)
HALF_PI = K(1.5707964)


def pre(u15, b10, raw):
    """Everything up to f123 that a lane computes by itself."""
    d = {}
    f17 = M(f32(u15), K(0.06666667))
    f18 = M(f17, f17)
    f19 = M(f18, f18)
    r30 = ld(b10, 16, 2)
    r33 = ld(b10, 32, 1)[0]
    r52 = ld(raw, 236, 3)
    f56 = M(f19, K(8.0e3))
    f58 = A(r33, hmax(K(0.0005), mad(f19, K(8.0), K(1.0000001e-05))))
    f59 = mad(f58, f58, K(5.0000006e-07))
    f62 = rsqrt(f59)
    f63 = hmax(0.0, mad(r33, -r33, f59))
    f64 = M(f62, K(0.0005))
    f66 = sqrt(f63)
    f69 = mad(r52[2], M(f58, f62), mad(r52[0], f64, M(r52[1], f64)))
    f70 = abs(f69)
    f75 = sqrt(S(1.0, f70))
    f76 = mad(f70, mad(f70, mad(f70, K(-0.0187293), K(0.074261)), K(-0.2121144)), K(1.5707288))
    f77 = M(r33, r33)
    b78 = f66 == 0.0
    f83 = sqrt(f59)
    f85 = mad(r30[1], K(-0.5), mad(-f75, f76, PI) if not (f69 >= 0.0) else M(f75, f76))
    b86 = r33 >= 0.0 and b78
    d.update(f17=f17, f19=f19, r30=r30, r33=r33, r52=r52, f56=f56, f58=f58, f59=f59, f63=f63,
             f66=f66, f69=f69, f77=f77, b78=b78, f83=f83, f85=f85, b86=b86)
    return d


def f123_of(d, b88):
    if not b88:
        return HALF_PI
    r33, f63, b78, b86 = d["r33"], d["f63"], d["b78"], d["b86"]
    f93 = over(r33, rsqrt(f63))
    f95 = abs(f93)
    b98 = not (f95 <= 1.0)
    f101 = div(1.0, f95) if b98 else abs(f93)
    f102 = M(f101, f101)
    f107 = mad(mad(mad(mad(f102, K(0.0208351), K(-0.085133)), f102, K(0.180141)), f102, K(-0.3302995)), f102, K(0.999866))
    u113 = mad(-f101, f107, HALF_PI) if b98 else M(f101, f107)
    sgn = -u113 if not (f93 >= 0.0) else u113
    f120 = K(4.712389) if (b78 and r33 < 0.0) else S(PI, sgn)
    return HALF_PI if b86 else f120


def lane(u15, b10, b11, raw, tex, mode, b88, trace=None):
    d = pre(u15, b10, raw)
    f123 = f123_of(d, b88)
    f59, f83, f77 = d["f59"], d["f83"], d["f77"]
    f66, f85 = d["f66"], d["f85"]
    acc = [0.0, 0.0, 0.0]  # x (f160), y (f159), z (f158)
    steps = []
    if f85 <= f123:
        r133 = ld(b10, 80, 1)[0]
        r136 = ld(b10, 208, 2)
        r30 = d["r30"]
        f138 = M(r30[1], K(0.125))
        f139 = mad(K(0.0625), r30[1], f85)
        f140 = div(1.0, f138)
        f143 = M(r133, r133)
        f144 = hmax(0.0, mad(r133, r133, -f77))
        f149 = over(f66, rsqrt(f144))
        f150 = S(r133, f83)
        f153 = div(1.0, S(A(sqrt(f144), f66), f150))
        for idx in range(8):
            f162 = mad(float(idx), f138, f139)
            if f162 > f123:
                break
            f169 = mad(f162, K(0.15915494), -trunc(M(f162, K(0.15915494))))
            f170 = S(f123, f162)
            f174 = cos(M(S(f169, rnd(f169)), K(6.2831855)))
            f182 = S(hmax(0.0, mad(-f174, f83, sqrt(mad(f59, mad(f174, f174, -1.0), f143)))), f150)
            uv = (over(f182, f153), f149)
            r = tex.sample(uv[0], uv[1], mode)
            f193 = sat(over(f170, f140))
            acc = [mad(r[0], f193, acc[0]), mad(r[1], f193, acc[1]), mad(r[2], f193, acc[2])]
            steps.append((idx, f162, f182, uv, r, f193))
        f311 = M(r136[1], K(0.125))
        f318, f317, f316 = M(f311, acc[0]), M(f311, acc[1]), M(f311, acc[2])
        d.update(r133=r133, r136=r136, f138=f138, f149=f149, f150=f150, f153=f153, f311=f311)
    else:
        f316 = f317 = f318 = 0.0
    r320 = ld(raw, 600, 2)
    r333 = ld(b11, 2320, 3)
    r337 = ld(b11, 896, 3)
    r343 = ld(b11, 1056, 3)
    r348 = ld(b11, 1072, 3)
    r353 = ld(b11, 1136, 4)
    r361 = ld(b11, 928, 3)
    r368 = ld(b11, 2176, 4)
    f355 = A(r333[2], d["f56"])
    f359 = S(sqrt(mad(f355, f355, mad(r320[0], r320[0], M(r320[1], r320[1])))), r333[2])
    f372 = sat(mad(-S(f359, r343[0]), r343[1], 1.0))
    f375 = sat(mad(-S(f359, r348[0]), r348[1], 1.0))
    f388 = mad(r348[2], M(M(f375, f375), f375), M(r343[2], M(M(f372, f372), f372)))
    NL = K(-1.442695)
    f402 = over(f318, exp2(M(M(r353[3], M(r337[0], NL)), f388)))
    f406 = over(f317, exp2(M(M(r353[3], M(r337[1], NL)), f388)))
    f413 = over(f316, exp2(M(M(r353[3], M(r337[2], NL)), f388)))
    out = (over(f402, exp2(M(r368[3], M(r361[0], NL)))),
           over(f406, exp2(M(r368[3], M(r361[1], NL)))),
           over(f413, exp2(M(r368[3], M(r361[2], NL)))))
    if trace is not None:
        d.update(f123=f123, f359=f359, f388=f388, sums=acc, pre_exp=(f318, f317, f316),
                 r320=r320, r333=r333, r337=r337, r343=r343, r348=r348, r353=r353, r361=r361, r368=r368)
        trace.append((d, steps))
    return out


def encode(c):
    """R10G10B10A2_UNORM store of (r, g, b) with alpha 0."""
    v = [int(rnd(sat(x) * 1023.0)) for x in c]
    return v[0] | (v[1] << 10) | (v[2] << 20)


def evaluate(b10, b11, raw, tex, mode, trace_lane=None):
    """The 16 lanes of the (1,1,1) dispatch: returns [(rgb, word)]."""
    pres = [pre(i, b10, raw) for i in range(16)]
    b88 = any(not p["b86"] for p in pres)  # WaveActiveAnyTrue(!b86) over the 16 lanes
    results = []
    traces = []
    for i in range(16):
        rgb = lane(i, b10, b11, raw, tex, mode, b88, traces if i == trace_lane else None)
        results.append((rgb, encode(rgb)))
    return results, traces, b88


# ---- files and the report --------------------------------------------------

def unpack_word(w):
    return (w & 1023, (w >> 10) & 1023, (w >> 20) & 1023)


def report(results, engine, title):
    exact = 0
    worst = 0
    for i, (rgb, w) in enumerate(results):
        e = engine[i]
        if w == e:
            exact += 1
        worst = max(worst, max(abs(a - b) for a, b in zip(unpack_word(w), unpack_word(e))))
    return exact, worst


def table(results, engine, ours):
    print("  texel  computed(word)  engine(word)   computed rgb                engine rgb                  diff(10-bit steps)  hlsl-on-gpu(ours)")
    for i, (rgb, w) in enumerate(results):
        e = engine[i]
        er = tuple(c / 1023.0 for c in unpack_word(e))
        df = tuple(a - b for a, b in zip(unpack_word(w), unpack_word(e)))
        o = "%08x" % ours[i] if ours else "-"
        print("  %2d     %08x        %08x      [%.4f %.4f %.4f]   [%.4f %.4f %.4f]   %s   %s" % (
            i, w, e, rgb[0], rgb[1], rgb[2], er[0], er[1], er[2], df, o))


def words_of(path, n=None):
    data = open(path, "rb").read()
    ws = list(struct.unpack("<%dI" % (len(data) // 4), data[: len(data) // 4 * 4]))
    return ws[:n] if n else ws


def load_tex(folder, meta, key):
    t = meta.get(key)
    if not t:
        return None
    data = open(os.path.join(folder, t["file"]), "rb").read()
    if t.get("dxgi_format") not in (24, 25, None):
        print("note: %s has DXGI format %s; only R10G10B10A2 (24) is decoded" % (key, t.get("dxgi_format")))
    return Tex(data, t["width"], t["height"], t["row_pitch_in_file"])


def dump_trace(traces):
    for d, steps in traces:
        print("trace of thread:")
        for k in sorted(d):
            print("   %-10s %s" % (k, d[k]))
        for s in steps:
            print("   step %d: pos %.6g dist %.6g uv (%.6g, %.6g) sample %s weight %.6g" % (s[0], s[1], s[2], s[3][0], s[3][1], s[4], s[5]))


def summary_of_loads(b10, b11, raw):
    print("what the shader reads (byte offset: value):")
    for name, buf, offs in (("b10", b10, (16, 20, 32, 80, 208, 212)), ("raw", raw, (236, 240, 244, 600, 604)),
                            ("b11", b11, (896, 900, 904, 928, 932, 936, 1056, 1060, 1064, 1072, 1076, 1080, 1136, 1140, 1144, 1148, 2176, 2180, 2184, 2188, 2320, 2324, 2328))):
        vals = ld(buf, offs[0], 1)
        print("  %-3s %s" % (name, "  ".join("+%d: %.6g" % (o, ld(buf, o, 1)[0]) for o in offs)))


def run_folder(folder, trace_lane):
    meta = json.load(open(os.path.join(folder, "inputs.json")))
    b10 = open(os.path.join(folder, "b10.bin"), "rb").read()
    b11 = open(os.path.join(folder, "b11.bin"), "rb").read()
    raw = open(os.path.join(folder, "raw.bin"), "rb").read()
    engine = words_of(os.path.join(folder, "engine_lut.bin"), 16)
    ours = words_of(os.path.join(folder, "ours_lut.bin"), 16)
    print("run %s, chain %s, groups %s, root constants %s" % (meta.get("run"), meta.get("chain"), meta.get("groups"), meta.get("root_constants")))
    print("engine LUT words: %s" % " ".join("%08x" % w for w in engine))
    print("ours (PC renderer) words: %s" % " ".join("%08x" % w for w in ours))
    summary_of_loads(b10, b11, raw)
    texes = [(k, load_tex(folder, meta, k)) for k in ("tex", "tex_engine")]
    texes = [(k, t) for k, t in texes if t]
    for k, t in texes:
        flat = [px for row in t.words for px in row]
        print("texture %-10s %dx%d: max rgb (%.4f %.4f %.4f), %d of %d texels non-zero%s" % (
            k, t.w, t.h, max(p[0] for p in flat), max(p[1] for p in flat), max(p[2] for p in flat),
            sum(1 for p in flat if p != (0.0, 0.0, 0.0)), len(flat),
            "   <- an all-zero input texture alone makes the LUT 0 (the chain's ring is ours: CS_Transmittance from b10)" if not any(flat) else ""))
    best = None
    print("\nconfigurations (exact texels of 16, worst channel difference in 10-bit steps):")
    for k, t in texes:
        for mode in ("linear", "point"):
            results, traces, b88 = evaluate(b10, b11, raw, t, mode)
            exact, worst = report(results, engine, k)
            print("  texture %-10s sampler %-6s: exact %2d/16, worst %4d steps   (b88=%s)" % (k, mode, exact, worst, b88))
            if best is None or (exact, -worst) > (best[0], -best[1]):
                best = (exact, worst, k, mode, results, t)
    if best:
        print("\nbest: texture %s, sampler %s" % (best[2], best[3]))
        table(best[4], engine, ours)
        if trace_lane is not None:
            _, traces, _ = evaluate(b10, b11, raw, best[5], best[3], trace_lane)
            dump_trace(traces)
    else:
        print("no texture files in the folder")


def selftest():
    # earth-like constants, a flat texture: only that the evaluator runs and gives numbers in 0..1
    b10 = bytearray(240)
    struct.pack_into("<f", b10, 16, 0.0093)
    struct.pack_into("<f", b10, 20, 0.0093)
    struct.pack_into("<f", b10, 32, 6360.0)
    struct.pack_into("<f", b10, 80, 6460.0)
    struct.pack_into("<f", b10, 208, 1.0)
    struct.pack_into("<f", b10, 212, 8.0)
    b11 = bytearray(3424)
    raw = bytearray(2044)
    struct.pack_into("<3f", raw, 236, 0.3, 0.2, 0.93)
    for off, vals in ((896, (0.01, 0.02, 0.04)), (928, (0.0, 0.0, 0.0)), (1056, (0.0, 0.001, 1.0)), (1072, (0.0, 0.001, 1.0)),
                      (1136, (0, 0, 0, 1.0)), (2176, (0, 0, 0, 1.0))):
        struct.pack_into("<%df" % len(vals), b11, off, *vals)
    data = struct.pack("<%dI" % (256 * 64), *([0x3FFFFFFF & ((900 << 20) | (900 << 10) | 900)] * (256 * 64)))
    tex = Tex(data, 256, 64, 1024)
    for mode in ("linear", "point"):
        results, traces, b88 = evaluate(bytes(b10), bytes(b11), bytes(raw), tex, mode, 5)
        assert len(results) == 16
        print(mode, ["%08x" % w for _, w in results][:4], "b88", b88)
        assert all(math.isfinite(c) for rgb, _ in results for c in rgb)
    assert encode((1.0, 0.0, 0.5)) == 1023 | (0 << 10) | (512 << 20) or encode((1.0, 0.0, 0.5)) == 1023 | (511 << 20)
    assert encode((0.9511, 0.8915, 0.7713)) == 0x315E43CD & 0x3FFFFFFF, hex(encode((0.9511, 0.8915, 0.7713)))
    print("selftest ok")


if __name__ == "__main__":
    args = sys.argv[1:]
    if not args or args[0] in ("-h", "--help"):
        print(__doc__)
        sys.exit(0)
    if args[0] == "--selftest":
        selftest()
        sys.exit(0)
    tl = int(args[args.index("--trace") + 1]) if "--trace" in args else None
    run_folder(args[0], tl)

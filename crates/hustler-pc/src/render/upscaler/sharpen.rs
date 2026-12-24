//! AMD FidelityFX RCAS / CAS sharpening compute pass for DLSS & DLSS Ray Reconstruction output.
//!
//! When `upscaler_sharpening > 0`, DLSS writes into a scratch UAV texture of the same size and
//! format as the engine's output, then this pass reads the scratch texture as SRV and writes the
//! sharpened image straight into the engine's output UAV (zero extra copy).
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{Interface, PCSTR, s};

use crate::d3d::err;

/// Sharpening filter: `0` = AMD RCAS (default, anti-ringing), `1` = AMD CAS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum Mode {
    Rcas = 0,
    Cas = 1,
}

impl Mode {
    fn from_u32(v: u32) -> Self {
        if v == 1 { Self::Cas } else { Self::Rcas }
    }

    fn index(self, hdr: bool) -> usize {
        (self as usize) * 2 + usize::from(hdr)
    }
}

static ASKED: AtomicU32 = AtomicU32::new(0);
static MODE: AtomicU32 = AtomicU32::new(Mode::Rcas as u32);
static GIVEN_UP: OnceLock<String> = OnceLock::new();
static PASS: OnceLock<Option<Pass>> = OnceLock::new();

pub(crate) fn ask(strength: Option<f64>) {
    let s = strength.filter(|v| v.is_finite()).map_or(0.0, |v| v.clamp(0.0, 1.0) as f32);
    ASKED.store(s.to_bits(), Relaxed);
}

pub(crate) fn ask_mode(mode: Option<f64>) {
    let m = mode.map_or(0, |v| v.round() as u32);
    MODE.store(Mode::from_u32(m) as u32, Relaxed);
}

pub(super) fn strength() -> f32 {
    f32::from_bits(ASKED.load(Relaxed))
}

fn mode() -> Mode {
    Mode::from_u32(MODE.load(Relaxed))
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    width: u32,
    height: u32,
    strength: f32,
    _pad: u32,
}

const VIEWS: u32 = 64;

const SHADER_BODY: &str = r#"
cbuffer Params : register(b0) {
    uint g_width;
    uint g_height;
    float g_strength;
    uint g_pad;
};

Texture2D<float4> g_src : register(t0);
RWTexture2D<float4> g_dst : register(u0);

float3 sanitize(float3 c) {
    return float3(
        (c.r > 0.0) ? min(c.r, 65000.0) : 0.0,
        (c.g > 0.0) ? min(c.g, 65000.0) : 0.0,
        (c.b > 0.0) ? min(c.b, 65000.0) : 0.0
    );
}

float max3(float3 v) {
    return max(v.r, max(v.g, v.b));
}

float4 load_clamped(int2 p) {
    int2 max_coord = max(int2((int)g_width - 1, (int)g_height - 1), int2(0, 0));
    int2 q = clamp(p, int2(0, 0), max_coord);
    return g_src.Load(int3(q, 0));
}

float3 to_work(float3 c) {
#if SHARPEN_HDR
    float m = max3(c);
    float tm = sqrt(m / (1.0 + m));
    return (m > 1e-6) ? c * (tm / m) : float3(0.0, 0.0, 0.0);
#else
    return saturate(c);
#endif
}

float3 from_work(float3 t, float max_linear) {
#if SHARPEN_HDR
    t = max(t, 0.0);
    float tm = max3(t);
    if (tm <= 1e-6) {
        return float3(0.0, 0.0, 0.0);
    }
    float u = min(tm, 0.9999);
    float u2 = u * u;
    float m = u2 / max(1.0 - u2, 1e-4);
    m = min(m, max_linear * 1.25 + 0.25);
    return t * (m / tm);
#else
    return saturate(t);
#endif
}

float fast_luma(float3 c) {
    return 0.25 * c.r + 0.5 * c.g + 0.25 * c.b;
}

#if !SHARPEN_CAS
float3 rcas_filter(float3 b, float3 d, float3 e, float3 f, float3 h, float s) {
    float bL = fast_luma(b);
    float dL = fast_luma(d);
    float eL = fast_luma(e);
    float fL = fast_luma(f);
    float hL = fast_luma(h);

    float nz = 0.25 * (bL + dL + fL + hL) - eL;
    float maxL = max(max(max(bL, dL), max(fL, hL)), eL);
    float minL = min(min(min(bL, dL), min(fL, hL)), eL);
    nz = saturate(abs(nz) * rcp(max(maxL - minL, 1e-5)));
    nz = -0.5 * nz + 1.0;

    float3 mn4 = min(min(b, d), min(f, h));
    float3 mx4 = max(max(b, d), max(f, h));

    float3 hitMin = min(mn4, e) * rcp(max(4.0 * mx4, 1e-5));
    float3 hitMax = (1.0 - max(mx4, e)) * rcp(min(4.0 * mn4 - 4.0, -1e-5));
    float3 lobeRGB = max(-hitMin, hitMax);

    float lobe = max(-0.1875, min(max3(lobeRGB), 0.0)) * s * nz;
    return (lobe * (b + d + f + h) + e) * rcp(4.0 * lobe + 1.0);
}
#endif

[numthreads(8, 8, 1)]
void main(uint3 tid : SV_DispatchThreadID) {
    if (tid.x >= g_width || tid.y >= g_height) {
        return;
    }
    int2 pos = int2(tid.xy);
    float4 center = load_clamped(pos);
    float3 b_lin = sanitize(load_clamped(pos + int2( 0, -1)).rgb);
    float3 d_lin = sanitize(load_clamped(pos + int2(-1,  0)).rgb);
    float3 e_lin = sanitize(center.rgb);
    float3 f_lin = sanitize(load_clamped(pos + int2( 1,  0)).rgb);
    float3 h_lin = sanitize(load_clamped(pos + int2( 0,  1)).rgb);

    float3 b = to_work(b_lin);
    float3 d = to_work(d_lin);
    float3 e = to_work(e_lin);
    float3 f = to_work(f_lin);
    float3 h = to_work(h_lin);

    float max_lin = max(max(max(max3(b_lin), max3(d_lin)), max(max3(f_lin), max3(h_lin))), max3(e_lin));
    float s = saturate(g_strength);

#if SHARPEN_CAS
    float3 a_lin = sanitize(load_clamped(pos + int2(-1, -1)).rgb);
    float3 c_lin = sanitize(load_clamped(pos + int2( 1, -1)).rgb);
    float3 g_lin = sanitize(load_clamped(pos + int2(-1,  1)).rgb);
    float3 i_lin = sanitize(load_clamped(pos + int2( 1,  1)).rgb);
    float3 a = to_work(a_lin);
    float3 c = to_work(c_lin);
    float3 g = to_work(g_lin);
    float3 i = to_work(i_lin);
    max_lin = max(max_lin, max(max(max3(a_lin), max3(c_lin)), max(max3(g_lin), max3(i_lin))));

    float3 mnRGB = min(min(min(d, e), min(f, b)), h);
    float3 mnRGB2 = min(mnRGB, min(min(a, c), min(g, i)));
    mnRGB += mnRGB2;

    float3 mxRGB = max(max(max(d, e), max(f, b)), h);
    float3 mxRGB2 = max(mxRGB, max(max(a, c), max(g, i)));
    mxRGB += mxRGB2;

    float3 rcpMRGB = rcp(max(mxRGB, 1e-5));
    float3 ampRGB = sqrt(saturate(min(mnRGB, 2.0 - mxRGB) * rcpMRGB));

    float3 wRGB = ampRGB * (-0.2 * s);
    float3 rcpWeightRGB = rcp(1.0 + 4.0 * wRGB);
    float3 outRGB = (b * wRGB + d * wRGB + f * wRGB + h * wRGB + e) * rcpWeightRGB;
#else
    float3 outRGB = rcas_filter(b, d, e, f, h, s);
#endif

    g_dst[pos] = float4(from_work(outRGB, max_lin), center.a);
}
"#;

fn hlsl_source(mode: Mode, hdr: bool) -> String {
    format!("#define SHARPEN_HDR {}\n#define SHARPEN_CAS {}\n{SHADER_BODY}", u8::from(hdr), u8::from(mode == Mode::Cas))
}

fn compile_cs(hlsl: &str) -> Result<Vec<u8>, String> {
    let (mut code, mut errors): (Option<ID3DBlob>, Option<ID3DBlob>) = (None, None);
    // SAFETY: valid HLSL byte slice and static entry/target C strings.
    let hr = unsafe {
        D3DCompile(
            hlsl.as_ptr().cast(),
            hlsl.len(),
            PCSTR::null(),
            None,
            None,
            s!("main"),
            s!("cs_5_1"),
            0,
            0,
            &mut code,
            Some(&mut errors),
        )
    };
    if let Err(e) = hr {
        let msg = errors
            .map(|b| unsafe {
                let ptr = b.GetBufferPointer().cast::<u8>();
                let len = b.GetBufferSize();
                String::from_utf8_lossy(std::slice::from_raw_parts(ptr, len)).into_owned()
            })
            .unwrap_or_default();
        return Err(format!("D3DCompile: {e} {msg}"));
    }
    let blob = code.ok_or("D3DCompile returned no bytecode")?;
    // SAFETY: live ID3DBlob.
    let bytes = unsafe { std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()).to_vec() };
    Ok(bytes)
}

struct Pass {
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
    root: ID3D12RootSignature,
    pipelines: [OnceLock<Option<ID3D12PipelineState>>; 4],
    scratch: Mutex<Option<(ID3D12Resource, u64, u32, DXGI_FORMAT)>>,
    taau: Mutex<Option<(ID3D12Resource, u64, u32, DXGI_FORMAT)>>,
}

fn give_up(why: String) {
    if GIVEN_UP.set(why.clone()).is_ok() {
        tracing::warn!("upscaler sharpening: disabled for this run: {why}");
    }
}

impl Pass {
    fn new(device: &ID3D12Device) -> Result<Self, String> {
        let heap_desc = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: VIEWS * 2,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            NodeMask: 0,
        };
        let ranges = [
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
                NumDescriptors: 1,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 0,
            },
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
                NumDescriptors: 1,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 1,
            },
        ];
        let params = [
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: 4 },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 2, pDescriptorRanges: ranges.as_ptr() },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let root_desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: params.len() as u32,
            pParameters: params.as_ptr(),
            ..Default::default()
        };
        let (mut sig, mut sig_err): (Option<ID3DBlob>, Option<ID3DBlob>) = (None, None);
        // SAFETY: plain D3D12 root signature & descriptor heap creation.
        unsafe {
            D3D12SerializeRootSignature(&root_desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut sig, Some(&mut sig_err))
                .map_err(err("sharpen root signature serialize"))?;
            let sig = sig.ok_or("no serialized root signature")?;
            let bytes = std::slice::from_raw_parts(sig.GetBufferPointer().cast::<u8>(), sig.GetBufferSize());
            let root: ID3D12RootSignature = device.CreateRootSignature(0, bytes).map_err(err("sharpen root signature"))?;
            let views: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&heap_desc).map_err(err("sharpen views"))?;
            let cpu = views.GetCPUDescriptorHandleForHeapStart().ptr;
            let gpu = views.GetGPUDescriptorHandleForHeapStart().ptr;
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
            Ok(Self {
                views,
                cpu,
                gpu,
                step,
                next: AtomicU32::new(0),
                root,
                pipelines: std::array::from_fn(|_| OnceLock::new()),
                scratch: Mutex::new(None),
                taau: Mutex::new(None),
            })
        }
    }

    fn pipeline(&self, device: &ID3D12Device, mode: Mode, hdr: bool) -> Option<&ID3D12PipelineState> {
        self.pipelines[mode.index(hdr)]
            .get_or_init(|| {
                let code = match compile_cs(&hlsl_source(mode, hdr)) {
                    Ok(c) => c,
                    Err(why) => {
                        give_up(why);
                        return None;
                    }
                };
                let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::ManuallyDrop::new(Some(self.root.clone())),
                    CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                    ..Default::default()
                };
                // SAFETY: live device, root signature, and compiled bytecode.
                let res: Result<ID3D12PipelineState, _> = unsafe { device.CreateComputePipelineState(&desc) };
                let _ = std::mem::ManuallyDrop::into_inner(desc.pRootSignature);
                match res {
                    Ok(pso) => Some(pso),
                    Err(e) => {
                        give_up(format!("CreateComputePipelineState: {e}"));
                        None
                    }
                }
            })
            .as_ref()
    }

    fn taau_for(&self, device: &ID3D12Device, width: u64, height: u32, format: DXGI_FORMAT) -> Option<ID3D12Resource> {
        let mut guard = self.taau.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((ref res, w, h, f)) = *guard
            && w == width
            && h == height
            && f == format
        {
            return Some(res.clone());
        }
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: width,
            Height: height,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let mut made: Option<ID3D12Resource> = None;
        // SAFETY: plain committed default-heap UAV texture starting in COMMON.
        unsafe {
            device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made).ok()?;
        }
        let res = made?;
        *guard = Some((res.clone(), width, height, format));
        Some(res)
    }

    fn scratch_for(&self, device: &ID3D12Device, width: u64, height: u32, format: DXGI_FORMAT) -> Option<ID3D12Resource> {
        let mut guard = self.scratch.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((ref res, w, h, f)) = *guard
            && w == width
            && h == height
            && f == format
        {
            return Some(res.clone());
        }
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: width,
            Height: height,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let mut made: Option<ID3D12Resource> = None;
        // SAFETY: plain committed default-heap UAV texture.
        unsafe {
            device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, None, &mut made).ok()?;
        }
        let res = made?;
        *guard = Some((res.clone(), width, height, format));
        Some(res)
    }
}

fn pass(device: &ID3D12Device) -> Option<&'static Pass> {
    if GIVEN_UP.get().is_some() {
        return None;
    }
    PASS.get_or_init(|| match Pass::new(device) {
        Ok(p) => Some(p),
        Err(why) => {
            give_up(why);
            None
        }
    })
    .as_ref()
}

fn view_format(f: DXGI_FORMAT) -> DXGI_FORMAT {
    match f {
        DXGI_FORMAT_R16G16B16A16_TYPELESS => DXGI_FORMAT_R16G16B16A16_FLOAT,
        DXGI_FORMAT_R11G11B10_FLOAT => DXGI_FORMAT_R11G11B10_FLOAT,
        DXGI_FORMAT_R10G10B10A2_TYPELESS => DXGI_FORMAT_R10G10B10A2_UNORM,
        DXGI_FORMAT_R8G8B8A8_TYPELESS => DXGI_FORMAT_R8G8B8A8_UNORM,
        other => other,
    }
}

/// Active sharpening target for one DLSS evaluation.
pub(super) struct Pending {
    scratch: ID3D12Resource,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
    hdr: bool,
    strength: f32,
}

impl Pending {
    pub(super) fn target_raw(&self) -> *mut c_void {
        self.scratch.as_raw()
    }
}

/// If sharpening is active (`strength > 0`), prepares a scratch UAV texture for DLSS to write into.
///
/// # Safety
/// `out_raw` is a live `ID3D12Resource` pointer.
pub(super) unsafe fn prepare(out_raw: *mut c_void, hdr: bool) -> Option<Pending> {
    let s = strength();
    if s <= 0.001 || out_raw.is_null() {
        return None;
    }
    let device = &super::super::card::get()?.device;
    let p = pass(device)?;
    // SAFETY: borrowed COM pointer, not owned.
    let out = unsafe { ID3D12Resource::from_raw_borrowed(&out_raw)? };
    let desc = unsafe { out.GetDesc() };
    let format = view_format(desc.Format);
    let scratch = p.scratch_for(device, desc.Width, desc.Height, format)?;
    Some(Pending { scratch, width: desc.Width as u32, height: desc.Height, format, hdr, strength: s })
}

/// Records the RCAS/CAS sharpening pass from `pending.scratch` into `out_raw`.
///
/// # Safety
/// `list_raw` is an open `ID3D12GraphicsCommandList`, `out_raw` is a live `ID3D12Resource` in UAV state.
pub(super) unsafe fn apply(list_raw: *mut c_void, out_raw: *mut c_void, pending: Pending) {
    let Some(device) = super::super::card::get().map(|c| &c.device) else { return };
    let Some(p) = pass(device) else { return };
    let Some(pso) = p.pipeline(device, mode(), pending.hdr) else { return };
    // SAFETY: borrowed COM pointers valid for the duration of this call.
    let Some(list) = (unsafe { ID3D12GraphicsCommandList::from_raw_borrowed(&list_raw) }) else { return };
    let Some(dst) = (unsafe { ID3D12Resource::from_raw_borrowed(&out_raw) }) else { return };

    let slot = p.next.fetch_add(1, Relaxed) % VIEWS;
    let base_cpu = p.cpu + (slot * 2 * p.step) as usize;
    let base_gpu = p.gpu + u64::from(slot * 2 * p.step);

    let srv_desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: pending.format,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() },
        },
    };
    let uav_desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: pending.format,
        ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_UAV { MipSlice: 0, PlaneSlice: 0 },
        },
    };

    let to_srv = D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: std::mem::ManuallyDrop::new(Some(pending.scratch.clone())),
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                StateAfter: D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
            }),
        },
    };
    let to_uav = D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: std::mem::ManuallyDrop::new(Some(pending.scratch.clone())),
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                StateAfter: D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            }),
        },
    };

    let params = Params { width: pending.width, height: pending.height, strength: pending.strength, _pad: 0 };
    // SAFETY: valid descriptors, root signature, PSO, and resource transitions.
    unsafe {
        device.CreateShaderResourceView(&pending.scratch, Some(&srv_desc), D3D12_CPU_DESCRIPTOR_HANDLE { ptr: base_cpu });
        device.CreateUnorderedAccessView(&*dst, None, Some(&uav_desc), D3D12_CPU_DESCRIPTOR_HANDLE { ptr: base_cpu + p.step as usize });

        list.ResourceBarrier(&[to_srv]);
        list.SetComputeRootSignature(&p.root);
        list.SetPipelineState(pso);
        list.SetDescriptorHeaps(&[Some(p.views.clone())]);
        list.SetComputeRoot32BitConstants(0, 4, (&raw const params).cast(), 0);
        list.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: base_gpu });
        list.Dispatch(pending.width.div_ceil(8), pending.height.div_ceil(8), 1);
        list.ResourceBarrier(&[to_uav]);
    }
}

/// Records the RCAS/CAS sharpening pass on a post-tonemap TAAU (game default upscaler) picture,
/// returning the sharpened output texture (in `COMMON` / `PIXEL_SHADER_RESOURCE`-ready state) to
/// composite under the UI.
///
/// # Safety
/// `list` is an open command list and `src` is a live `ID3D12Resource` in `COMMON` state.
pub(crate) unsafe fn apply_taau(
    list: &ID3D12GraphicsCommandList7,
    src: &ID3D12Resource,
    size: [u32; 2],
    format: DXGI_FORMAT,
    hdr: bool,
) -> Option<ID3D12Resource> {
    let s = strength();
    if s <= 0.001 || size[0] == 0 || size[1] == 0 {
        return None;
    }
    let device = &super::super::card::get()?.device;
    let p = pass(device)?;
    let pso = p.pipeline(device, mode(), hdr)?;
    let fmt = view_format(format);
    let dst = p.taau_for(device, u64::from(size[0]), size[1], fmt)?;

    let slot = p.next.fetch_add(1, Relaxed) % VIEWS;
    let base_cpu = p.cpu + (slot * 2 * p.step) as usize;
    let base_gpu = p.gpu + u64::from(slot * 2 * p.step);

    let srv_desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: fmt,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() },
        },
    };
    let uav_desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: fmt,
        ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_UAV { MipSlice: 0, PlaneSlice: 0 },
        },
    };

    let src_to_srv = D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: std::mem::ManuallyDrop::new(Some(src.clone())),
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: D3D12_RESOURCE_STATE_COMMON,
                StateAfter: D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
            }),
        },
    };
    let src_back = D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: std::mem::ManuallyDrop::new(Some(src.clone())),
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                StateAfter: D3D12_RESOURCE_STATE_COMMON,
            }),
        },
    };
    let dst_to_common = D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: std::mem::ManuallyDrop::new(Some(dst.clone())),
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                StateAfter: D3D12_RESOURCE_STATE_COMMON,
            }),
        },
    };
    let dst_to_uav = D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: std::mem::ManuallyDrop::new(Some(dst.clone())),
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: D3D12_RESOURCE_STATE_COMMON,
                StateAfter: D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            }),
        },
    };

    let params = Params { width: size[0], height: size[1], strength: s, _pad: 0 };
    // SAFETY: valid descriptors, root signature, PSO, and resource transitions.
    unsafe {
        device.CreateShaderResourceView(src, Some(&srv_desc), D3D12_CPU_DESCRIPTOR_HANDLE { ptr: base_cpu });
        device.CreateUnorderedAccessView(&dst, None, Some(&uav_desc), D3D12_CPU_DESCRIPTOR_HANDLE { ptr: base_cpu + p.step as usize });

        list.ResourceBarrier(&[src_to_srv, dst_to_uav]);
        list.SetComputeRootSignature(&p.root);
        list.SetPipelineState(pso);
        list.SetDescriptorHeaps(&[Some(p.views.clone())]);
        list.SetComputeRoot32BitConstants(0, 4, (&raw const params).cast(), 0);
        list.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: base_gpu });
        list.Dispatch(size[0].div_ceil(8), size[1].div_ceil(8), 1);
        list.ResourceBarrier(&[src_back, dst_to_common]);
    }
    Some(dst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_rcas_and_cas_variants_compile() {
        for mode in [Mode::Rcas, Mode::Cas] {
            for hdr in [false, true] {
                let code = compile_cs(&hlsl_source(mode, hdr)).expect("shader compiles");
                assert!(code.len() > 64);
            }
        }
    }
}

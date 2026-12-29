//! `ID3D12GraphicsCommandList1` a `ID3D12GraphicsCommandList8`.
//!
//! Estes métodos não devolvem código. O que usa um objeto que não criamos
//! (sessão protegida, metacomando, objeto de estado) ou um recurso que não
//! anunciamos (ray tracing) marca a lista, e o `Close` dela recusa.

use std::ffi::c_void;
use std::mem::ManuallyDrop;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::core::Ref;

use crate::comum::emprestar;
use crate::lista::Lista_Impl;
use crate::recurso::Recurso;

/// Onde ficam as cópias de um lote de barreiras, para não alocar a cada um.
#[derive(Default)]
pub(crate) struct Grupos {
    grupos: Vec<D3D12_BARRIER_GROUP>,
    texturas: Vec<D3D12_TEXTURE_BARRIER>,
    buffers: Vec<D3D12_BUFFER_BARRIER>,
}

/// Copia `n` itens do programa para o fim de `v`, que já tem lugar para eles,
/// e devolve onde a cópia começa.
fn copiar<T>(v: &mut Vec<T>, de: *const T, n: u32, mut troca: impl FnMut(&mut T)) -> *const T {
    let i = v.len();
    // SAFETY: `n` itens do programa; cópia de bits, sem contar referência.
    v.extend((0..n as usize).map(|k| unsafe { de.add(k).read() }));
    v[i..].iter_mut().for_each(&mut troca);
    v[i..].as_ptr()
}

fn fim(e: &mut D3D12_RENDER_PASS_ENDING_ACCESS) {
    if e.Type == D3D12_RENDER_PASS_ENDING_ACCESS_TYPE_RESOLVE {
        // SAFETY: `Type` diz que este é o membro da união que vale.
        let r = unsafe { &mut *e.Anonymous.Resolve };
        r.pSrcResource = emprestar(cru!(r.pSrcResource, Recurso));
        r.pDstResource = emprestar(cru!(r.pDstResource, Recurso));
    }
}

/// Chama no prefixo tipado que tem o método, sem consultar a interface de
/// novo. Nível ausente não é oferecido e, se alcançado fora do contrato,
/// também não deixa o erro passar por um comando executado.
macro_rules! nova {
    ($eu:ident, $i:ident, $m:ident $(, $a:expr)*) => {
        if let Some(h) = $eu.hosp_nivel.$i() {
            no_hosp!(*h, $m $(, $a)*);
        } else {
            $eu.recusada.set(true);
        }
    };
}

impl Lista_Impl {
    fn atomica(
        &self, r: [&Ref<ID3D12Resource>; 2], n: u32, o: *const Option<ID3D12Resource>, f: impl FnOnce([*mut c_void; 2], *const *mut c_void),
    ) {
        match crate::dispositivo::hospedeiros(n, o) {
            Ok(o) => f(r.map(|r| cru!(r, Recurso)), o.as_ptr()),
            Err(_) => self.recusada.set(true),
        }
    }
}

impl ID3D12GraphicsCommandList1_Impl for Lista_Impl {
    fn AtomicCopyBufferUINT(
        &self, d: Ref<ID3D12Resource>, pd: u64, o: Ref<ID3D12Resource>, po: u64, n: u32, dep: *const Option<ID3D12Resource>,
        faixas: *const D3D12_SUBRESOURCE_RANGE_UINT64,
    ) {
        self.atomica([&d, &o], n, dep, |[d, o], dep| {
            nova!(self, ID3D12GraphicsCommandList1, AtomicCopyBufferUINT, d, pd, o, po, n, dep, faixas)
        });
    }
    fn AtomicCopyBufferUINT64(
        &self, d: Ref<ID3D12Resource>, pd: u64, o: Ref<ID3D12Resource>, po: u64, n: u32, dep: *const Option<ID3D12Resource>,
        faixas: *const D3D12_SUBRESOURCE_RANGE_UINT64,
    ) {
        self.atomica([&d, &o], n, dep, |[d, o], dep| {
            nova!(self, ID3D12GraphicsCommandList1, AtomicCopyBufferUINT64, d, pd, o, po, n, dep, faixas)
        });
    }
    fn OMSetDepthBounds(&self, a: f32, b: f32) {
        nova!(self, ID3D12GraphicsCommandList1, OMSetDepthBounds, a, b);
    }
    fn SetSamplePositions(&self, n: u32, p: u32, s: *const D3D12_SAMPLE_POSITION) {
        nova!(self, ID3D12GraphicsCommandList1, SetSamplePositions, n, p, s);
    }
    fn ResolveSubresourceRegion(
        &self, d: Ref<ID3D12Resource>, sd: u32, x: u32, y: u32, o: Ref<ID3D12Resource>, so: u32, r: *const RECT, f: DXGI_FORMAT, m: D3D12_RESOLVE_MODE,
    ) {
        nova!(self, ID3D12GraphicsCommandList1, ResolveSubresourceRegion, cru!(d, Recurso), sd, x, y, cru!(o, Recurso), so, r, f, m);
    }
    fn SetViewInstanceMask(&self, m: u32) {
        nova!(self, ID3D12GraphicsCommandList1, SetViewInstanceMask, m);
    }
}

impl ID3D12GraphicsCommandList2_Impl for Lista_Impl {
    fn WriteBufferImmediate(&self, n: u32, p: *const D3D12_WRITEBUFFERIMMEDIATE_PARAMETER, m: *const D3D12_WRITEBUFFERIMMEDIATE_MODE) {
        nova!(self, ID3D12GraphicsCommandList2, WriteBufferImmediate, n, p, m);
    }
}

impl ID3D12GraphicsCommandList3_Impl for Lista_Impl {
    fn SetProtectedResourceSession(&self, s: Ref<ID3D12ProtectedResourceSession>) {
        // Nulo só desliga o que nunca esteve ligado.
        if !s.is_null() {
            self.recusada.set(true);
        }
    }
}

impl ID3D12GraphicsCommandList4_Impl for Lista_Impl {
    fn BeginRenderPass(
        &self, n: u32, c: *const D3D12_RENDER_PASS_RENDER_TARGET_DESC, p: *const D3D12_RENDER_PASS_DEPTH_STENCIL_DESC, f: D3D12_RENDER_PASS_FLAGS,
    ) {
        let mut cores = Vec::new();
        copiar(&mut cores, c, n, |c| fim(&mut c.EndingAccess));
        // SAFETY: descrição do programa, ou nulo; cópia de bits.
        let p = (!p.is_null()).then(|| unsafe { p.read() }).map(|mut p| {
            fim(&mut p.DepthEndingAccess);
            fim(&mut p.StencilEndingAccess);
            ManuallyDrop::new(p)
        });
        let p = p.as_ref().map_or(std::ptr::null(), |p| &raw const **p);
        nova!(self, ID3D12GraphicsCommandList4, BeginRenderPass, n, if n == 0 { c } else { cores.as_ptr() }, p, f);
    }
    fn EndRenderPass(&self) {
        nova!(self, ID3D12GraphicsCommandList4, EndRenderPass);
    }
    fn InitializeMetaCommand(&self, _: Ref<ID3D12MetaCommand>, _: *const c_void, _: usize) {
        self.recusada.set(true);
    }
    fn ExecuteMetaCommand(&self, _: Ref<ID3D12MetaCommand>, _: *const c_void, _: usize) {
        self.recusada.set(true);
    }
    fn BuildRaytracingAccelerationStructure(
        &self, _: *const D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC, _: u32,
        _: *const D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_DESC,
    ) {
        self.recusada.set(true);
    }
    fn EmitRaytracingAccelerationStructurePostbuildInfo(
        &self, _: *const D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_DESC, _: u32, _: *const u64,
    ) {
        self.recusada.set(true);
    }
    fn CopyRaytracingAccelerationStructure(&self, _: u64, _: u64, _: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_COPY_MODE) {
        self.recusada.set(true);
    }
    fn SetPipelineState1(&self, _: Ref<ID3D12StateObject>) {
        self.recusada.set(true);
    }
    fn DispatchRays(&self, _: *const D3D12_DISPATCH_RAYS_DESC) {
        self.recusada.set(true);
    }
}

impl ID3D12GraphicsCommandList5_Impl for Lista_Impl {
    fn RSSetShadingRate(&self, t: D3D12_SHADING_RATE, c: *const D3D12_SHADING_RATE_COMBINER) {
        nova!(self, ID3D12GraphicsCommandList5, RSSetShadingRate, t, c);
    }
    fn RSSetShadingRateImage(&self, r: Ref<ID3D12Resource>) {
        nova!(self, ID3D12GraphicsCommandList5, RSSetShadingRateImage, cru!(r, Recurso));
    }
}

impl ID3D12GraphicsCommandList6_Impl for Lista_Impl {
    fn DispatchMesh(&self, x: u32, y: u32, z: u32) {
        nova!(self, ID3D12GraphicsCommandList6, DispatchMesh, x, y, z);
    }
}

impl ID3D12GraphicsCommandList7_Impl for Lista_Impl {
    fn Barrier(&self, n: u32, g: *const D3D12_BARRIER_GROUP) {
        if n == 0 || g.is_null() {
            return;
        }
        // SAFETY: `n` grupos do programa.
        let g = unsafe { std::slice::from_raw_parts(g, n as usize) };
        let quantas = |t| g.iter().filter(|g| g.Type == t).map(|g| g.NumBarriers as usize).sum();
        let Grupos { grupos, texturas, buffers } = &mut *self.grupos.borrow_mut();
        grupos.clear();
        texturas.clear();
        buffers.clear();
        // Todo o lugar antes: crescer no meio mudaria o endereço do que já foi copiado.
        texturas.reserve(quantas(D3D12_BARRIER_TYPE_TEXTURE));
        buffers.reserve(quantas(D3D12_BARRIER_TYPE_BUFFER));
        for g in g {
            let mut c = *g;
            // SAFETY: `Type` diz qual membro da união vale.
            unsafe {
                match g.Type {
                    D3D12_BARRIER_TYPE_GLOBAL => {}
                    D3D12_BARRIER_TYPE_TEXTURE => {
                        c.Anonymous.pTextureBarriers =
                            copiar(texturas, g.Anonymous.pTextureBarriers, g.NumBarriers, |b| b.pResource = emprestar(cru!(b.pResource, Recurso)));
                    }
                    D3D12_BARRIER_TYPE_BUFFER => {
                        c.Anonymous.pBufferBarriers =
                            copiar(buffers, g.Anonymous.pBufferBarriers, g.NumBarriers, |b| b.pResource = emprestar(cru!(b.pResource, Recurso)));
                    }
                    // Um tipo novo pode levar um objeto nosso ao driver.
                    _ => return self.recusada.set(true),
                }
            }
            grupos.push(c);
        }
        nova!(self, ID3D12GraphicsCommandList7, Barrier, n, grupos.as_ptr());
    }
}

impl ID3D12GraphicsCommandList8_Impl for Lista_Impl {
    fn OMSetFrontAndBackStencilRef(&self, f: u32, t: u32) {
        nova!(self, ID3D12GraphicsCommandList8, OMSetFrontAndBackStencilRef, f, t);
    }
}

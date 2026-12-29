use std::cell::{Cell, RefCell};
use std::ffi::c_void;

use windows::Win32::Foundation::{E_NOTIMPL, RECT};
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::core::{BOOL, GUID, IUnknown, Interface, PCWSTR, Ref, Result, implement};

use crate::comum::{IFruki, Vivo, como_objeto, emprestar};
use crate::lista8::Grupos;
use crate::recurso::{Alocador, Assinatura, Consultas, Descritores, Indireta, Pipeline, Recurso};

/// Em ordem crescente, só se oferecem as interfaces sustentadas pelo host.
const NOVAS: [GUID; 8] = [
    ID3D12GraphicsCommandList1::IID,
    ID3D12GraphicsCommandList2::IID,
    ID3D12GraphicsCommandList3::IID,
    ID3D12GraphicsCommandList4::IID,
    ID3D12GraphicsCommandList5::IID,
    ID3D12GraphicsCommandList6::IID,
    ID3D12GraphicsCommandList7::IID,
    ID3D12GraphicsCommandList8::IID,
];

niveis_hospedeiro!(NivelLista, 0;
    8 => L8(ID3D12GraphicsCommandList8),
    7 => L7(ID3D12GraphicsCommandList7),
    6 => L6(ID3D12GraphicsCommandList6),
    5 => L5(ID3D12GraphicsCommandList5),
    4 => L4(ID3D12GraphicsCommandList4),
    3 => L3(ID3D12GraphicsCommandList3),
    2 => L2(ID3D12GraphicsCommandList2),
    1 => L1(ID3D12GraphicsCommandList1),
);

prefixos_hospedeiro!(NivelLista;
    ID3D12GraphicsCommandList1 [L1, L2, L3, L4, L5, L6, L7, L8],
    ID3D12GraphicsCommandList2 [L2, L3, L4, L5, L6, L7, L8],
    ID3D12GraphicsCommandList4 [L4, L5, L6, L7, L8],
    ID3D12GraphicsCommandList5 [L5, L6, L7, L8],
    ID3D12GraphicsCommandList6 [L6, L7, L8],
    ID3D12GraphicsCommandList7 [L7, L8],
    ID3D12GraphicsCommandList8 [L8],
);

/// Uma lista de comandos. Cada comando vai direto para a do sistema: sem
/// gravação intermediária não há cópia, nem espera, nem trabalho no envio.
#[implement(ID3D12GraphicsCommandList8, IFruki)]
pub(crate) struct Lista {
    pub hosp: ID3D12GraphicsCommandList,
    /// Maior interface do sistema acima da lista base, se houver.
    pub hosp_nivel: NivelLista,
    disp: ID3D12Device,
    /// Para trocar os recursos de um lote de barreiras sem alocar a cada um.
    /// O D3D12 já proíbe usar uma lista de duas threads ao mesmo tempo.
    barreiras: RefCell<Vec<D3D12_RESOURCE_BARRIER>>,
    pub grupos: RefCell<Grupos>,
    /// Gravaram um comando que não temos. Ele não devolve código, então quem
    /// recusa é o `Close`, como o D3D12 faz com erro de gravação.
    pub recusada: Cell<bool>,
    _vivo: Vivo,
}
filho!(Lista_Impl);

impl Lista {
    pub fn nova(disp: ID3D12Device, hosp: ID3D12GraphicsCommandList) -> Result<ID3D12GraphicsCommandList> {
        let hosp_nivel = NivelLista::negociar(&hosp)?;
        let nivel = hosp_nivel.nivel();
        let nova: ID3D12GraphicsCommandList8 =
            Self { hosp, hosp_nivel, disp, barreiras: RefCell::default(), grupos: RefCell::default(), recusada: Cell::new(false), _vivo: Vivo::novo() }.into();
        let nova = sem_interfaces_acima!(nova, ID3D12GraphicsCommandList8_Vtbl, NOVAS, nivel, 0, 8; 0, 1, 2, 3, 4, 5, 6, 7);
        Ok(ID3D12GraphicsCommandList::clone(&nova))
    }
}

impl ID3D12CommandList_Impl for Lista_Impl {
    fn GetType(&self) -> D3D12_COMMAND_LIST_TYPE {
        // SAFETY: consulta.
        unsafe { self.hosp.GetType() }
    }
}

/// Troca o recurso nosso pelo do sistema numa barreira copiada.
fn trocar(b: &mut D3D12_RESOURCE_BARRIER) {
    // SAFETY: `Type` diz qual membro da união vale.
    unsafe {
        match b.Type {
            D3D12_RESOURCE_BARRIER_TYPE_TRANSITION => {
                let t = &mut b.Anonymous.Transition;
                t.pResource = emprestar(cru!(t.pResource, Recurso));
            }
            D3D12_RESOURCE_BARRIER_TYPE_ALIASING => {
                let a = &mut b.Anonymous.Aliasing;
                a.pResourceBefore = emprestar(cru!(a.pResourceBefore, Recurso));
                a.pResourceAfter = emprestar(cru!(a.pResourceAfter, Recurso));
            }
            D3D12_RESOURCE_BARRIER_TYPE_UAV => {
                let u = &mut b.Anonymous.UAV;
                u.pResource = emprestar(cru!(u.pResource, Recurso));
            }
            _ => {}
        }
    }
}

fn copia(l: *const D3D12_TEXTURE_COPY_LOCATION) -> D3D12_TEXTURE_COPY_LOCATION {
    // SAFETY: ponteiro do programa, conforme o contrato; a cópia não conta referência.
    let mut l = unsafe { l.read() };
    l.pResource = emprestar(cru!(l.pResource, Recurso));
    l
}

/// Métodos cujos argumentos não têm objeto nenhum.
macro_rules! diretos {
    ($($m:ident($($a:ident: $t:ty),*);)+) => {
        $(fn $m(&self $(, $a: $t)*) {
            no_hosp!(self.hosp, $m $(, $a)*);
        })+
    };
}

impl ID3D12GraphicsCommandList_Impl for Lista_Impl {
    fn Close(&self) -> Result<()> {
        no_hosp!(self.hosp, Close).ok()?;
        if self.recusada.get() { Err(E_NOTIMPL.into()) } else { Ok(()) }
    }
    fn Reset(&self, a: Ref<ID3D12CommandAllocator>, p: Ref<ID3D12PipelineState>) -> Result<()> {
        no_hosp!(self.hosp, Reset, cru!(a, Alocador), cru!(p, Pipeline)).ok()?;
        self.recusada.set(false);
        Ok(())
    }
    fn ClearState(&self, p: Ref<ID3D12PipelineState>) {
        no_hosp!(self.hosp, ClearState, cru!(p, Pipeline));
    }
    diretos! {
        DrawInstanced(v: u32, i: u32, pv: u32, pi: u32);
        DrawIndexedInstanced(n: u32, i: u32, pn: u32, bv: i32, pi: u32);
        Dispatch(x: u32, y: u32, z: u32);
        IASetPrimitiveTopology(t: D3D_PRIMITIVE_TOPOLOGY);
        RSSetViewports(n: u32, v: *const D3D12_VIEWPORT);
        RSSetScissorRects(n: u32, r: *const RECT);
        OMSetBlendFactor(f: *const f32);
        OMSetStencilRef(r: u32);
        SetComputeRoot32BitConstant(p: u32, d: u32, o: u32);
        SetGraphicsRoot32BitConstant(p: u32, d: u32, o: u32);
        SetComputeRoot32BitConstants(p: u32, n: u32, d: *const c_void, o: u32);
        SetGraphicsRoot32BitConstants(p: u32, n: u32, d: *const c_void, o: u32);
        SetComputeRootConstantBufferView(p: u32, e: u64);
        SetGraphicsRootConstantBufferView(p: u32, e: u64);
        SetComputeRootShaderResourceView(p: u32, e: u64);
        SetGraphicsRootShaderResourceView(p: u32, e: u64);
        SetComputeRootUnorderedAccessView(p: u32, e: u64);
        SetGraphicsRootUnorderedAccessView(p: u32, e: u64);
        IASetIndexBuffer(v: *const D3D12_INDEX_BUFFER_VIEW);
        IASetVertexBuffers(s: u32, n: u32, v: *const D3D12_VERTEX_BUFFER_VIEW);
        SOSetTargets(s: u32, n: u32, v: *const D3D12_STREAM_OUTPUT_BUFFER_VIEW);
        OMSetRenderTargets(n: u32, c: *const D3D12_CPU_DESCRIPTOR_HANDLE, f: BOOL, d: *const D3D12_CPU_DESCRIPTOR_HANDLE);
        SetMarker(m: u32, d: *const c_void, n: u32);
        BeginEvent(m: u32, d: *const c_void, n: u32);
        EndEvent();
    }
    fn CopyBufferRegion(&self, d: Ref<ID3D12Resource>, pd: u64, o: Ref<ID3D12Resource>, po: u64, n: u64) {
        no_hosp!(self.hosp, CopyBufferRegion, cru!(d, Recurso), pd, cru!(o, Recurso), po, n);
    }
    fn CopyTextureRegion(
        &self, d: *const D3D12_TEXTURE_COPY_LOCATION, x: u32, y: u32, z: u32, o: *const D3D12_TEXTURE_COPY_LOCATION, c: *const D3D12_BOX,
    ) {
        let (d, o) = (copia(d), copia(o));
        no_hosp!(self.hosp, CopyTextureRegion, &d, x, y, z, &o, c);
    }
    fn CopyResource(&self, d: Ref<ID3D12Resource>, o: Ref<ID3D12Resource>) {
        no_hosp!(self.hosp, CopyResource, cru!(d, Recurso), cru!(o, Recurso));
    }
    fn CopyTiles(
        &self, r: Ref<ID3D12Resource>, c: *const D3D12_TILED_RESOURCE_COORDINATE, t: *const D3D12_TILE_REGION_SIZE,
        b: Ref<ID3D12Resource>, em: u64, f: D3D12_TILE_COPY_FLAGS,
    ) {
        no_hosp!(self.hosp, CopyTiles, cru!(r, Recurso), c, t, cru!(b, Recurso), em, f);
    }
    fn ResolveSubresource(&self, d: Ref<ID3D12Resource>, sd: u32, o: Ref<ID3D12Resource>, so: u32, f: DXGI_FORMAT) {
        no_hosp!(self.hosp, ResolveSubresource, cru!(d, Recurso), sd, cru!(o, Recurso), so, f);
    }
    fn SetPipelineState(&self, p: Ref<ID3D12PipelineState>) {
        no_hosp!(self.hosp, SetPipelineState, cru!(p, Pipeline));
    }
    fn ResourceBarrier(&self, n: u32, b: *const D3D12_RESOURCE_BARRIER) {
        if n == 0 || b.is_null() {
            return;
        }
        let mut lote = self.barreiras.borrow_mut();
        lote.clear();
        // SAFETY: `n` barreiras do programa; cópia de bits, sem contar referência.
        lote.extend((0..n as usize).map(|i| unsafe { b.add(i).read() }));
        lote.iter_mut().for_each(trocar);
        no_hosp!(self.hosp, ResourceBarrier, n, lote.as_ptr());
    }
    fn ExecuteBundle(&self, l: Ref<ID3D12GraphicsCommandList>) {
        // Uma lista nossa responde as duas interfaces no mesmo ponteiro.
        let l = emprestar::<ID3D12GraphicsCommandList8>(l.as_ref().map_or(std::ptr::null_mut(), |l| l.as_raw()));
        no_hosp!(self.hosp, ExecuteBundle, cru!(l, Lista));
    }
    fn SetDescriptorHeaps(&self, n: u32, h: *const Option<ID3D12DescriptorHeap>) {
        // Um de cada tipo visível aos shaders: dois no máximo.
        let mut crus = [std::ptr::null_mut(); 2];
        let n = (n as usize).min(crus.len());
        for (i, c) in crus.iter_mut().enumerate().take(n) {
            // SAFETY: `n` ponteiros do programa.
            *c = cru!(unsafe { &*h.add(i) }, Descritores);
        }
        no_hosp!(self.hosp, SetDescriptorHeaps, n as u32, crus.as_ptr());
    }
    fn SetComputeRootSignature(&self, a: Ref<ID3D12RootSignature>) {
        no_hosp!(self.hosp, SetComputeRootSignature, cru!(a, Assinatura));
    }
    fn SetGraphicsRootSignature(&self, a: Ref<ID3D12RootSignature>) {
        no_hosp!(self.hosp, SetGraphicsRootSignature, cru!(a, Assinatura));
    }
    fn SetComputeRootDescriptorTable(&self, p: u32, d: &D3D12_GPU_DESCRIPTOR_HANDLE) {
        no_hosp!(self.hosp, SetComputeRootDescriptorTable, p, *d);
    }
    fn SetGraphicsRootDescriptorTable(&self, p: u32, d: &D3D12_GPU_DESCRIPTOR_HANDLE) {
        no_hosp!(self.hosp, SetGraphicsRootDescriptorTable, p, *d);
    }
    fn ClearDepthStencilView(&self, v: &D3D12_CPU_DESCRIPTOR_HANDLE, f: D3D12_CLEAR_FLAGS, p: f32, s: u8, n: u32, r: *const RECT) {
        no_hosp!(self.hosp, ClearDepthStencilView, *v, f, p, s, n, r);
    }
    fn ClearRenderTargetView(&self, v: &D3D12_CPU_DESCRIPTOR_HANDLE, c: *const f32, n: u32, r: *const RECT) {
        no_hosp!(self.hosp, ClearRenderTargetView, *v, c, n, r);
    }
    fn ClearUnorderedAccessViewUint(
        &self, g: &D3D12_GPU_DESCRIPTOR_HANDLE, c: &D3D12_CPU_DESCRIPTOR_HANDLE, r: Ref<ID3D12Resource>, v: *const u32, n: u32, q: *const RECT,
    ) {
        no_hosp!(self.hosp, ClearUnorderedAccessViewUint, *g, *c, cru!(r, Recurso), v, n, q);
    }
    fn ClearUnorderedAccessViewFloat(
        &self, g: &D3D12_GPU_DESCRIPTOR_HANDLE, c: &D3D12_CPU_DESCRIPTOR_HANDLE, r: Ref<ID3D12Resource>, v: *const f32, n: u32, q: *const RECT,
    ) {
        no_hosp!(self.hosp, ClearUnorderedAccessViewFloat, *g, *c, cru!(r, Recurso), v, n, q);
    }
    fn DiscardResource(&self, r: Ref<ID3D12Resource>, f: *const D3D12_DISCARD_REGION) {
        no_hosp!(self.hosp, DiscardResource, cru!(r, Recurso), f);
    }
    fn BeginQuery(&self, h: Ref<ID3D12QueryHeap>, t: D3D12_QUERY_TYPE, i: u32) {
        no_hosp!(self.hosp, BeginQuery, cru!(h, Consultas), t, i);
    }
    fn EndQuery(&self, h: Ref<ID3D12QueryHeap>, t: D3D12_QUERY_TYPE, i: u32) {
        no_hosp!(self.hosp, EndQuery, cru!(h, Consultas), t, i);
    }
    fn ResolveQueryData(&self, h: Ref<ID3D12QueryHeap>, t: D3D12_QUERY_TYPE, i: u32, n: u32, d: Ref<ID3D12Resource>, em: u64) {
        no_hosp!(self.hosp, ResolveQueryData, cru!(h, Consultas), t, i, n, cru!(d, Recurso), em);
    }
    fn SetPredication(&self, b: Ref<ID3D12Resource>, em: u64, o: D3D12_PREDICATION_OP) {
        no_hosp!(self.hosp, SetPredication, cru!(b, Recurso), em, o);
    }
    fn ExecuteIndirect(&self, s: Ref<ID3D12CommandSignature>, m: u32, a: Ref<ID3D12Resource>, pa: u64, c: Ref<ID3D12Resource>, pc: u64) {
        no_hosp!(self.hosp, ExecuteIndirect, cru!(s, Indireta), m, cru!(a, Recurso), pa, cru!(c, Recurso), pc);
    }
}

use std::ffi::c_void;
use std::sync::{Arc, PoisonError};

use fruki_contrato::{Epocas, Politica, Relogio};
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{GUID, IUnknown, Interface, PCWSTR, Ref, Result, implement};

use crate::comum::{IFruki, Nucleo, Vivo, como_objeto};
use crate::lista::Lista;
use crate::recurso::{Bloco, Cerca, Recurso};

#[implement(ID3D12CommandQueue, IFruki)]
pub(crate) struct Fila {
    pub hosp: ID3D12CommandQueue,
    pub disp: ID3D12Device,
    pub nucleo: Arc<Nucleo>,
    /// Qual relógio do núcleo, e o lugar desta fila nele.
    tipo: usize,
    lugar: usize,
    /// Cerca só nossa: diz até onde a placa chegou nesta fila.
    cerca: ID3D12Fence,
    _vivo: Vivo,
}
filho!(Fila_Impl, ID3D12Pageable_Impl);

pub(crate) fn nova(nucleo: &Arc<Nucleo>, disp: ID3D12Device, hosp: ID3D12CommandQueue) -> Result<ID3D12CommandQueue> {
    // SAFETY: uma cerca nova no dispositivo do sistema.
    let cerca = unsafe { nucleo.hosp.CreateFence(0, D3D12_FENCE_FLAG_NONE) }?;
    // SAFETY: consulta.
    let tipo = match unsafe { hosp.GetDesc() }.Type {
        D3D12_COMMAND_LIST_TYPE_COMPUTE => 1,
        D3D12_COMMAND_LIST_TYPE_COPY => 2,
        _ => 0,
    };
    let lugar = nucleo.relogios.lock().unwrap_or_else(PoisonError::into_inner)[tipo].nova_fila();
    let nucleo = nucleo.clone();
    Ok(com_retorno!(
        Fila { hosp, disp, nucleo, tipo, lugar, cerca, _vivo: Vivo::novo() }.into(),
        ID3D12CommandQueue,
        ID3D12CommandQueue_Vtbl,
        GetDesc() -> D3D12_COMMAND_QUEUE_DESC
    ))
}

impl ID3D12CommandQueue_Impl for Fila_Impl {
    fn UpdateTileMappings(
        &self, r: Ref<ID3D12Resource>, n: u32, c: *const D3D12_TILED_RESOURCE_COORDINATE, t: *const D3D12_TILE_REGION_SIZE,
        b: Ref<ID3D12Heap>, nf: u32, f: *const D3D12_TILE_RANGE_FLAGS, i: *const u32, q: *const u32, m: D3D12_TILE_MAPPING_FLAGS,
    ) {
        no_hosp!(self.hosp, UpdateTileMappings, cru!(r, Recurso), n, c, t, cru!(b, Bloco), nf, f, i, q, m);
    }
    fn CopyTileMappings(
        &self, d: Ref<ID3D12Resource>, dc: *const D3D12_TILED_RESOURCE_COORDINATE, o: Ref<ID3D12Resource>,
        oc: *const D3D12_TILED_RESOURCE_COORDINATE, t: *const D3D12_TILE_REGION_SIZE, f: D3D12_TILE_MAPPING_FLAGS,
    ) {
        no_hosp!(self.hosp, CopyTileMappings, cru!(d, Recurso), dc, cru!(o, Recurso), oc, t, f);
    }
    fn ExecuteCommandLists(&self, n: u32, listas: *const Option<ID3D12CommandList>) {
        if n == 0 || listas.is_null() {
            return;
        }
        // SAFETY: `n` ponteiros do programa, todos de listas nossas; a lista
        // gráfica é a única que existe, no mesmo ponteiro.
        let cruas: Vec<*mut c_void> = unsafe { std::slice::from_raw_parts(listas.cast::<Option<ID3D12GraphicsCommandList8>>(), n as usize) }
            .iter()
            .map(|l| cru!(l, Lista))
            .collect();
        // Envio e sinal sob a mesma trava: um número nunca passa na frente das
        // listas dele, e o relógio vê os números em ordem.
        // shortcut: uma trava para todas as filas; separar por tipo se aparecer
        // espera aqui numa medição.
        let mut relogios = self.nucleo.relogios.lock().unwrap_or_else(PoisonError::into_inner);
        no_hosp!(self.hosp, ExecuteCommandLists, n, cruas.as_ptr());
        let r = &mut relogios[self.tipo];
        let valor = r.enviar(self.lugar);
        // Se falhar, o relógio só atrasa, e o sinal do próximo envio o alcança.
        let _ = no_hosp!(self.hosp, Signal, self.cerca.as_raw(), valor);
        // SAFETY: consulta.
        r.chegou(self.lugar, unsafe { self.cerca.GetCompletedValue() });
        let ler = |f: fn(&Relogio) -> u64| Epocas { graficos: f(&relogios[0]), computacao: f(&relogios[1]), copia: f(&relogios[2]) };
        let (enviado, concluido) = (ler(Relogio::enviado), ler(Relogio::concluido));
        drop(relogios);
        self.nucleo.politica.enviado(&enviado, &concluido);
    }
    fn SetMarker(&self, m: u32, d: *const c_void, n: u32) {
        no_hosp!(self.hosp, SetMarker, m, d, n);
    }
    fn BeginEvent(&self, m: u32, d: *const c_void, n: u32) {
        no_hosp!(self.hosp, BeginEvent, m, d, n);
    }
    fn EndEvent(&self) {
        no_hosp!(self.hosp, EndEvent);
    }
    fn Signal(&self, c: Ref<ID3D12Fence>, v: u64) -> Result<()> {
        no_hosp!(self.hosp, Signal, cru!(c, Cerca), v).ok()
    }
    fn Wait(&self, c: Ref<ID3D12Fence>, v: u64) -> Result<()> {
        no_hosp!(self.hosp, Wait, cru!(c, Cerca), v).ok()
    }
    fn GetTimestampFrequency(&self) -> Result<u64> {
        // SAFETY: consulta.
        unsafe { self.hosp.GetTimestampFrequency() }
    }
    fn GetClockCalibration(&self, g: *mut u64, c: *mut u64) -> Result<()> {
        no_hosp!(self.hosp, GetClockCalibration, g, c).ok()
    }
    fn GetDesc(&self) -> D3D12_COMMAND_QUEUE_DESC {
        // SAFETY: consulta.
        unsafe { self.hosp.GetDesc() }
    }
}

//! Em que placa tudo roda. Num notebook com duas, a primeira do sistema costuma
//! ser a integrada: aqui vale a de maior desempenho, ou a que for pedida.

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{IUnknown, Interface};

static ESCOLHIDA: OnceLock<Option<IDXGIAdapter1>> = OnceLock::new();

fn nome(d: &DXGI_ADAPTER_DESC1) -> String {
    String::from_utf16_lossy(&d.Description).trim_end_matches('\0').to_owned()
}

fn placas() -> Vec<(IDXGIAdapter1, DXGI_ADAPTER_DESC1)> {
    // SAFETY: consultas; a lista acaba no primeiro erro.
    unsafe {
        let Ok(f) = CreateDXGIFactory2::<IDXGIFactory6>(DXGI_CREATE_FACTORY_FLAGS(0)) else { return Vec::new() };
        (0..).map_while(|i| f.EnumAdapterByGpuPreference::<IDXGIAdapter1>(i, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE).ok())
            .filter_map(|p| p.GetDesc1().ok().map(|d| (p, d)))
            .collect()
    }
}

/// Escolhe para o resto do processo e diz qual foi, com o que importa para ler
/// um resultado depois.
pub fn escolher(parte: Option<&str>) -> Result<(), String> {
    let todas = placas();
    let serve = |d: &DXGI_ADAPTER_DESC1| match parte {
        Some(p) => nome(d).to_lowercase().contains(&p.to_lowercase()),
        None => d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0,
    };
    let achada = todas.iter().find(|(_, d)| serve(d));
    if let (Some(p), None) = (parte, achada) {
        let nomes: Vec<_> = todas.iter().map(|(_, d)| nome(d)).collect();
        return Err(format!("nenhuma placa com \"{p}\" no nome; há: {}", nomes.join("; ")));
    }
    println!("Fruki {}", env!("CARGO_PKG_VERSION"));
    match achada {
        Some((p, d)) => {
            // SAFETY: consulta. Para esta interface a resposta é a versão do driver.
            let driver = unsafe { p.CheckInterfaceSupport(&IDXGIDevice::IID) }
                .map_or("não informado".to_owned(), |v| [48, 32, 16, 0].map(|b| (v >> b & 0xffff).to_string()).join("."));
            println!("placa: {} ({:04x}:{:04x}), {} MB próprios, driver {driver}", nome(d), d.VendorId, d.DeviceId, d.DedicatedVideoMemory >> 20);
        }
        None => println!("placa: a primeira do sistema"),
    }
    let _ = ESCOLHIDA.set(achada.map(|(p, _)| p.clone()));
    let disp = dispositivo()?;
    let mut a = D3D12_FEATURE_DATA_ARCHITECTURE::default();
    // SAFETY: consulta na nossa estrutura.
    let soube = unsafe { disp.CheckFeatureSupport(D3D12_FEATURE_ARCHITECTURE, (&raw mut a).cast(), size_of_val(&a) as u32) }.is_ok();
    println!("memória: {}", if !soube { "não informada" } else if a.UMA.as_bool() { "unificada com a do PC" } else { "própria da placa" });
    Ok(())
}

/// A placa escolhida.
pub fn escolhida() -> Option<&'static IDXGIAdapter1> {
    ESCOLHIDA.get()?.as_ref()
}

/// O LUID da placa escolhida.
pub fn luid() -> Option<LUID> {
    // SAFETY: consulta.
    ESCOLHIDA.get()?.as_ref().and_then(|p| unsafe { p.GetDesc1() }.ok()).map(|d| d.AdapterLuid)
}

/// Um dispositivo do sistema na placa escolhida.
pub fn dispositivo() -> Result<ID3D12Device, String> {
    let mut d = None;
    let p = ESCOLHIDA.get().and_then(Option::as_ref).and_then(|p| p.cast::<IUnknown>().ok());
    // SAFETY: a resposta vai para `d`.
    unsafe { D3D12CreateDevice(p.as_ref(), D3D_FEATURE_LEVEL_11_0, &mut d) }
        .map_err(|e| format!("Direct3D 12 nesta placa: {e}"))?;
    d.ok_or_else(|| "o sistema não deu um dispositivo".to_owned())
}

pub extern "system" fn para_o_modulo() -> *mut c_void {
    ESCOLHIDA.get().and_then(Option::as_ref).map_or(std::ptr::null_mut(), |p| {
        // SAFETY: herança simples: o mesmo ponteiro é um IUnknown.
        let u: &IUnknown = unsafe { std::mem::transmute(p) };
        u.as_raw()
    })
}

//! Controladores de diagnóstico D3D12 de PC. Não são dispositivos nem filhos
//! gráficos; a identidade COM e as configurações são do sistema.
use std::ffi::c_void;

use windows::Win32::Foundation::{E_NOINTERFACE, E_POINTER, E_UNEXPECTED};
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{GUID, HRESULT, IUnknown, Interface};

// A função pública aceita um IID dinâmico e devolve o HRESULT bruto. A
// projeção genérica da crate windows escolhe IID de compilação e converte
// qualquer sucesso em (). Usamos a MESMA ligação estática que ela usa.
windows_core::link!("d3d12.dll" "system" fn D3D12GetDebugInterface(riid: *const GUID, ppv: *mut *mut c_void) -> HRESULT);

// Só os controladores documentados de configuração, sem interfaces de
// fábrica de dispositivo, configuração de SDK ou recursos experimentais.
const PERMITIDAS: &[GUID] = &[
    ID3D12Debug::IID, ID3D12Debug1::IID, ID3D12Debug2::IID, ID3D12Debug3::IID,
    ID3D12Debug4::IID, ID3D12Debug5::IID, ID3D12Debug6::IID,
    ID3D12DeviceRemovedExtendedDataSettings::IID,
    ID3D12DeviceRemovedExtendedDataSettings1::IID,
    ID3D12DeviceRemovedExtendedDataSettings2::IID,
];

fn obter_com(
    iid: *const GUID, saida: *mut *mut c_void,
    sistema: impl FnOnce(*const GUID, *mut *mut c_void) -> HRESULT,
) -> HRESULT {
    if !saida.is_null() {
        // SAFETY: saída do programa, conferida não nula.
        unsafe { *saida = std::ptr::null_mut() };
    }
    if iid.is_null() { return E_POINTER; }
    // SAFETY: IID público informado pelo programa como em D3D12GetDebugInterface.
    if !PERMITIDAS.contains(unsafe { &*iid }) { return E_NOINTERFACE; }

    let mut p = std::ptr::null_mut();
    let hr = sistema(iid, &mut p);
    if hr.is_err() {
        // O contrato COM não entrega referência em falha. Também não
        // propagamos lixo caso um hospedeiro escreva na saída ao falhar.
        return hr;
    }
    if p.is_null() { return E_UNEXPECTED; }
    if saida.is_null() {
        // Opcional na documentação: quem só pergunta tem a resposta, e a
        // referência é solta. Nulo não vai ao sistema: há D3D12 que cai com ele.
        // SAFETY: a referência que acabou de vir.
        drop(unsafe { IUnknown::from_raw(p) });
        return hr;
    }
    // SAFETY: houve sucesso do sistema, que devolveu uma referência COM do
    // IID pedido. Passamos essa referência (sem QI, AddRef ou envoltório).
    unsafe { *saida = p };
    hr
}

/// Só obter o controlador não ativa nada; quem decide chamar seus métodos
/// antes de criar o dispositivo é o programa. Sem SDK Layers, o erro real
/// do sistema é devolvido. Sem instalação de componentes ou mudança global.
pub(crate) extern "system" fn obter(iid: *const GUID, saida: *mut *mut c_void) -> HRESULT {
    obter_com(iid, saida, |i, s| {
        // SAFETY: argumentos não nulos, passados à API pública nativa.
        unsafe { D3D12GetDebugInterface(i, s) }
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering::Relaxed}};
    use windows::Win32::{Foundation::{E_FAIL, E_OUTOFMEMORY, S_FALSE, S_OK}, Graphics::Dxgi::DXGI_ERROR_SDK_COMPONENT_MISSING};
    use windows::core::implement;

    #[implement(ID3D12Debug)]
    struct DebugSimulado(Arc<AtomicUsize>);
    impl ID3D12Debug_Impl for DebugSimulado_Impl {
        fn EnableDebugLayer(&self) { self.0.fetch_add(1, Relaxed); }
    }

    #[implement(ID3D12DeviceRemovedExtendedDataSettings)]
    struct DredSimulado(Arc<AtomicUsize>);
    impl ID3D12DeviceRemovedExtendedDataSettings_Impl for DredSimulado_Impl {
        fn SetAutoBreadcrumbsEnablement(&self, _: D3D12_DRED_ENABLEMENT) { self.0.fetch_add(1, Relaxed); }
        fn SetPageFaultEnablement(&self, _: D3D12_DRED_ENABLEMENT) { self.0.fetch_add(1, Relaxed); }
        fn SetWatsonDumpEnablement(&self, _: D3D12_DRED_ENABLEMENT) { self.0.fetch_add(1, Relaxed); }
    }

    #[test]
    fn diagnostico_retorna_referencia_real_sem_ativar() {
        let chamadas = Arc::new(AtomicUsize::new(0));
        {
            let hosp: ID3D12Debug = DebugSimulado(chamadas.clone()).into();
            let mut saida = std::ptr::null_mut();
            assert_eq!(obter_com(&ID3D12Debug::IID, &mut saida, |i, s| {
                unsafe {
                    assert_eq!(*i, ID3D12Debug::IID);
                    *s = hosp.clone().into_raw();
                }
                // Até código positivo incomum continua idêntico.
                S_FALSE
            }), S_FALSE);
            assert_eq!(saida, hosp.as_raw());
            let d = unsafe { ID3D12Debug::from_raw(saida) };
            assert_eq!(d.cast::<IUnknown>().unwrap().as_raw(), hosp.cast::<IUnknown>().unwrap().as_raw());
            assert_eq!(chamadas.load(Relaxed), 0);
            // Ativação somente pelo consumidor do controlador sintético.
            unsafe { d.EnableDebugLayer() };
            assert_eq!(chamadas.load(Relaxed), 1);
        }
        assert_eq!(Arc::strong_count(&chamadas), 1);
        chamadas.store(0, Relaxed);
        {
            let hosp: ID3D12DeviceRemovedExtendedDataSettings = DredSimulado(chamadas.clone()).into();
            let mut saida = std::ptr::null_mut();
            assert_eq!(obter_com(&ID3D12DeviceRemovedExtendedDataSettings::IID, &mut saida, |i, s| {
                unsafe {
                    assert_eq!(*i, ID3D12DeviceRemovedExtendedDataSettings::IID);
                    *s = hosp.clone().into_raw();
                }
                S_OK
            }), S_OK);
            let d = unsafe { ID3D12DeviceRemovedExtendedDataSettings::from_raw(saida) };
            assert_eq!(d.as_raw(), hosp.as_raw());
            assert_eq!(chamadas.load(Relaxed), 0);
            unsafe { d.SetAutoBreadcrumbsEnablement(D3D12_DRED_ENABLEMENT_FORCED_ON) };
            assert_eq!(chamadas.load(Relaxed), 1);
        }
        assert_eq!(Arc::strong_count(&chamadas), 1);
    }

    #[test]
    fn diagnostico_recusa_ausencia_erro_e_iid_fora_do_contrato() {
        for iid in PERMITIDAS {
            for hr in [DXGI_ERROR_SDK_COMPONENT_MISSING, E_NOINTERFACE, E_FAIL, E_OUTOFMEMORY] {
                let mut saida = std::ptr::dangling_mut();
                assert_eq!(obter_com(iid, &mut saida, |i, s| {
                    unsafe {
                        assert_eq!(*i, *iid);
                        assert!((*s).is_null());
                        *s = std::ptr::dangling_mut();
                    }
                    hr
                }), hr);
                assert!(saida.is_null());
            }
        }
        let mut saida = std::ptr::dangling_mut();
        assert_eq!(obter_com(&ID3D12Debug::IID, &mut saida, |_, _| S_OK), E_UNEXPECTED);
        assert!(saida.is_null());
        for iid in [&ID3D12DeviceFactory::IID, &ID3D12SDKConfiguration::IID, &ID3D12Device::IID, &GUID::zeroed()] {
            saida = std::ptr::dangling_mut();
            assert_eq!(obter_com(iid, &mut saida, |_, _| panic!("IID fora da lista chegou ao host")), E_NOINTERFACE);
            assert!(saida.is_null());
        }
        saida = std::ptr::dangling_mut();
        assert_eq!(obter_com(std::ptr::null(), &mut saida, |_, _| panic!("IID nulo")), E_POINTER);
        assert!(saida.is_null());
        assert_eq!(obter_com(&ID3D12Device::IID, std::ptr::null_mut(), |_, _| panic!("IID fora da lista chegou ao host")), E_NOINTERFACE);
        let vida = Arc::new(AtomicUsize::new(0));
        for hr in [S_OK, DXGI_ERROR_SDK_COMPONENT_MISSING] {
            assert_eq!(obter_com(&ID3D12Debug::IID, std::ptr::null_mut(), |_, s| {
                if hr.is_ok() { unsafe { *s = ID3D12Debug::from(DebugSimulado(vida.clone())).into_raw() }; }
                hr
            }), hr);
            assert_eq!(Arc::strong_count(&vida), 1, "sem saída, a referência ficou presa");
        }
    }

    #[test]
    fn diagnostico_exportado_por_nome_e_ordinal_confere_host_sem_ativacao() {
        let _um = crate::UM_POR_VEZ.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let nome = crate::nomes("D3D12GetDebugInterface").unwrap();
        assert_eq!(crate::ordinal(102).and_then(crate::nomes), Some(nome));
        assert!(crate::nomes("D3D12GetInterface").is_none());
        assert!(crate::nomes("DXGIGetDebugInterface1").is_none());
        let f = unsafe { std::mem::transmute::<usize, extern "system" fn(*const GUID, *mut *mut c_void) -> HRESULT>(nome as usize) };
        for iid in PERMITIDAS {
            let mut real = std::ptr::null_mut();
            let mut fruki = std::ptr::null_mut();
            // Apenas consulta e solta os controladores, nunca ativa a camada,
            // muda configuração DRED ou submete trabalho à GPU.
            let hr = unsafe { D3D12GetDebugInterface(iid, &mut real) };
            let nosso = f(iid, &mut fruki);
            assert_eq!(hr, nosso, "IID {iid:?}");
            assert_eq!(hr, f(iid, std::ptr::null_mut()), "sem saída, IID {iid:?}");
            if hr.is_ok() {
                assert!(!real.is_null() && !fruki.is_null());
                unsafe {
                    let a = IUnknown::from_raw(real);
                    let b = IUnknown::from_raw(fruki);
                    // Prova que o ponteiro tem realmente o IID solicitado.
                    let mut p = std::ptr::null_mut();
                    assert!(a.query(iid, &mut p).is_ok());
                    drop(IUnknown::from_raw(p));
                    let mut p = std::ptr::null_mut();
                    assert!(b.query(iid, &mut p).is_ok());
                    drop(IUnknown::from_raw(p));
                }
            } else {
                assert!(fruki.is_null());
            }
        }
    }
}

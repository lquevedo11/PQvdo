//! Provedor DXR nativo para geometria que a própria Fruki descreve.
//! Isolado das interfaces COM ainda não implementadas: não anuncia suporte
//! geral ao programa, não interpreta BVH de outro driver ou endereços externos.
//! Fonte do contrato: https://microsoft.github.io/DirectX-Specs/d3d/Raytracing.html

use windows::Win32::Foundation::{E_INVALIDARG, E_NOTIMPL, E_POINTER, E_UNEXPECTED};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R32G32B32_FLOAT, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC};
use windows::core::{Interface, Result};

use crate::apresenta::buffer;
use crate::comum::executar;
use crate::dispositivo::nosso;
use crate::geometria_raios::{InstanciaRaios, validar};

const ALINHAR: u64 = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BYTE_ALIGNMENT as u64;

/// Tamanho de buffers exigido pelo driver atual. Não é uma estimativa do
/// tamanho de uma estrutura serializada em outro hardware.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MedidaRaios {
    pub blas: u64,
    pub tlas: u64,
    /// Os dois trabalhos são sequenciais, por isso podem reusar o mesmo scratch.
    pub scratch: u64,
}

/// Resultado de uma construção que já terminou na placa. O BLAS fica vivo
/// junto do TLAS, que contém suas referências; a geometria de entrada e
/// a memória temporária não são necessárias depois do fence da construção.
pub struct CenaRaios {
    tlas: ID3D12Resource,
    _blas: ID3D12Resource,
    pub medida: MedidaRaios,
}

impl CenaRaios {
    /// Endereço nativo para um consumidor DXR. Quem gravar novos trabalhos
    /// deve manter esta cena viva até esses trabalhos também terminarem.
    pub fn endereco_tlas(&self) -> u64 {
        // SAFETY: recurso nosso e vivo.
        unsafe { self.tlas.GetGPUVirtualAddress() }
    }
}

fn host(disp: &ID3D12Device) -> Result<ID3D12Device5> {
    let d = nosso(disp).ok_or(E_INVALIDARG)?;
    let mut op = D3D12_FEATURE_DATA_D3D12_OPTIONS5::default();
    // SAFETY: estrutura do tamanho e tipo pedidos; consultas no host real.
    unsafe {
        d.hosp.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS5, (&raw mut op).cast(), size_of_val(&op) as u32)?;
    }
    if op.RaytracingTier == D3D12_RAYTRACING_TIER_NOT_SUPPORTED {
        return Err(E_NOTIMPL.into());
    }
    d.hosp.cast()
}

fn geometria(n: u32, endereco: u64) -> D3D12_RAYTRACING_GEOMETRY_DESC {
    D3D12_RAYTRACING_GEOMETRY_DESC {
        Type: D3D12_RAYTRACING_GEOMETRY_TYPE_TRIANGLES,
        Flags: D3D12_RAYTRACING_GEOMETRY_FLAG_OPAQUE,
        Anonymous: D3D12_RAYTRACING_GEOMETRY_DESC_0 {
            Triangles: D3D12_RAYTRACING_GEOMETRY_TRIANGLES_DESC {
                VertexCount: n,
                VertexFormat: DXGI_FORMAT_R32G32B32_FLOAT,
                IndexFormat: DXGI_FORMAT_UNKNOWN,
                VertexBuffer: D3D12_GPU_VIRTUAL_ADDRESS_AND_STRIDE { StartAddress: endereco, StrideInBytes: 12 },
                ..Default::default()
            },
        },
    }
}
fn blas(g: &D3D12_RAYTRACING_GEOMETRY_DESC) -> D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
    D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
        Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL,
        Flags: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_NONE,
        NumDescs: 1,
        DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
        Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 { pGeometryDescs: g },
    }
}
fn tlas(n: u32, endereco: u64) -> D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
    D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
        Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL,
        Flags: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_NONE,
        NumDescs: n,
        DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
        Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 { InstanceDescs: endereco },
    }
}
fn medir(d: &ID3D12Device5, b: &D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS, t: &D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS) -> Result<MedidaRaios> {
    let (mut bi, mut ti) = (D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default(), D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default());
    // SAFETY: descrições nossas; a consulta não lê os endereços de dados GPU.
    unsafe {
        d.GetRaytracingAccelerationStructurePrebuildInfo(b, &mut bi);
        d.GetRaytracingAccelerationStructurePrebuildInfo(t, &mut ti);
    }
    medida(bi, ti)
}
fn medida(b: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO, t: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO) -> Result<MedidaRaios> {
    let alinhar = |n: u64| -> Result<u64> { n.checked_next_multiple_of(ALINHAR).filter(|n| *n > 0).ok_or(E_INVALIDARG.into()) };
    // Cada construção não vazia deve ter uma resposta real e espaço suficiente.
    Ok(MedidaRaios {
        blas: alinhar(b.ResultDataMaxSizeInBytes)?,
        tlas: alinhar(t.ResultDataMaxSizeInBytes)?,
        scratch: alinhar(b.ScratchDataSizeInBytes)?.max(alinhar(t.ScratchDataSizeInBytes)?),
    })
}

/// Preflight sem criar recursos. O método de prebuild só verifica se os
/// endereços são nulos, conforme o contrato público; 256 é um valor não nulo
/// alinhado e nunca usado para construir.
pub fn medir_raios(disp: &ID3D12Device, vertices: &[[f32; 3]], instancias: &[InstanciaRaios]) -> Result<MedidaRaios> {
    validar(vertices, instancias).map_err(|_| E_INVALIDARG)?;
    let d = host(disp)?;
    let g = geometria(vertices.len() as u32, ALINHAR);
    medir(&d, &blas(&g), &tlas(instancias.len() as u32, ALINHAR))
}

fn memoria(disp: &ID3D12Device, bytes: u64, estado: D3D12_RESOURCE_STATES) -> Result<ID3D12Resource> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER, Width: bytes, Height: 1, DepthOrArraySize: 1,
        MipLevels: 1, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let p = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, CreationNodeMask: 1, VisibleNodeMask: 1, ..Default::default() };
    let mut r = None;
    // SAFETY: descrições próprias. Passamos pelo dispositivo Fruki para contar
    // essas alocações como escritas essenciais, sem deslocá-las ao heap errado.
    unsafe { disp.CreateCommittedResource(&p, D3D12_HEAP_FLAG_NONE, &desc, estado, None, &mut r)?; }
    r.ok_or(E_UNEXPECTED.into())
}
fn subir<T: Copy>(disp: &ID3D12Device, dados: &[T]) -> Result<ID3D12Resource> {
    let bytes = size_of_val(dados);
    let r = buffer(disp, D3D12_HEAP_TYPE_UPLOAD, bytes as u64)?;
    let mut mapa = std::ptr::null_mut();
    // SAFETY: recurso de upload próprio; tipos de entrada são posições f32 ou
    // D3D12_RAYTRACING_INSTANCE_DESC públicos, inicializados e repr(C).
    unsafe {
        r.Map(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }), Some(&mut mapa))?;
        if mapa.is_null() {
            r.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
            return Err(E_POINTER.into());
        }
        std::ptr::copy_nonoverlapping(dados.as_ptr(), mapa.cast::<T>(), dados.len());
        r.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: bytes }));
    }
    Ok(r)
}
fn endereco(r: &ID3D12Resource, alinhamento: u64) -> Result<u64> {
    // SAFETY: recurso vivo.
    let e = unsafe { r.GetGPUVirtualAddress() };
    if e == 0 || e % alinhamento != 0 { return Err(E_UNEXPECTED.into()); }
    Ok(e)
}
fn instancia(i: &InstanciaRaios, b: u64) -> D3D12_RAYTRACING_INSTANCE_DESC {
    D3D12_RAYTRACING_INSTANCE_DESC {
        Transform: i.transformacao,
        // Os campos públicos C de 24 + 8 bits na estrutura D3D12.
        _bitfield1: i.id | (u32::from(i.mascara) << 24),
        _bitfield2: 0,
        AccelerationStructure: b,
    }
}
fn barreira_uav() -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        // Barreira global: ordena tanto a leitura do BLAS pelo TLAS quanto
        // a reutilização do mesmo scratch.
        Anonymous: D3D12_RESOURCE_BARRIER_0 { UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER { pResource: std::mem::ManuallyDrop::new(None) }) },
    }
}

/// Constroi um BLAS de triângulos opacos e um TLAS de instâncias. Só usa
/// endereços de recursos que acabou de alocar, e só devolve a cena depois
/// do fence. Não ativa o ray tracing geral do runtime.
pub fn construir_raios(disp: &ID3D12Device, vertices: &[[f32; 3]], instancias: &[InstanciaRaios]) -> Result<CenaRaios> {
    let m = medir_raios(disp, vertices, instancias)?;
    let d = host(disp)?;
    let v = subir(disp, vertices)?;
    let b = memoria(disp, m.blas, D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE)?;
    let t = memoria(disp, m.tlas, D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE)?;
    let scratch = memoria(disp, m.scratch, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
    let (bv, tv, sv) = (endereco(&b, ALINHAR)?, endereco(&t, ALINHAR)?, endereco(&scratch, ALINHAR)?);
    let dados: Vec<_> = instancias.iter().map(|i| instancia(i, bv)).collect();
    let i = subir(disp, &dados)?;
    let geom = geometria(vertices.len() as u32, endereco(&v, 4)?);
    let bi = blas(&geom);
    let ti = tlas(instancias.len() as u32, endereco(&i, u64::from(D3D12_RAYTRACING_INSTANCE_DESCS_BYTE_ALIGNMENT))?);
    let fila: ID3D12CommandQueue;
    let aloc: ID3D12CommandAllocator;
    let lista: ID3D12GraphicsCommandList4;
    let base: ID3D12GraphicsCommandList;
    let host_base: ID3D12Device = d.cast()?;
    // SAFETY: todos os objetos, endereços e descrições são nossos; o host
    // recebe lista nativa, sem passar pelos métodos DXR ainda recusados da COM.
    unsafe {
        fila = d.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })?;
        aloc = d.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
        lista = d.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &aloc, None)?;
        lista.BuildRaytracingAccelerationStructure(&D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
            DestAccelerationStructureData: bv, Inputs: bi, ScratchAccelerationStructureData: sv, SourceAccelerationStructureData: 0
        }, None);
        lista.ResourceBarrier(&[barreira_uav()]);
        lista.BuildRaytracingAccelerationStructure(&D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
            DestAccelerationStructureData: tv, Inputs: ti, ScratchAccelerationStructureData: sv, SourceAccelerationStructureData: 0
        }, None);
        lista.ResourceBarrier(&[barreira_uav()]);
        lista.Close()?;
        base = lista.cast()?;
    }
    // Mesmo executor da Fruki: em erro após envio guarda tudo se não puder
    // provar que a placa terminou/perdeu o dispositivo. Nunca solta scratch,
    // buffers ou alocador ainda em uso.
    let (b, t, _, _, _, _) = executar(&host_base, &fila, &base, (b, t, scratch, v, i, aloc))?;
    unsafe { host_base.GetDeviceRemovedReason()?; }
    Ok(CenaRaios { tlas: t, _blas: b, medida: m })
}

#[cfg(test)]
mod testes {
    use super::*;
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    #[test]
    fn prebuild_recusa_zero_e_overflow() {
        let mut d = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO {
            ResultDataMaxSizeInBytes: 257, ScratchDataSizeInBytes: 513, UpdateScratchDataSizeInBytes: 0
        };
        let m = medida(d, d).unwrap();
        assert_eq!(m, MedidaRaios { blas: 512, tlas: 512, scratch: 768 });
        d.ScratchDataSizeInBytes = 0;
        assert!(medida(d, d).is_err());
        d.ScratchDataSizeInBytes = u64::MAX;
        assert!(medida(d, d).is_err());
    }
    #[test]
    fn instancia_publica_campos_sem_sobreposicao() {
        let mut i = InstanciaRaios::identidade(0xff_ffff);
        i.mascara = 0xa5;
        let n = instancia(&i, 4096);
        assert_eq!(n._bitfield1, 0xa5ff_ffff);
        assert_eq!(n._bitfield2, 0);
        assert_eq!(n.AccelerationStructure, 4096);
        assert_eq!(size_of_val(&n), 64);
    }

    /// Monta a cena pela Fruki e lança 64 raios nela, também pela Fruki. O que
    /// cada um acerta é calculado à mão.
    #[test]
    fn os_raios_acertam_o_que_se_montou() {
        static CS: &[u8] = include_bytes!("../../gerado/raios_cs.dxil");
        let _vez = crate::UM_POR_VEZ.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut p: Option<ID3D12Device> = None;
        // SAFETY: o dispositivo padrão do sistema.
        unsafe { D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut p) }.unwrap();
        let antes = crate::vivos();
        let d = crate::envolver(p.unwrap(), Box::new(fruki_contrato::Admissao::nova(0, 0))).unwrap();
        let v = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
        let em = |id, x, z, mascara| {
            let mut i = InstanciaRaios::identidade(id);
            (i.transformacao[3], i.transformacao[11], i.mascara) = (x, z, mascara);
            i
        };
        // A terceira tem máscara zero: está na cena e nenhum raio a vê.
        let cena = match construir_raios(&d, &v, &[em(5, 0., 0., 0xff), em(9, 2., 1., 1), em(7, 4., 0., 0)]) {
            Err(e) if e.code() == E_NOTIMPL => return println!("INCOMPLETO: esta placa não tem traçado de raios"),
            r => r.unwrap(),
        };
        // SAFETY: objetos deste dispositivo, vivos até a cerca de `executar`.
        let lido = unsafe {
            let raiz: ID3D12RootSignature = d.CreateRootSignature(0, CS).unwrap();
            let pso: ID3D12PipelineState = d.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&raiz),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: CS.as_ptr().cast(), BytecodeLength: CS.len() },
                ..Default::default()
            }).unwrap();
            let saida = memoria(&d, 256, D3D12_RESOURCE_STATE_UNORDERED_ACCESS).unwrap();
            let volta = buffer(&d, D3D12_HEAP_TYPE_READBACK, 256).unwrap();
            let fila: ID3D12CommandQueue = d.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).unwrap();
            let aloc: ID3D12CommandAllocator = d.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let l: ID3D12GraphicsCommandList = d.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &aloc, &pso).unwrap();
            l.SetComputeRootSignature(&raiz);
            l.SetComputeRootShaderResourceView(0, cena.endereco_tlas());
            l.SetComputeRootUnorderedAccessView(1, saida.GetGPUVirtualAddress());
            l.Dispatch(1, 1, 1);
            l.ResourceBarrier(&[D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                Anonymous: D3D12_RESOURCE_BARRIER_0 {
                    Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                        pResource: std::mem::transmute_copy(&saida),
                        Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                        StateBefore: D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                        StateAfter: D3D12_RESOURCE_STATE_COPY_SOURCE,
                    }),
                },
                ..Default::default()
            }]);
            l.CopyResource(&volta, &saida);
            l.Close().unwrap();
            let (_, _, _, _, volta) = executar(&d, &fila, &l, (raiz, pso, aloc, saida, volta)).unwrap();
            d.GetDeviceRemovedReason().unwrap();
            let mut m = std::ptr::null_mut();
            volta.Map(0, None, Some(&mut m)).unwrap();
            let r = m.cast::<[u32; 64]>().read();
            volta.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
            r
        };
        let certo: [u32; 64] = std::array::from_fn(|i| {
            let (x, y) = (((i % 16) as f32 + 0.5) * 0.375, ((i / 16) as f32 + 0.5) * 0.25);
            let dentro = |x: f32| x > 0. && x + y < 1.;
            if dentro(x) { 5 * 256 + 1 } else if dentro(x - 2.) { 9 * 256 + 2 } else { 0 }
        });
        assert!(certo.contains(&1281) && certo.contains(&2306));
        assert_eq!(lido, certo);
        drop((cena, d));
        assert_eq!(crate::vivos(), antes);
    }
}

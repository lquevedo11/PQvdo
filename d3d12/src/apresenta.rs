use std::mem::ManuallyDrop;
use std::sync::Arc;

use fruki_contrato::Conta;
use windows::Win32::Foundation::{E_INVALIDARG, HWND, RECT, S_OK};
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{AsImpl, BOOL, Interface, Result};

use crate::comum::{Marco, Nucleo, emprestar};
use crate::fila::Fila;
use crate::recurso::Recurso;

const VERTICE: &[u8] = include_bytes!("../../gerado/painel_vs.dxil");
const PIXEL: &[u8] = include_bytes!("../../gerado/painel_ps.dxil");
const TELAS: u32 = 3;
/// Quantos quadros a CPU pode deixar na fila da placa.
const ADIANTE: usize = 2;

/// Uma imagem para pôr por cima do quadro: BGRA, alfa pré-multiplicado, linhas
/// sem folga.
pub struct Painel<'a> {
    pub x: u32,
    pub y: u32,
    pub largura: u32,
    pub altura: u32,
    pub pontos: &'a [u8],
    /// Muda quando os pontos mudam: só então sobem de novo para a placa.
    pub versao: u64,
}

struct Quadro {
    alocador: ID3D12CommandAllocator,
    valor: u64,
    envio: Option<(ID3D12Resource, u64)>,
    /// Para onde a tela é copiada quando pedem uma foto dela.
    foto: Option<ID3D12Resource>,
    /// A do programa, que a pode soltar com a nossa cópia ainda na placa.
    imagem: Option<ID3D12Resource>,
}

struct NaPlaca {
    textura: ID3D12Resource,
    tamanho: (u32, u32),
    versao: u64,
}

/// Leva a imagem pronta do programa para uma janela, com o painel por cima.
pub struct Apresentador {
    nucleo: Arc<Nucleo>,
    disp: ID3D12Device,
    marco: Marco,
    corrente: IDXGISwapChain3,
    rasga: bool,
    desc: D3D12_RESOURCE_DESC,
    lista: ID3D12GraphicsCommandList,
    quadros: [Quadro; ADIANTE],
    alvos: ID3D12DescriptorHeap,
    visiveis: ID3D12DescriptorHeap,
    raiz: ID3D12RootSignature,
    pintar: ID3D12PipelineState,
    painel: Option<NaPlaca>,
}

/// O que um quadro fez de fato.
pub struct Feito {
    /// Present aceitou a composição com S_OK (não prova scanout).
    pub apresentado: bool,
    /// O intervalo que o `Present` recebeu: 1 espera a tela, 0 não.
    pub intervalo: u32,
    /// A tela pronta, quando pedida: linhas sem folga, no formato da imagem.
    pub tela: Option<Vec<u8>>,
}

fn vira(r: &ID3D12Resource, de: D3D12_RESOURCE_STATES, para: D3D12_RESOURCE_STATES) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: emprestar(r.as_raw()),
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: de,
                StateAfter: para,
            }),
        },
    }
}

pub(crate) fn buffer(disp: &ID3D12Device, tipo: D3D12_HEAP_TYPE, bytes: u64) -> Result<ID3D12Resource> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let estado = if tipo == D3D12_HEAP_TYPE_READBACK { D3D12_RESOURCE_STATE_COPY_DEST } else { D3D12_RESOURCE_STATE_GENERIC_READ };
    criar_recurso(disp, tipo, &desc, estado)
}

fn criar_recurso(disp: &ID3D12Device, tipo: D3D12_HEAP_TYPE, d: &D3D12_RESOURCE_DESC, e: D3D12_RESOURCE_STATES) -> Result<ID3D12Resource> {
    let mut r = None;
    let p = D3D12_HEAP_PROPERTIES { Type: tipo, ..Default::default() };
    // SAFETY: descrições nossas; a resposta vai para `r`.
    unsafe { disp.CreateCommittedResource(&p, D3D12_HEAP_FLAG_NONE, d, e, None, &mut r) }?;
    Ok(r.expect("criado com sucesso"))
}

pub(crate) fn no_buffer(r: &ID3D12Resource, f: D3D12_PLACED_SUBRESOURCE_FOOTPRINT) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        pResource: emprestar(r.as_raw()),
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: f },
    }
}

pub(crate) fn na_textura(r: &ID3D12Resource, parte: u32) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        pResource: emprestar(r.as_raw()),
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: parte },
    }
}

/// Como uma imagem fica num buffer: a disposição e os bytes.
fn em_linhas(disp: &ID3D12Device, d: &D3D12_RESOURCE_DESC) -> (D3D12_PLACED_SUBRESOURCE_FOOTPRINT, u64) {
    let (mut f, mut n) = (D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(), 0);
    // SAFETY: consulta que preenche estruturas nossas.
    unsafe { disp.GetCopyableFootprints(d, 0, 1, 0, Some(&mut f), None, None, Some(&mut n)) };
    (f, n)
}

fn descritores(disp: &ID3D12Device, tipo: D3D12_DESCRIPTOR_HEAP_TYPE, n: u32, flags: D3D12_DESCRIPTOR_HEAP_FLAGS) -> Result<ID3D12DescriptorHeap> {
    let d = D3D12_DESCRIPTOR_HEAP_DESC { Type: tipo, NumDescriptors: n, Flags: flags, NodeMask: 0 };
    // SAFETY: descrição nossa.
    unsafe { disp.CreateDescriptorHeap(&d) }
}

impl Apresentador {
    /// `fila` e `imagem` são objetos deste runtime; toda imagem apresentada
    /// depois tem de ter o tamanho e o formato desta. A janela estica a imagem.
    pub fn novo(fila: &ID3D12CommandQueue, imagem: &ID3D12Resource, janela: HWND) -> Result<Self> {
        // SAFETY: objetos deste runtime, pelo contrato; o resto são chamadas
        // com estruturas nossas.
        unsafe {
            let fila: &Fila = fila.as_impl();
            let nucleo = fila.nucleo.clone();
            let disp = nucleo.hosp.clone();
            let fila = fila.hosp.clone();
            let desc = <ID3D12Resource as AsImpl<Recurso>>::as_impl(imagem).hosp.GetDesc();
            let fabrica: IDXGIFactory5 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let mut rasga = BOOL(0);
            let sabe = fabrica.CheckFeatureSupport(DXGI_FEATURE_PRESENT_ALLOW_TEARING, (&raw mut rasga).cast(), size_of::<BOOL>() as u32);
            let rasga = sabe.is_ok() && rasga.as_bool();
            let corrente: IDXGISwapChain3 = fabrica
                .CreateSwapChainForHwnd(
                    &fila,
                    janela,
                    &DXGI_SWAP_CHAIN_DESC1 {
                        Width: desc.Width as u32,
                        Height: desc.Height,
                        Format: desc.Format,
                        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                        BufferCount: TELAS,
                        Scaling: DXGI_SCALING_STRETCH,
                        SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                        AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                        Flags: if rasga { DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 as u32 } else { 0 },
                        ..Default::default()
                    },
                    None,
                    None,
                )?
                .cast()?;
            // Alt+Enter do DXGI trocaria o modo da tela por baixo do programa.
            fabrica.MakeWindowAssociation(janela, DXGI_MWA_NO_ALT_ENTER)?;

            let raiz: ID3D12RootSignature = disp.CreateRootSignature(0, VERTICE)?;
            let codigo = |b: &'static [u8]| D3D12_SHADER_BYTECODE { pShaderBytecode: b.as_ptr().cast(), BytecodeLength: b.len() };
            let mut p = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: emprestar(raiz.as_raw()),
                VS: codigo(VERTICE),
                PS: codigo(PIXEL),
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC { FillMode: D3D12_FILL_MODE_SOLID, CullMode: D3D12_CULL_MODE_NONE, ..Default::default() },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                NumRenderTargets: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            p.RTVFormats[0] = desc.Format;
            p.BlendState.RenderTarget[0] = D3D12_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D12_BLEND_ONE,
                DestBlend: D3D12_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D12_BLEND_OP_ADD,
                SrcBlendAlpha: D3D12_BLEND_ONE,
                DestBlendAlpha: D3D12_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D12_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
                ..Default::default()
            };
            let pintar = disp.CreateGraphicsPipelineState(&p)?;
            let alocador = || disp.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT);
            let quadro = |alocador| Quadro { alocador, valor: 0, envio: None, foto: None, imagem: None };
            let quadros = [quadro(alocador()?), quadro(alocador()?)];
            let lista: ID3D12GraphicsCommandList = disp.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &quadros[0].alocador, None)?;
            lista.Close()?;
            let alvos = descritores(&disp, D3D12_DESCRIPTOR_HEAP_TYPE_RTV, TELAS, D3D12_DESCRIPTOR_HEAP_FLAG_NONE)?;
            let passo = disp.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) as usize;
            for i in 0..TELAS {
                let tela: ID3D12Resource = corrente.GetBuffer(i)?;
                let em = alvos.GetCPUDescriptorHandleForHeapStart().ptr + passo * i as usize;
                disp.CreateRenderTargetView(&tela, None, D3D12_CPU_DESCRIPTOR_HANDLE { ptr: em });
            }
            Ok(Self {
                visiveis: descritores(&disp, D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, ADIANTE as u32, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE)?,
                marco: Marco::novo(&disp, fila)?,
                nucleo, disp, corrente, rasga, desc, lista, quadros, alvos, raiz, pintar, painel: None,
            })
        }
    }

    /// Põe `imagem` na tela. O programa a entrega em `COPY_SOURCE`, e ela
    /// continua assim; as listas que a desenharam já têm de estar na fila.
    pub fn apresentar(&mut self, imagem: &ID3D12Resource, painel: Option<&Painel>, vsync: bool, capturar: bool) -> Result<Feito> {
        let vez = (self.marco.enviado % ADIANTE as u64) as usize;
        self.marco.esperar(self.quadros[vez].valor)?;
        // SAFETY: a placa já largou o alocador, o envio e o descritor desta vez;
        // `imagem` é deste runtime, pelo contrato.
        unsafe {
            let hosp = &<ID3D12Resource as AsImpl<Recurso>>::as_impl(imagem).hosp;
            let d = hosp.GetDesc();
            if (d.Width, d.Height, d.Format) != (self.desc.Width, self.desc.Height, self.desc.Format) {
                return Err(E_INVALIDARG.into());
            }
            let i = self.corrente.GetCurrentBackBufferIndex();
            let tela: ID3D12Resource = self.corrente.GetBuffer(i)?;
            self.quadros[vez].alocador.Reset()?;
            self.lista.Reset(&self.quadros[vez].alocador, None)?;
            self.lista.ResourceBarrier(&[vira(&tela, D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_COPY_DEST)]);
            self.lista.CopyResource(&tela, hosp);
            let mut estado = D3D12_RESOURCE_STATE_COPY_DEST;
            if let Some(p) = painel.filter(|p| p.largura != 0 && p.altura != 0) {
                self.subir(vez, p)?;
                self.lista.ResourceBarrier(&[vira(&tela, estado, D3D12_RESOURCE_STATE_RENDER_TARGET)]);
                estado = D3D12_RESOURCE_STATE_RENDER_TARGET;
                self.pintar_painel(vez, i, p);
            }
            self.quadros[vez].foto = if capturar {
                let (f, n) = em_linhas(&self.disp, &self.desc);
                let volta = buffer(&self.disp, D3D12_HEAP_TYPE_READBACK, n)?;
                self.lista.ResourceBarrier(&[vira(&tela, estado, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
                estado = D3D12_RESOURCE_STATE_COPY_SOURCE;
                self.lista.CopyTextureRegion(&no_buffer(&volta, f), 0, 0, 0, &na_textura(&tela, 0), None);
                Some(volta)
            } else {
                None
            };
            self.lista.ResourceBarrier(&[vira(&tela, estado, D3D12_RESOURCE_STATE_PRESENT)]);
            self.lista.Close()?;
            let lista = self.lista.cast()?;
            self.quadros[vez].imagem = Some(imagem.clone());
            self.quadros[vez].valor = self.marco.enviado + 1;
            self.marco.enviar(lista)?;
            let intervalo = u32::from(vsync);
            let sem_espera = if self.rasga && !vsync { DXGI_PRESENT_ALLOW_TEARING } else { DXGI_PRESENT(0) };
            let hr = self.corrente.Present(intervalo, sem_espera);
            hr.ok()?;
            let tela = match &self.quadros[vez].foto {
                Some(foto) => {
                    self.marco.esperar(self.marco.enviado)?;
                    Some(ler(foto, &self.disp, &self.desc)?)
                }
                None => None,
            };
            Ok(Feito { apresentado: hr == S_OK, intervalo, tela })
        }
    }

    /// A memória como o sistema a conta agora.
    pub fn conta(&self) -> Conta {
        self.nucleo.conta()
    }

    /// Quantos quadros a tela mostrou, e quando foi o último, em contagens do
    /// relógio do sistema. `None` quando o sistema não informa.
    pub fn exibidos(&self) -> Option<(u32, i64)> {
        let mut e = DXGI_FRAME_STATISTICS::default();
        // SAFETY: consulta que preenche a nossa estrutura.
        unsafe { self.corrente.GetFrameStatistics(&mut e) }.ok()?;
        (e.SyncQPCTime != 0).then_some((e.PresentCount, e.SyncQPCTime))
    }

    unsafe fn subir(&mut self, vez: usize, p: &Painel) -> Result<()> {
        assert_eq!(p.pontos.len(), p.largura as usize * p.altura as usize * 4);
        let tamanho = (p.largura, p.altura);
        if self.painel.as_ref().is_some_and(|n| n.versao == p.versao && n.tamanho == tamanho) {
            return Ok(());
        }
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: p.largura.into(),
            Height: p.altura,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        // SAFETY: como em `apresentar`; a cópia fica dentro do buffer mapeado.
        unsafe {
            if self.painel.as_ref().is_none_or(|n| n.tamanho != tamanho) {
                // Trocar de tamanho é raro: espera a placa largar a textura velha.
                self.marco.esperar(self.marco.enviado)?;
                let textura = criar_recurso(&self.disp, D3D12_HEAP_TYPE_DEFAULT, &desc, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE)?;
                let passo = self.disp.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
                for i in 0..ADIANTE {
                    let em = self.visiveis.GetCPUDescriptorHandleForHeapStart().ptr + passo * i;
                    self.disp.CreateShaderResourceView(&textura, None, D3D12_CPU_DESCRIPTOR_HANDLE { ptr: em });
                }
                self.painel = Some(NaPlaca { textura, tamanho, versao: p.versao });
            }
            let (f, n) = em_linhas(&self.disp, &desc);
            let q = &mut self.quadros[vez];
            if q.envio.as_ref().is_none_or(|e| e.1 < n) {
                q.envio = Some((buffer(&self.disp, D3D12_HEAP_TYPE_UPLOAD, n)?, n));
            }
            let envio = &q.envio.as_ref().expect("posto acima").0;
            let mut m = std::ptr::null_mut();
            envio.Map(0, None, Some(&mut m))?;
            for (y, linha) in p.pontos.chunks_exact(p.largura as usize * 4).enumerate() {
                m.cast::<u8>().add(y * f.Footprint.RowPitch as usize).copy_from_nonoverlapping(linha.as_ptr(), linha.len());
            }
            envio.Unmap(0, None);
            let n = self.painel.as_mut().expect("posto acima");
            n.versao = p.versao;
            self.lista.ResourceBarrier(&[vira(&n.textura, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COPY_DEST)]);
            self.lista.CopyTextureRegion(&na_textura(&n.textura, 0), 0, 0, 0, &no_buffer(envio, f), None);
            self.lista.ResourceBarrier(&[vira(&n.textura, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE)]);
        }
        Ok(())
    }

    unsafe fn pintar_painel(&self, vez: usize, tela: u32, p: &Painel) {
        let (l, a) = (self.desc.Width as f32, self.desc.Height as f32);
        let (x, y) = (p.x as f32, p.y as f32);
        let (dir, base) = (x + p.largura as f32, y + p.altura as f32);
        let k = [x / l * 2.0 - 1.0, 1.0 - y / a * 2.0, dir / l * 2.0 - 1.0, 1.0 - base / a * 2.0, x, y];
        // SAFETY: lista aberta; objetos vivos até a cerca deste quadro.
        unsafe {
            let passo = |t| self.disp.GetDescriptorHandleIncrementSize(t);
            let alvo = D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: self.alvos.GetCPUDescriptorHandleForHeapStart().ptr + (passo(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) * tela) as usize,
            };
            let visivel = D3D12_GPU_DESCRIPTOR_HANDLE {
                ptr: self.visiveis.GetGPUDescriptorHandleForHeapStart().ptr + u64::from(passo(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV)) * vez as u64,
            };
            let li = &self.lista;
            li.OMSetRenderTargets(1, Some(&alvo), false, None);
            li.RSSetViewports(&[D3D12_VIEWPORT { Width: l, Height: a, MaxDepth: 1.0, ..Default::default() }]);
            li.RSSetScissorRects(&[RECT { left: 0, top: 0, right: l as i32, bottom: a as i32 }]);
            li.SetPipelineState(&self.pintar);
            li.SetGraphicsRootSignature(&self.raiz);
            li.SetDescriptorHeaps(&[Some(self.visiveis.clone())]);
            li.SetGraphicsRoot32BitConstants(0, k.len() as u32, k.as_ptr().cast(), 0);
            li.SetGraphicsRootDescriptorTable(1, visivel);
            li.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            li.DrawInstanced(4, 1, 0, 0);
        }
    }
}

fn ler(volta: &ID3D12Resource, disp: &ID3D12Device, d: &D3D12_RESOURCE_DESC) -> Result<Vec<u8>> {
    let (mut f, mut linha, mut total) = (D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(), 0, 0);
    let mut m = std::ptr::null_mut();
    // SAFETY: a placa já terminou a cópia, e cada linha cabe no buffer.
    unsafe {
        disp.GetCopyableFootprints(d, 0, 1, 0, Some(&mut f), None, Some(&mut linha), Some(&mut total));
        volta.Map(0, None, Some(&mut m))?;
        let todos = std::slice::from_raw_parts(m.cast::<u8>(), total as usize);
        let pontos = todos.chunks(f.Footprint.RowPitch as usize).flat_map(|l| &l[..linha as usize]).copied().collect();
        volta.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
        Ok(pontos)
    }
}

impl Drop for Apresentador {
    fn drop(&mut self) {
        let quadros = self.quadros.each_mut().map(|q| (q.alocador.clone(), q.envio.take(), q.foto.take(), q.imagem.take()));
        let fixos = (self.corrente.clone(), self.alvos.clone(), self.visiveis.clone(), self.raiz.clone(), self.pintar.clone());
        self.marco.soltar((quadros, fixos, self.lista.clone(), self.painel.take()));
    }
}

#[cfg(test)]
mod provas {
    use std::sync::atomic::Ordering::SeqCst;

    use fruki_contrato::NaPlaca as TudoNaPlaca;
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP};
    use windows::core::w;

    use super::*;
    use crate::envios::provas::{FALHAM, Troca, espiar, sinal};

    #[test]
    fn um_sinal_que_falha_nao_solta_nada_em_uso_nem_trava() {
        let _um = crate::UM_POR_VEZ.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: objetos nossos; a tabela da fila é devolvida antes do fim dela.
        unsafe {
            let mut hosp: Option<ID3D12Device> = None;
            D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut hosp).unwrap();
            let hosp = hosp.unwrap();
            let disp = crate::envolver(hosp.clone(), Box::new(TudoNaPlaca)).unwrap();
            let fila: ID3D12CommandQueue = disp.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).unwrap();
            let d = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D, Width: 64, Height: 64, DepthOrArraySize: 1, MipLevels: 1, Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, ..Default::default()
            };
            let imagem = criar_recurso(&disp, D3D12_HEAP_TYPE_DEFAULT, &d, D3D12_RESOURCE_STATE_COPY_SOURCE).unwrap();
            let janela = CreateWindowExW(Default::default(), w!("STATIC"), w!("prova"), WS_POPUP, 0, 0, 64, 64, None, None, None, None).unwrap();
            let mut a = Apresentador::novo(&fila, &imagem, janela).unwrap();
            assert!(a.apresentar(&imagem, None, false, true).unwrap().tela.is_some());

            let (q, cerca) = (a.marco.fila.clone(), a.marco.cerca.clone());
            espiar(&q, &cerca, &cerca, &hosp);
            let troca = Troca::<ID3D12CommandQueue_Vtbl>::nova(q.as_raw(), |t| t.Signal = sinal);
            FALHAM.store(1, SeqCst);
            assert!(a.apresentar(&imagem, None, false, true).is_err());
            assert!(a.quadros.iter().filter(|q| q.foto.is_some()).count() == 2, "a foto em uso foi solta");
            // Os dois quadros seguintes passam pelo que ficou devendo.
            for _ in 0..3 {
                assert!(a.apresentar(&imagem, None, false, true).unwrap().tela.is_some());
            }
            FALHAM.store(1, SeqCst);
            assert!(a.apresentar(&imagem, None, false, false).is_err());
            let (enviado, antes) = (a.marco.enviado, crate::vivos());
            drop(imagem);
            assert_eq!(crate::vivos(), antes, "soltou a imagem com a cópia na placa");
            drop(a);
            assert!(crate::vivos() < antes, "ficou com a imagem");
            assert!(cerca.GetCompletedValue() >= enviado, "soltou sem a placa acabar");
            drop(troca);
            DestroyWindow(janela).unwrap();
        }
    }
}

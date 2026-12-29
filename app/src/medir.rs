//! Mede uma carga nossa, sempre a mesma, com e sem o controlador de memória.
//!
//! Cada quadro sobe recursos pelos [`Envios`], enche um buffer, desenha e copia
//! as texturas já entregues para a imagem. Só o que a imagem e os bytes finais
//! provam igual é comparado, e a diferença sai ao lado do ruído: o quanto duas
//! corridas do mesmo lado já diferem entre si.

use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::mem::ManuallyDrop;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use fruki_contrato::{Admissao, Conta, FrukiClass, FrukiHostState, Onde, Pedido, Politica};
use fruki_core::fruki_stream::FrukiQueueError;
use fruki_d3d12::{Envios, ErroEnvio, Marco, envolver, medir, retidas, vivos};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use crate::cache::{Cache, Chave, Origem};
use crate::enviar::{dados, desc, ler};
use crate::interfaces::{CS, desc_c, desc_g, vira};
use crate::{conferir, placa};

const LADO: u32 = 1024;
const DESENHOS: u32 = 8;
/// As texturas que cada quadro copia para a metade esquerda da imagem.
pub const TELHAS: usize = 8;
pub const TELHA: u32 = 256;
pub const BYTES: usize = (TELHA * TELHA * 4) as usize;
const ESSENCIAL: usize = 64 << 10;
/// Conteúdos diferentes, feitos antes de medir.
const CONTEUDOS: u64 = 16;
const AQUECER: u64 = 120;
const MEDIR: u64 = 600;
/// Quantos quadros a CPU pode deixar na fila da placa.
const ADIANTE: usize = 2;
/// `true` é com o controlador. Cada lado pega cada lugar da ordem o mesmo tanto,
/// para o que esquenta ou esfria com o tempo pesar igual.
const ORDEM: [bool; 8] = [false, true, true, false, true, false, false, true];
const VEZES_CACHE: usize = 5;
/// Em por cento. Com os dois lados iguais, uma ou outra linha passa do ruído por
/// 2 ou 3: menos que isto não se afirma.
const PISO: f64 = 5.0;
/// Abaixo disto não se mede: a carga usa poucos MB, mas as reservas do
/// controlador passariam a adiar, e aí são cargas diferentes.
const RAM_LIVRE: u64 = 1 << 30;
const PLACA_LIVRE: u64 = 1 << 30;

pub enum Falha {
    Erro(String),
    /// Nada quebrou, mas os dois lados não fizeram o mesmo trabalho.
    NaoMede(String),
}
pub type R<T> = Result<T, Falha>;

impl From<String> for Falha {
    fn from(e: String) -> Self {
        Self::Erro(e)
    }
}
impl From<windows::core::Error> for Falha {
    fn from(e: windows::core::Error) -> Self {
        Self::Erro(e.to_string())
    }
}

pub fn certo(c: bool, o: &str) -> R<()> {
    if c { Ok(()) } else { Err(Falha::Erro(o.to_owned())) }
}

/// O lado sem controlador: tudo na placa, e nada espera. O `NaPlaca` não serve,
/// porque não diz como está o PC, e sem isso o adiantado nunca anda.
pub struct Sem;
impl Politica for Sem {
    fn colocar(&self, _: &Pedido, _: &dyn Fn() -> Conta) -> Option<Onde> {
        Some(Onde::Placa)
    }
    fn pc(&self, _: &dyn Fn() -> Conta) -> FrukiHostState {
        FrukiHostState::Healthy
    }
}

/// O quadro e a classe estão na chave, e o conteúdo sai dela.
fn chave(quadro: u64, classe: FrukiClass) -> u64 {
    quadro * 4 + match classe { FrukiClass::Visible => 0, FrukiClass::Prefetch => 1, FrukiClass::Essential => 2 }
}
fn conteudo(chave: u64) -> usize {
    ((chave / 4 + chave % 4) % CONTEUDOS) as usize
}

/// Em microssegundos.
#[derive(Default, Clone)]
struct Amostra {
    quadro: f64,
    espera: f64,
    envio: f64,
    desenho: f64,
    gpu: Option<f64>,
    bytes: u64,
    adiados: usize,
}

struct Vez {
    aloc: ID3D12CommandAllocator,
    valor: u64,
    /// O quadro cujos carimbos estão por ler.
    carimbos: Option<usize>,
    /// O que a lista desta vez copia: pode sair da cena antes de a placa acabar.
    telhas: Vec<ID3D12Resource>,
}

pub struct Cena {
    pub marco: Marco,
    lista: ID3D12GraphicsCommandList,
    raiz: ID3D12RootSignature,
    encher: ID3D12PipelineState,
    pintar: ID3D12PipelineState,
    cores: ID3D12Resource,
    pub alvo: ID3D12Resource,
    descritores: ID3D12DescriptorHeap,
    /// O que guarda os carimbos, onde se leem, e quantos por segundo.
    relogio: Option<(ID3D12QueryHeap, ID3D12Resource, f64)>,
    vezes: [Vez; ADIANTE],
    pub telhas: [Option<(u64, ID3D12Resource)>; TELHAS],
}

impl Cena {
    pub fn nova(d: &ID3D12Device) -> windows::core::Result<Self> {
        // SAFETY: descrições nossas, num dispositivo vivo.
        unsafe {
            let recurso = |tipo, mut x: D3D12_RESOURCE_DESC, f, e| {
                x.Flags = f;
                let mut r: Option<ID3D12Resource> = None;
                d.CreateCommittedResource(&D3D12_HEAP_PROPERTIES { Type: tipo, ..Default::default() }, D3D12_HEAP_FLAG_NONE, &x, e, None, &mut r)?;
                r.ok_or_else(windows::core::Error::empty)
            };
            let buffer = |n| desc(D3D12_RESOURCE_DIMENSION_BUFFER, n, 1, 1, 1, DXGI_FORMAT_UNKNOWN);
            let fila: ID3D12CommandQueue = d.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())?;
            let relogio = || -> windows::core::Result<_> {
                let por_segundo = fila.GetTimestampFrequency()?;
                let mut h: Option<ID3D12QueryHeap> = None;
                d.CreateQueryHeap(&D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2 * ADIANTE as u32, NodeMask: 0 }, &mut h)?;
                let volta = recurso(D3D12_HEAP_TYPE_READBACK, buffer(16 * ADIANTE as u64), D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
                let h = h.filter(|_| por_segundo > 0).ok_or_else(windows::core::Error::empty)?;
                Ok((h, volta, por_segundo as f64))
            };
            let relogio = relogio().ok();
            let raiz: ID3D12RootSignature = d.CreateRootSignature(0, CS)?;
            let alvo = recurso(
                D3D12_HEAP_TYPE_DEFAULT,
                desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, LADO.into(), LADO, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM),
                D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
                D3D12_RESOURCE_STATE_COMMON,
            )?;
            let descritores: ID3D12DescriptorHeap =
                d.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 1, ..Default::default() })?;
            d.CreateRenderTargetView(&alvo, None, descritores.GetCPUDescriptorHandleForHeapStart());
            let vez = || windows::core::Result::Ok(Vez { aloc: d.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?, valor: 0, carimbos: None, telhas: Vec::new() });
            let vezes = [vez()?, vez()?];
            let lista: ID3D12GraphicsCommandList = d.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &vezes[0].aloc, None)?;
            lista.Close()?;
            Ok(Self {
                marco: Marco::novo(d, fila)?,
                lista,
                encher: d.CreateComputePipelineState(&desc_c(&raiz))?,
                pintar: d.CreateGraphicsPipelineState(&desc_g(&raiz))?,
                raiz,
                cores: recurso(D3D12_HEAP_TYPE_DEFAULT, buffer(4096 * 4), D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON)?,
                alvo,
                descritores,
                relogio,
                vezes,
                telhas: Default::default(),
            })
        }
    }

    pub fn vez(&self) -> usize {
        (self.marco.enviado % ADIANTE as u64) as usize
    }

    /// Espera a placa largar a próxima vez. Devolve o quadro que a usou e quanto
    /// ele levou na placa.
    pub fn esperar(&mut self) -> windows::core::Result<Option<(usize, f64)>> {
        let i = self.vez();
        self.marco.esperar(self.vezes[i].valor)?;
        self.vezes[i].telhas.clear();
        let (Some(q), Some((_, volta, por_segundo))) = (self.vezes[i].carimbos.take(), &self.relogio) else { return Ok(None) };
        let mut m = std::ptr::null_mut();
        // SAFETY: a placa já escreveu os dois carimbos desta vez.
        let [de, ate] = unsafe {
            volta.Map(0, None, Some(&mut m))?;
            let par = m.cast::<[u64; 2]>().add(i).read();
            volta.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
            par
        };
        Ok(ate.checked_sub(de).map(|n| (q, n as f64 * 1e6 / por_segundo)))
    }

    /// Grava e envia um quadro. A vez já tem de estar livre.
    pub fn desenhar(&mut self, quadro: Option<usize>, semente: u32) -> windows::core::Result<()> {
        self.desenhar_com(quadro, semente, |_, _| {})
    }

    /// O mesmo, com mais cópias no fim. O que elas usam vai para a lista ao lado,
    /// que segura até a placa acabar.
    pub fn desenhar_com(&mut self, quadro: Option<usize>, semente: u32, mais: impl FnOnce(&ID3D12GraphicsCommandList, &mut Vec<ID3D12Resource>)) -> windows::core::Result<()> {
        let i = self.vez();
        // SAFETY: a placa já largou esta vez; tudo o que a lista usa fica na cena
        // ou na vez até a cerca passar.
        unsafe {
            let l = &self.lista;
            self.vezes[i].aloc.Reset()?;
            l.Reset(&self.vezes[i].aloc, &self.encher)?;
            if let Some((h, ..)) = &self.relogio {
                l.EndQuery(h, D3D12_QUERY_TYPE_TIMESTAMP, 2 * i as u32);
            }
            let (comum, uav) = (D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
            let (rt, destino) = (D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_DEST);
            l.ResourceBarrier(&[vira(&self.cores, comum, uav), vira(&self.alvo, comum, rt)]);
            l.SetComputeRootSignature(&self.raiz);
            l.SetComputeRoot32BitConstant(0, semente, 0);
            l.SetComputeRootUnorderedAccessView(1, self.cores.GetGPUVirtualAddress());
            l.Dispatch(64, 1, 1);
            let rtv = self.descritores.GetCPUDescriptorHandleForHeapStart();
            l.SetPipelineState(&self.pintar);
            l.SetGraphicsRootSignature(&self.raiz);
            l.OMSetRenderTargets(1, Some(&rtv), false, None);
            l.ClearRenderTargetView(rtv, &[0.0, 0.0, 0.5, 1.0], None);
            l.RSSetViewports(&[D3D12_VIEWPORT { Width: LADO as f32, Height: LADO as f32, MaxDepth: 1.0, ..Default::default() }]);
            l.RSSetScissorRects(&[RECT { left: 0, top: 0, right: LADO as i32, bottom: LADO as i32 }]);
            l.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            for n in 0..DESENHOS {
                l.SetGraphicsRoot32BitConstant(0, semente.wrapping_add(n), 0);
                l.DrawInstanced(4, 1, 0, 0);
            }
            l.ResourceBarrier(&[vira(&self.cores, uav, comum), vira(&self.alvo, rt, destino)]);
            // As texturas chegam em COMMON e são promovidas sozinhas.
            for (n, (_, t)) in self.telhas.iter().enumerate().filter_map(|(n, t)| Some((n as u32, t.as_ref()?))) {
                l.CopyTextureRegion(&inteira(&self.alvo), n % 2 * TELHA, n / 2 * TELHA, 0, &inteira(t), None);
                self.vezes[i].telhas.push(t.clone());
            }
            l.ResourceBarrier(&[vira(&self.alvo, destino, comum)]);
            mais(l, &mut self.vezes[i].telhas);
            if let Some((h, volta, _)) = &self.relogio {
                l.EndQuery(h, D3D12_QUERY_TYPE_TIMESTAMP, 2 * i as u32 + 1);
                l.ResolveQueryData(h, D3D12_QUERY_TYPE_TIMESTAMP, 2 * i as u32, 2, volta, 16 * i as u64);
            }
            l.Close()?;
            let lista = l.cast()?;
            self.vezes[i].carimbos = quadro;
            self.vezes[i].valor = self.marco.enviado + 1;
            self.marco.enviar(lista)
        }
    }
}

impl Drop for Cena {
    fn drop(&mut self) {
        let vezes = self.vezes.each_mut().map(|v| (v.aloc.clone(), std::mem::take(&mut v.telhas)));
        let fixos = (self.raiz.clone(), self.encher.clone(), self.pintar.clone(), self.descritores.clone(), self.relogio.take());
        self.marco.soltar((vezes, fixos, self.lista.clone(), self.cores.clone(), self.alvo.clone()));
    }
}

pub fn inteira(r: &ID3D12Resource) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: emprestado: `r` vive mais que a chamada, e `ManuallyDrop` não solta.
        pResource: unsafe { std::mem::transmute_copy::<ID3D12Resource, ManuallyDrop<Option<ID3D12Resource>>>(r) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
    }
}

/// Uma textura de [`TELHA`] dentro de um buffer, a partir de `em`.
pub fn do_buffer(r: &ID3D12Resource, em: u64) -> D3D12_TEXTURE_COPY_LOCATION {
    let pe = D3D12_SUBRESOURCE_FOOTPRINT { Format: DXGI_FORMAT_R8G8B8A8_UNORM, Width: TELHA, Height: TELHA, Depth: 1, RowPitch: TELHA * 4 };
    D3D12_TEXTURE_COPY_LOCATION {
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT { Offset: em, Footprint: pe } },
        ..inteira(r)
    }
}

/// Os envios de uma corrida, com o que a fila ainda não aceitou.
struct Subida<'a> {
    envios: Envios,
    conteudos: &'a [Vec<u8>],
    fora: VecDeque<(u64, FrukiClass, Vec<u8>)>,
    pedido_em: HashMap<u64, Instant>,
    /// Do pedido à entrega, em microssegundos.
    entregas: Vec<f64>,
    recusados: usize,
    adiados: usize,
    bytes: u64,
    /// O último de cada um, para conferir no fim.
    adiantado: Option<(u64, ID3D12Resource)>,
    essencial: Option<(u64, ID3D12Resource)>,
}

impl Subida<'_> {
    /// Os dados são copiados aqui, fora do tempo de CPU de quem mede.
    fn preparar(&mut self, quadro: u64, classe: FrukiClass) {
        let c = chave(quadro, classe);
        let d = &self.conteudos[conteudo(c)];
        self.fora.push_back((c, classe, if classe == FrukiClass::Essential { d[..ESSENCIAL].to_vec() } else { d.clone() }));
        self.pedido_em.insert(c, Instant::now());
    }

    fn andar(&mut self, telhas: &mut [Option<(u64, ID3D12Resource)>; TELHAS]) -> R<(u64, usize)> {
        for _ in 0..self.fora.len() {
            let Some((c, classe, d)) = self.fora.pop_front() else { break };
            let feitio = match classe {
                FrukiClass::Visible => desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, TELHA.into(), TELHA, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM),
                _ => desc(D3D12_RESOURCE_DIMENSION_BUFFER, d.len() as u64, 1, 1, 1, DXGI_FORMAT_UNKNOWN),
            };
            match self.envios.pedir(c, classe, feitio, d) {
                Ok(()) => {}
                Err((ErroEnvio::Fila(FrukiQueueError::Full), d)) => {
                    self.recusados += 1;
                    self.fora.push_back((c, classe, d));
                }
                Err((x, _)) => return Err(Falha::Erro(format!("pedido {c}: {x:?}"))),
            }
        }
        let passo = self.envios.quadro()?;
        for x in passo.entregas {
            let r = x.recurso?;
            self.entregas.extend(self.pedido_em.remove(&x.chave).map(|t| us(t.elapsed())));
            let lugar = match x.chave % 4 {
                0 => &mut telhas[(x.chave / 4) as usize % TELHAS],
                1 => &mut self.adiantado,
                _ => &mut self.essencial,
            };
            if lugar.as_ref().is_none_or(|(c, _)| *c < x.chave) {
                *lugar = Some((x.chave, r));
            }
        }
        self.bytes += passo.enviados;
        self.adiados += passo.adiados;
        Ok((passo.enviados, passo.adiados))
    }

    fn acabar(&mut self, telhas: &mut [Option<(u64, ID3D12Resource)>; TELHAS]) -> R<()> {
        let comeco = Instant::now();
        while self.envios.pendentes() + self.fora.len() > 0 {
            if comeco.elapsed() > Duration::from_secs(10) {
                let (n, a) = (self.envios.pendentes() + self.fora.len(), self.adiados);
                return Err(Falha::NaoMede(format!("{n} envios não chegaram em 10 s depois do último quadro, com {a} adiados")));
            }
            self.andar(telhas)?;
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }
}

pub fn us(d: Duration) -> f64 {
    d.as_secs_f64() * 1e6
}

struct Corrida {
    com: bool,
    amostras: Vec<Amostra>,
    entregas: Vec<f64>,
    bytes: u64,
    adiados: usize,
    recusados: usize,
    /// Quantos recursos o controlador pôs na memória do PC.
    no_pc: u64,
    /// A imagem e os últimos buffers, já conferidos com o que foi pedido.
    saida: [Vec<u8>; 3],
}

fn correr(com: bool, conteudos: &[Vec<u8>]) -> R<Corrida> {
    let livro = com.then(|| Arc::new(Admissao::nova(256 << 20, 0)));
    let politica: Box<dyn Politica> = match &livro {
        Some(l) => Box::new(l.clone()),
        None => Box::new(Sem),
    };
    let d = envolver(placa::dispositivo()?, politica)?;
    let mut cena = Cena::nova(&d)?;
    let mut s = Subida {
        envios: Envios::novo(&d, 8 << 20, 2 << 20, 64)?,
        conteudos,
        fora: VecDeque::new(),
        pedido_em: HashMap::new(),
        entregas: Vec::new(),
        recusados: 0,
        adiados: 0,
        bytes: 0,
        adiantado: None,
        essencial: None,
    };
    // O primeiro quadro já copia todas: a carga é a mesma do começo ao fim.
    for q in 0..TELHAS as u64 {
        s.preparar(q, FrukiClass::Visible);
    }
    s.acabar(&mut cena.telhas)?;
    let total = AQUECER + MEDIR;
    let mut amostras = vec![Amostra::default(); total as usize];
    for n in 0..total {
        let comeco = Instant::now();
        if let Some((q, gpu)) = cena.esperar()? {
            amostras[q].gpu = Some(gpu);
        }
        let espera = us(comeco.elapsed());
        let q = n + TELHAS as u64;
        s.preparar(q, FrukiClass::Visible);
        if n % 2 == 0 {
            s.preparar(q, FrukiClass::Prefetch);
        }
        if n % 8 == 0 {
            s.preparar(q, FrukiClass::Essential);
        }
        let t = Instant::now();
        let (bytes, adiados) = s.andar(&mut cena.telhas)?;
        let envio = us(t.elapsed());
        let t = Instant::now();
        cena.desenhar(Some(n as usize), n as u32)?;
        let desenho = us(t.elapsed());
        let a = &mut amostras[n as usize];
        (a.espera, a.envio, a.desenho, a.bytes, a.adiados) = (espera, envio, desenho, bytes, adiados);
        a.quadro = us(comeco.elapsed());
    }
    for _ in 0..ADIANTE {
        if let Some((q, gpu)) = cena.esperar()? {
            amostras[q].gpu = Some(gpu);
        }
        // Anda para a outra vez, já sem medir.
        cena.desenhar(None, 0)?;
    }
    s.acabar(&mut cena.telhas)?;
    // A imagem final, com as últimas texturas todas no lugar.
    cena.esperar()?;
    cena.desenhar(None, 77)?;
    let fim = cena.marco.enviado;
    cena.marco.esperar(fim)?;

    let imagem = ler(&d, &cena.alvo)?;
    for (n, t) in cena.telhas.iter().enumerate() {
        let (c, _) = t.as_ref().ok_or_else(|| "faltou uma textura".to_owned())?;
        let ultimo = (0..TELHAS as u64).map(|i| total + i).find(|q| *q as usize % TELHAS == n);
        certo(Some(*c / 4) == ultimo, "uma textura velha ficou no lugar da última")?;
        let (x, y) = (n % 2 * TELHA as usize, n / 2 * TELHA as usize);
        let bate = conteudos[conteudo(*c)].chunks(TELHA as usize * 4).enumerate().all(|(i, l)| {
            let em = ((y + i) * LADO as usize + x) * 4;
            imagem[em..em + l.len()] == *l
        });
        certo(bate, "a imagem não mostra os bytes pedidos")?;
    }
    let buffer = |x: Option<(u64, ID3D12Resource)>| -> R<Vec<u8>> {
        let (c, r) = x.ok_or_else(|| "faltou um buffer".to_owned())?;
        let v = ler(&d, &r)?;
        certo(v[..] == conteudos[conteudo(c)][..v.len()], "um buffer chegou diferente")?;
        Ok(v)
    };
    let saida = [imagem, buffer(s.adiantado.take())?, buffer(s.essencial.take())?];
    let (entregas, bytes, adiados, recusados) = (std::mem::take(&mut s.entregas), s.bytes, s.adiados, s.recusados);
    drop((s, cena, d));
    certo(vivos() == 0 && livro.as_ref().is_none_or(|l| l.vivos() == 0), "sobrou recurso vivo")?;
    let no_pc = livro.map_or(0, |l| l.retrato().confirmados_pc);
    Ok(Corrida { com, amostras, entregas, bytes, adiados, recusados, no_pc, saida })
}

/// O valor abaixo do qual ficam `p` por cento.
pub fn pct(v: &[f64], p: usize) -> f64 {
    let mut v = v.to_vec();
    v.sort_unstable_by(f64::total_cmp);
    v.get((v.len() * p).div_ceil(100).saturating_sub(1)).copied().unwrap_or(f64::NAN)
}

/// Quanto o segundo lado difere do primeiro, e quanto corridas do mesmo lado já
/// diferem entre si, os dois em por cento.
pub fn comparar(sem: &[f64], com: &[f64]) -> (f64, f64) {
    let (a, b) = (pct(sem, 50), pct(com, 50));
    let faixa = |v: &[f64], m: f64| (pct(v, 100) - pct(v, 0)) / m * 100.0;
    ((b - a) / a * 100.0, faixa(sem, a).max(faixa(com, b)))
}

pub fn passa(dif: f64, ruido: f64) -> bool {
    dif.abs() > ruido.max(PISO)
}

fn lado(com: bool) -> &'static str {
    if com { "com" } else { "sem" }
}

/// Os números de uma corrida que se comparam, com o nome.
fn resumo(c: &Corrida) -> Vec<(&'static str, f64)> {
    let m = &c.amostras[AQUECER as usize..];
    let de = |f: &dyn Fn(&Amostra) -> f64| m.iter().map(f).collect::<Vec<_>>();
    let quadro = de(&|a| a.quadro);
    let gpu: Vec<_> = m.iter().filter_map(|a| a.gpu).collect();
    let mut v = vec![
        ("FPS nativo", quadro.len() as f64 * 1e6 / quadro.iter().sum::<f64>()),
        ("quadro p50 (us)", pct(&quadro, 50)),
        ("quadro p95 (us)", pct(&quadro, 95)),
        ("quadro p99 (us)", pct(&quadro, 99)),
        ("CPU envio p50 (us)", pct(&de(&|a| a.envio), 50)),
        ("CPU desenho p50 (us)", pct(&de(&|a| a.desenho), 50)),
        ("CPU parada p50 (us)", pct(&de(&|a| a.espera), 50)),
    ];
    if gpu.len() == m.len() {
        v.extend([("GPU p50 (us)", pct(&gpu, 50)), ("GPU p95 (us)", pct(&gpu, 95)), ("GPU p99 (us)", pct(&gpu, 99))]);
    }
    v.push(("pedido à entrega p50 (us)", pct(&c.entregas, 50)));
    v
}

/// Criar os dois pipelines num dispositivo novo, sem o nosso arquivo e com ele.
fn cache(pasta: &Path) -> R<()> {
    let Some(chave) = placa::escolhida().and_then(Chave::da_placa) else {
        println!("cache: não medido, a placa não diz a versão do driver");
        return Ok(());
    };
    let arquivo = chave.arquivo(pasta);
    let vez = |quer: Origem, contas: (u32, u32)| -> R<Option<f64>> {
        let d: ID3D12Device1 = envolver(placa::dispositivo()?, Box::new(Sem))?.cast()?;
        // SAFETY: bytes nossos.
        let raiz: ID3D12RootSignature = unsafe { d.CreateRootSignature(0, CS) }?;
        let t = Instant::now();
        let mut c = Cache::abrir(&d, chave.clone(), pasta);
        c.computacao(&d, "encher", CS, &desc_c(&raiz))?;
        c.grafico(&d, "pintar", CS, &desc_g(&raiz))?;
        let t = us(t.elapsed());
        if matches!(c.origem, Origem::Sem(_)) {
            return Ok(None);
        }
        certo(c.origem == quer && (c.lidos, c.novos) == contas, &format!("cache: {:?}, {} lidos e {} criados", c.origem, c.lidos, c.novos))?;
        c.guardar()?;
        Ok(Some(t))
    };
    let (mut frio, mut quente) = (Vec::new(), Vec::new());
    for _ in 0..VEZES_CACHE {
        if arquivo.exists() {
            std::fs::remove_file(&arquivo).map_err(|e| e.to_string())?;
        }
        let Some(t) = vez(Origem::Novo, (0, 2))? else {
            println!("cache: não medido, o driver não oferece biblioteca de pipelines");
            return Ok(());
        };
        frio.push(t);
        quente.extend(vez(Origem::Lido, (2, 0))?);
    }
    println!("cache de pipelines, 2 pipelines, {VEZES_CACHE} vezes, mediana (menor a maior):");
    for (o, v) in [("frio, sem o nosso arquivo", &frio), ("quente, lido do nosso arquivo", &quente)] {
        println!("  {o}: {:.0} us ({:.0} a {:.0})", pct(v, 50), pct(v, 0), pct(v, 100));
    }
    println!("  o cache do próprio driver não se apaga daqui: o frio pode não ser o primeiro da vida desta placa");
    Ok(())
}

/// Diz a placa e a folga, e recusa medir sem ela.
pub fn com_folga() -> R<()> {
    let d = envolver(placa::dispositivo()?, Box::new(Sem))?;
    let (conta, luid) = medir(&d).ok_or_else(|| "a placa não se deixa consultar".to_owned())?;
    drop(d);
    println!("LUID: {:08x}:{:08x}; UMA: {}", luid.HighPart, luid.LowPart, if conta.unificada { "sim" } else { "não" });
    let livre = conta.orcamento.saturating_sub(conta.usado);
    println!("antes: {} MB livres no orçamento da placa, RAM livre {} MB", livre >> 20, conta.pc.map_or(0, |p| p.physical_free >> 20));
    if conta.pc.is_some_and(|p| p.physical_free < RAM_LIVRE) || conta.orcamento > 0 && livre < PLACA_LIVRE {
        return Err(Falha::NaoMede("pouca memória livre; fechar programas e repetir".to_owned()));
    }
    Ok(())
}

fn tudo(pasta: &Path) -> R<()> {
    std::fs::create_dir_all(pasta).map_err(|e| e.to_string())?;
    com_folga()?;
    cache(pasta)?;

    println!(
        "carga: imagem {LADO}x{LADO}, {DESENHOS} desenhos, {TELHAS} cópias de {} KB e uma computação por quadro; sobem 256 KB por quadro, mais 256 KB a cada 2 e 64 KB a cada 8",
        BYTES >> 10
    );
    println!("{} corridas de {AQUECER} quadros de aquecimento e {MEDIR} medidos, até {ADIANTE} na fila; uma antes, jogada fora", ORDEM.len());
    let conteudos: Vec<_> = (0..CONTEUDOS).map(|c| dados(c, BYTES)).collect();
    correr(false, &conteudos)?;
    let mut corridas = Vec::new();
    for com in ORDEM {
        corridas.push(correr(com, &conteudos)?);
    }

    let mut csv = "corrida,controlador,quadro,medido,quadro_us,espera_us,envio_us,desenho_us,gpu_us,bytes,adiados\n".to_owned();
    for (i, c) in corridas.iter().enumerate() {
        for (n, a) in c.amostras.iter().enumerate() {
            let gpu = a.gpu.map_or(String::new(), |g| format!("{g:.1}"));
            let (l, m) = (lado(c.com), u8::from(n as u64 >= AQUECER));
            let _ = writeln!(csv, "{i},{l},{n},{m},{:.1},{:.1},{:.1},{:.1},{gpu},{},{}", a.quadro, a.espera, a.envio, a.desenho, a.bytes, a.adiados);
        }
    }
    std::fs::write(pasta.join("quadros.csv"), csv).map_err(|e| e.to_string())?;

    let p = &corridas[0];
    certo(corridas.iter().all(|c| c.saida == p.saida), "a imagem ou os buffers mudam de uma corrida para outra")?;
    println!("imagem e buffers finais: idênticos nas {} corridas, e iguais ao que foi pedido", corridas.len());
    for l in [false, true] {
        let deste = || corridas.iter().filter(move |c| c.com == l);
        let soma = |f: fn(&Corrida) -> usize| deste().map(f).sum::<usize>();
        println!(
            "{} controlador: {} KB por corrida, {} adiados, {} recusados com a fila cheia, {} no PC",
            lado(l),
            deste().map(|c| c.bytes).max().unwrap_or(0) >> 10,
            soma(|c| c.adiados),
            soma(|c| c.recusados),
            deste().map(|c| c.no_pc).sum::<u64>()
        );
    }
    println!("retidas: {}", retidas());
    if corridas.iter().any(|c| c.bytes != p.bytes) {
        return Err(Falha::NaoMede("os bytes enviados não são os mesmos nos dois lados".to_owned()));
    }
    let resumos: Vec<_> = corridas.iter().map(|c| (c.com, resumo(c))).collect();
    if resumos.iter().any(|(_, r)| r.len() != resumos[0].1.len()) {
        return Err(Falha::NaoMede("faltaram carimbos da placa em parte das corridas".to_owned()));
    }
    if !resumos[0].1.iter().any(|(n, _)| n.starts_with("GPU")) {
        println!("GPU: não medido, esta fila não dá carimbos de tempo");
    }
    println!("{:26} {:>10} {:>10} {:>9} {:>8}", "mediana das corridas", "sem", "com", "diferença", "ruído");
    for i in 0..resumos[0].1.len() {
        let de = |l| resumos.iter().filter(|(c, _)| *c == l).map(|(_, r)| r[i].1).collect::<Vec<_>>();
        let (sem, com) = (de(false), de(true));
        let (dif, ruido) = comparar(&sem, &com);
        let diz = if passa(dif, ruido) { "acima do ruído" } else { "não se distingue" };
        println!("{:26} {:>10.1} {:>10.1} {dif:>+8.1}% {ruido:>7.1}%  {diz}", resumos[0].1[i].0, pct(&sem, 50), pct(&com, 50));
    }
    println!("cena sintética: isto não diz nada de jogo, e por software só diz que o instrumento funciona");
    Ok(())
}

pub fn rodar(pasta: &Path) -> ExitCode {
    conferir::limite(Duration::from_secs(300));
    sair(tudo(pasta), "medir")
}

pub fn sair(r: R<()>, quem: &str) -> ExitCode {
    match r {
        Ok(()) => conferir::sair(Ok(())),
        Err(Falha::Erro(e)) => conferir::sair(Err(format!("{quem}: {e}"))),
        Err(Falha::NaoMede(e)) => {
            println!("NÃO MEDIDO: {e}");
            ExitCode::from(3)
        }
    }
}

#[cfg(test)]
mod provas {
    use super::*;

    #[test]
    fn a_diferenca_sai_ao_lado_do_ruido() {
        assert_eq!([0, 1, 50, 95, 100].map(|p| pct(&(1..=100).rev().map(f64::from).collect::<Vec<_>>(), p)), [1.0, 1.0, 50.0, 95.0, 100.0]);
        assert!(pct(&[], 50).is_nan());
        // O dobro do tempo, com corridas do mesmo lado a 10% umas das outras.
        assert_eq!(comparar(&[95.0, 100.0, 100.0, 105.0], &[200.0, 200.0, 200.0, 200.0]), (100.0, 10.0));
        // Iguais, e o ruído é o do lado que mais balança.
        assert_eq!(comparar(&[100.0; 4], &[80.0, 100.0, 100.0, 100.0]), (0.0, 20.0));
        assert!(passa(-10.1, 10.0) && !passa(10.0, 10.0) && !passa(4.0, 1.0) && !passa(f64::NAN, 1.0));
        assert_eq!(ORDEM.iter().filter(|c| **c).count() * 2, ORDEM.len());
        assert_eq!((0..8).filter(|i| ORDEM[*i]).sum::<usize>() * 2, 28, "um lado corre mais tarde que o outro");
    }
}

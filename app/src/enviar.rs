//! Pede recursos de todo jeito aos envios da Fruki, lê de volta o que chegou à
//! placa e compara byte a byte.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use fruki_contrato::{Admissao, Conta, Epocas, FrukiClass, FrukiHostState, Onde, Pedido, Politica};
use fruki_core::fruki_stream::FrukiQueueError;
use fruki_d3d12::{Envios, ErroEnvio, envolver, executar, vivos};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::placa;

const POR_VEZ: u64 = 1 << 20;
/// Pouco mais que uma vez: obriga a dar a volta e a esperar a placa.
const BUFFER: u64 = POR_VEZ * 5 / 2;
/// Quantas vezes um adiantado ouve "agora não" antes de passar.
const RECUSAS: u32 = 5;

/// O livro de verdade, com a memória do PC como o teste quer e algumas recusas.
struct Recusa {
    livro: Admissao,
    estado: Mutex<FrukiHostState>,
    faltam: AtomicU32,
    ouvidas: AtomicU32,
    /// O orçamento da placa que a admissão ouve no lugar do real.
    orcamento: Mutex<Option<u64>>,
}

impl Recusa {
    fn nova(estado: FrukiHostState, faltam: u32) -> Arc<Self> {
        Arc::new(Self { livro: Admissao::nova(0, 0), estado: Mutex::new(estado), faltam: AtomicU32::new(faltam), ouvidas: AtomicU32::new(0), orcamento: Mutex::new(None) })
    }
}

impl Politica for Recusa {
    fn colocar(&self, p: &Pedido, medir: &dyn Fn() -> Conta) -> Option<Onde> {
        if p.classe == FrukiClass::Prefetch && self.faltam.fetch_update(Relaxed, Relaxed, |n| n.checked_sub(1)).is_ok() {
            self.ouvidas.fetch_add(1, Relaxed);
            return None;
        }
        let ouve = *self.orcamento.lock().unwrap_or_else(PoisonError::into_inner);
        self.livro.colocar(p, &|| ouve.map_or_else(medir, |orcamento| Conta { orcamento, usado: 0, ..medir() }))
    }
    fn pc(&self, _: &dyn Fn() -> Conta) -> FrukiHostState {
        *self.estado.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn criado(&self, p: &Pedido, onde: Onde) {
        self.livro.criado(p, onde);
    }
    fn desfeito(&self, id: u64) {
        self.livro.desfeito(id);
    }
    fn liberado(&self, id: u64) {
        self.livro.liberado(id);
    }
    fn enviado(&self, a: &Epocas, b: &Epocas) {
        self.livro.enviado(a, b);
    }
}

pub fn desc(tipo: D3D12_RESOURCE_DIMENSION, l: u64, a: u32, p: u16, mips: u16, f: DXGI_FORMAT) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: tipo,
        Width: l,
        Height: a,
        DepthOrArraySize: p,
        MipLevels: mips,
        Format: f,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: if tipo == D3D12_RESOURCE_DIMENSION_BUFFER { D3D12_TEXTURE_LAYOUT_ROW_MAJOR } else { D3D12_TEXTURE_LAYOUT_UNKNOWN },
        ..Default::default()
    }
}

/// Quantos bytes sem folga a descrição pede, contados à mão: outra conta que
/// não a do código em prova.
fn bytes(d: &D3D12_RESOURCE_DESC) -> usize {
    if d.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER {
        return d.Width as usize;
    }
    // Lado do bloco e bytes por bloco.
    let (lado, cada) = match d.Format {
        DXGI_FORMAT_BC1_UNORM => (4, 8),
        DXGI_FORMAT_BC7_UNORM => (4, 16),
        DXGI_FORMAT_R8_UNORM => (1, 1),
        _ => (1, 4),
    };
    let volume = d.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D;
    let uma: usize = (0..d.MipLevels)
        .map(|m| {
            let menor = |v: usize| (v >> m).max(1);
            let fundo = if volume { menor(d.DepthOrArraySize.into()) } else { 1 };
            menor(d.Width as usize).div_ceil(lado) * menor(d.Height as usize).div_ceil(lado) * cada * fundo
        })
        .sum();
    uma * if volume { 1 } else { usize::from(d.DepthOrArraySize) }
}

/// Bytes que parecem sorteados, diferentes para cada chave.
pub fn dados(chave: u64, n: usize) -> Vec<u8> {
    let mut x = chave.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 32) as u8
        })
        .collect()
}

/// Lê um recurso inteiro da placa, linhas sem folga.
pub fn ler(disp: &ID3D12Device, r: &ID3D12Resource) -> windows::core::Result<Vec<u8>> {
    use std::mem::ManuallyDrop;
    // SAFETY: tudo criado aqui e solto no fim, com a placa já parada.
    unsafe {
        let d = r.GetDesc();
        let plano = d.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER;
        let fatias = if d.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D { 1 } else { u32::from(d.DepthOrArraySize) };
        let n = if plano { 1 } else { fatias * u32::from(d.MipLevels) };
        let mut onde = vec![D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); n as usize];
        let (mut linhas, mut linha, mut total) = (vec![0u32; n as usize], vec![0u64; n as usize], 0);
        disp.GetCopyableFootprints(&d, 0, n, 0, Some(onde.as_mut_ptr()), Some(linhas.as_mut_ptr()), Some(linha.as_mut_ptr()), Some(&mut total));
        let volta = {
            let p = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
            let d = desc(D3D12_RESOURCE_DIMENSION_BUFFER, total, 1, 1, 1, DXGI_FORMAT_UNKNOWN);
            let mut v: Option<ID3D12Resource> = None;
            disp.CreateCommittedResource(&p, D3D12_HEAP_FLAG_NONE, &d, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut v)?;
            v.expect("criado com sucesso")
        };
        let q = D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() };
        let fila: ID3D12CommandQueue = disp.CreateCommandQueue(&q)?;
        let aloc: ID3D12CommandAllocator = disp.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
        let lista: ID3D12GraphicsCommandList = disp.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &aloc, None)?;
        if plano {
            lista.CopyBufferRegion(&volta, 0, r, 0, total);
        }
        for i in (0..n).filter(|_| !plano) {
            let mut para = D3D12_TEXTURE_COPY_LOCATION {
                pResource: ManuallyDrop::new(Some(volta.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: onde[i as usize] },
            };
            let mut de = D3D12_TEXTURE_COPY_LOCATION {
                pResource: ManuallyDrop::new(Some(r.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: i },
            };
            lista.CopyTextureRegion(&para, 0, 0, 0, &de, None);
            ManuallyDrop::drop(&mut para.pResource);
            ManuallyDrop::drop(&mut de.pResource);
        }
        lista.Close()?;
        let (volta, ..) = executar(disp, &fila, &lista, (volta, r.clone(), aloc))?;
        let mut m = std::ptr::null_mut();
        volta.Map(0, None, Some(&mut m))?;
        let todos = std::slice::from_raw_parts(m.cast::<u8>(), total as usize);
        if plano {
            return Ok(todos.to_vec());
        }
        let mut saida = Vec::new();
        for ((o, linhas), linha) in onde.iter().zip(linhas).zip(linha) {
            for y in 0..(linhas * o.Footprint.Depth) as usize {
                let em = o.Offset as usize + y * o.Footprint.RowPitch as usize;
                saida.extend_from_slice(&todos[em..em + linha as usize]);
            }
        }
        Ok(saida)
    }
}

fn certo(c: bool, o: &str) -> Result<(), String> {
    if c { Ok(()) } else { Err(format!("envios: {o}")) }
}

fn pedidos() -> Vec<(FrukiClass, D3D12_RESOURCE_DESC)> {
    use FrukiClass::*;
    let b = |n| desc(D3D12_RESOURCE_DIMENSION_BUFFER, n, 1, 1, 1, DXGI_FORMAT_UNKNOWN);
    let t = |l, a, p, m, f| desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, l, a, p, m, f);
    let mut v = vec![
        // Os adiantados entram primeiro, e têm de sair por último.
        (Prefetch, t(256, 256, 1, 9, DXGI_FORMAT_R8G8B8A8_UNORM)),
        (Prefetch, b(700_001)),
        (Prefetch, t(512, 512, 1, 8, DXGI_FORMAT_BC1_UNORM)),
        (Prefetch, desc(D3D12_RESOURCE_DIMENSION_TEXTURE3D, 33, 17, 9, 3, DXGI_FORMAT_R8G8B8A8_UNORM)),
        (Essential, b(1)),
        (Essential, t(300, 20, 6, 1, DXGI_FORMAT_R8_UNORM)),
        (Visible, t(512, 256, 1, 1, DXGI_FORMAT_BC7_UNORM)),
        (Visible, desc(D3D12_RESOURCE_DIMENSION_TEXTURE1D, 777, 1, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM)),
        // Do tamanho exato de uma vez inteira.
        (Visible, b(POR_VEZ)),
    ];
    v.extend((0..24).map(|i| (Visible, b(90_000 + 13_337 * i))));
    v
}

pub fn conferir() -> Result<(), String> {
    let erro = |e: windows::core::Error| format!("envios: {e}");
    let livro = Recusa::nova(FrukiHostState::Healthy, RECUSAS);
    let disp = envolver(placa::dispositivo()?, Box::new(livro.clone())).map_err(erro)?;
    let mut e = Envios::novo(&disp, BUFFER, POR_VEZ, 64).map_err(erro)?;

    let todos = pedidos();
    for (i, (classe, d)) in todos.iter().enumerate() {
        e.pedir(i as u64, *classe, *d, dados(i as u64, bytes(d))).map_err(|(x, _)| format!("envios: pedido {i}: {x:?}"))?;
    }
    // O que não pode entrar.
    let b = |n| desc(D3D12_RESOURCE_DIMENSION_BUFFER, n, 1, 1, 1, DXGI_FORMAT_UNKNOWN);
    let grande = (POR_VEZ + 1) as usize;
    certo(matches!(e.pedir(0, FrukiClass::Visible, b(4), vec![0; 4]), Err((ErroEnvio::Fila(FrukiQueueError::Duplicate), _))), "aceitou chave repetida")?;
    certo(matches!(e.pedir(900, FrukiClass::Visible, b(4), vec![0; 3]), Err((ErroEnvio::Tamanho { veio: 3, pede: 4 }, _))), "aceitou dados curtos")?;
    certo(matches!(e.pedir(901, FrukiClass::Visible, b(grande as u64), vec![0; grande]), Err((ErroEnvio::Fila(FrukiQueueError::ExceedsMaximumTransfer), _))), "aceitou maior que o limite")?;
    let alvo = D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, ..todos[0].1 };
    certo(matches!(e.pedir(902, FrukiClass::Visible, alvo, vec![]), Err((ErroEnvio::Descricao, _))), "aceitou um alvo")?;
    // E um que só o D3D12 recusa, na hora de criar: não pode parar os outros.
    let torto = D3D12_RESOURCE_DESC { Alignment: 12_345, ..b(64) };
    e.pedir(903, FrukiClass::Visible, torto, vec![7; 64]).map_err(|(x, _)| format!("envios: {x:?}"))?;

    let comeco = Instant::now();
    let (mut prontos, mut ordem) = (HashMap::new(), Vec::new());
    let (mut vezes, mut maior, mut adiados, mut recusado) = (0, 0, 0, false);
    // Com a placa presa, enche o que o buffer dá e para: nada pode ser escrito
    // por cima do que ela ainda não leu, nem entregue antes de copiado.
    // SAFETY: cerca e fila deste dispositivo.
    let porta: ID3D12Fence = unsafe { disp.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.map_err(erro)?;
    // SAFETY: idem.
    unsafe { e.fila().Wait(&porta, 1) }.map_err(erro)?;
    let mut presos = 0;
    for _ in 0..12 {
        let passo = e.quadro().map_err(erro)?;
        presos += passo.enviados;
        adiados += passo.adiados;
        vezes += u32::from(passo.enviados > 0);
        maior = maior.max(passo.enviados);
        for x in passo.entregas {
            certo(x.recurso.is_err() && x.chave == 903, "entregou antes de a placa copiar")?;
            recusado = true;
        }
    }
    // SAFETY: idem; a CPU abre a porta.
    unsafe { porta.Signal(1) }.map_err(erro)?;
    certo(presos > POR_VEZ && presos <= BUFFER, &format!("{presos} bytes a caminho num buffer de {BUFFER}"))?;
    while e.pendentes() > 0 {
        certo(comeco.elapsed() < Duration::from_secs(20), "não terminou em 20 s")?;
        let passo = e.quadro().map_err(erro)?;
        vezes += u32::from(passo.enviados > 0);
        maior = maior.max(passo.enviados);
        adiados += passo.adiados;
        for x in passo.entregas {
            match x.recurso {
                Ok(r) => {
                    ordem.push(x.chave);
                    certo(prontos.insert(x.chave, r).is_none(), "entregou duas vezes")?;
                }
                Err(_) => {
                    certo(x.chave == 903, "recusou um pedido bom")?;
                    recusado = true;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let classe = |c: &u64| todos[*c as usize].0;
    let lugar = |c| ordem.iter().position(|o| classe(o) == c);
    certo(recusado, "o pedido torto sumiu")?;
    certo(ordem.iter().collect::<HashSet<_>>().len() == todos.len(), "faltou entregar")?;
    certo(maior <= POR_VEZ && vezes > 3, "passou do limite de uma vez")?;
    certo(livro.ouvidas.load(Relaxed) == RECUSAS && adiados as u32 >= RECUSAS, "o adiado não voltou para a fila")?;
    certo(lugar(FrukiClass::Essential) == Some(0) && lugar(FrukiClass::Prefetch) > lugar(FrukiClass::Visible), "fora da ordem das classes")?;
    for (i, (_, d)) in todos.iter().enumerate() {
        let veio = ler(&disp, &prontos[&(i as u64)]).map_err(erro)?;
        certo(veio == dados(i as u64, bytes(d)), &format!("o recurso {i} chegou diferente"))?;
    }
    // A chave volta a valer depois de entregue; e soltar tudo com uma cópia no meio.
    e.pedir(0, FrukiClass::Essential, b(1000), dados(0, 1000)).map_err(|(x, _)| format!("envios: {x:?}"))?;
    e.quadro().map_err(erro)?;
    drop((e, prontos, porta, disp));
    certo(vivos() == 0 && livro.livro.vivos() == 0, "sobrou recurso vivo")?;
    println!("envios: {} recursos idênticos em {vezes} lotes de até {} KB, {adiados} adiados, 1 recusado, 0 vivos", todos.len(), maior >> 10);
    sob_pressao()
}

/// Com a memória do PC apertada, os adiantados lotam a fila e param. O que se vê
/// ainda tem de entrar e chegar, e nada recusado ou adiado pode se perder.
fn sob_pressao() -> Result<(), String> {
    use FrukiClass::{Essential, Prefetch, Visible};
    const VAGAS: usize = 8;
    let erro = |e: windows::core::Error| format!("envios sob pressão: {e}");
    let feitio = |c: u64| desc(D3D12_RESOURCE_DIMENSION_BUFFER, 50_000 + 777 * c, 1, 1, 1, DXGI_FORMAT_UNKNOWN);
    for estado in [FrukiHostState::Constrained, FrukiHostState::Recovering, FrukiHostState::Unknown] {
        let livro = Recusa::nova(estado, 0);
        let disp = envolver(placa::dispositivo()?, Box::new(livro.clone())).map_err(erro)?;
        let mut e = Envios::novo(&disp, BUFFER, POR_VEZ, VAGAS).map_err(erro)?;
        let (mut prontos, mut ordem, mut fora) = (HashMap::new(), Vec::new(), VecDeque::new());
        // Dez adiantados e, com a fila já lotada deles, os urgentes.
        let todos: Vec<_> = (0..10).map(|c| (c, Prefetch)).chain([(10, Visible), (11, Visible), (12, Essential)]).collect();
        for &(c, classe) in &todos {
            match e.pedir(c, classe, feitio(c), dados(c, feitio(c).Width as usize)) {
                Ok(()) => {}
                Err((ErroEnvio::Fila(FrukiQueueError::Full), d)) => fora.push_back((c, classe, d)),
                Err((x, _)) => return Err(format!("envios sob pressão: pedido {c}: {x:?}")),
            }
        }
        let recusados: Vec<_> = fora.iter().map(|x| x.0).collect();
        certo(recusados == [6, 7, 8, 9, 11], &format!("com {estado:?} a fila recusou {recusados:?}"))?;
        let mut andar = |e: &mut Envios, fora: &mut VecDeque<(u64, FrukiClass, Vec<u8>)>, ate: usize| -> Result<usize, String> {
            let (comeco, mut adiados) = (Instant::now(), 0);
            while prontos.len() < ate {
                certo(comeco.elapsed() < Duration::from_secs(20), "sob pressão: não terminou em 20 s")?;
                let passo = e.quadro().map_err(erro)?;
                adiados += passo.adiados;
                for x in passo.entregas {
                    ordem.push(x.chave);
                    certo(prontos.insert(x.chave, x.recurso.map_err(erro)?).is_none(), "sob pressão: entregou duas vezes")?;
                }
                for _ in 0..fora.len() {
                    let Some((c, classe, d)) = fora.pop_front() else { break };
                    match e.pedir(c, classe, feitio(c), d) {
                        Ok(()) => {}
                        Err((ErroEnvio::Fila(FrukiQueueError::Full), d)) => fora.push_back((c, classe, d)),
                        Err((x, _)) => return Err(format!("envios sob pressão: de novo {c}: {x:?}")),
                    }
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            Ok(adiados)
        };
        andar(&mut e, &mut fora, 3)?;
        for _ in 0..20 {
            let p = e.quadro().map_err(erro)?;
            certo(p.enviados == 0 && p.entregas.is_empty(), "sob pressão: um adiantado andou")?;
        }
        certo(e.pendentes() == VAGAS - 2 && fora.len() == 4, "sob pressão: os adiantados saíram do lugar")?;
        // A pressão passa, e a política ainda diz "agora não" algumas vezes.
        livro.faltam.store(RECUSAS, Relaxed);
        *livro.estado.lock().unwrap_or_else(PoisonError::into_inner) = FrukiHostState::Healthy;
        let adiados = andar(&mut e, &mut fora, todos.len())?;
        certo(adiados as u32 >= RECUSAS && livro.ouvidas.load(Relaxed) == RECUSAS, "sob pressão: o adiado não voltou")?;
        certo(ordem[..3] == [12, 10, 11] && ordem.len() == todos.len() && fora.is_empty() && e.pendentes() == 0, "sob pressão: ordem ou conta errada")?;
        for &(c, _) in &todos {
            certo(ler(&disp, &prontos[&c]).map_err(erro)? == dados(c, feitio(c).Width as usize), &format!("sob pressão: o recurso {c} chegou diferente"))?;
        }
        drop((e, prontos, disp));
        certo(vivos() == 0 && livro.livro.vivos() == 0, "sob pressão: sobrou recurso vivo")?;
    }
    println!("envios sob pressão: urgentes entram com a fila lotada, 5 recusados e {RECUSAS} adiados voltam, 13 de 13 idênticos, 3 estados da RAM");
    sem_medida()
}

/// O orçamento da placa some no meio: o adiantado espera ele voltar, o visível
/// espera um pouco e vai sem crédito, e o essencial não espera.
fn sem_medida() -> Result<(), String> {
    use FrukiClass::{Essential, Prefetch, Visible};
    let erro = |e: windows::core::Error| format!("envios sem medida: {e}");
    let feitio = desc(D3D12_RESOURCE_DIMENSION_BUFFER, 50_000, 1, 1, 1, DXGI_FORMAT_UNKNOWN);
    let livro = Recusa::nova(FrukiHostState::Healthy, 0);
    let ouvir = |n| *livro.orcamento.lock().unwrap_or_else(PoisonError::into_inner) = Some(n);
    let disp = envolver(placa::dispositivo()?, Box::new(livro.clone())).map_err(erro)?;
    let mut e = Envios::novo(&disp, BUFFER, POR_VEZ, 8).map_err(erro)?;
    let mut prontos = HashMap::new();
    let mut ate = |e: &mut Envios, chave: u64| -> Result<Vec<u64>, String> {
        let comeco = Instant::now();
        while !prontos.contains_key(&chave) {
            certo(comeco.elapsed() < Duration::from_secs(20), "sem medida: não terminou em 20 s")?;
            for x in e.quadro().map_err(erro)?.entregas {
                prontos.insert(x.chave, x.recurso.map_err(erro)?);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(prontos.keys().copied().collect())
    };
    let pedir = |e: &mut Envios, c, classe| e.pedir(c, classe, feitio, dados(c, 50_000)).map_err(|(x, _)| format!("envios sem medida: pedido {c}: {x:?}"));
    ouvir(1 << 40);
    pedir(&mut e, 0, Visible)?;
    ate(&mut e, 0)?;
    certo(livro.livro.vivos() == 1, "sem medida: o livro não anotou o primeiro")?;
    // A última medida boa envelhece, e a próxima já vem sem orçamento.
    std::thread::sleep(Duration::from_millis(300));
    ouvir(0);
    for (c, classe) in [(1, Prefetch), (2, Visible), (3, Essential)] {
        pedir(&mut e, c, classe)?;
    }
    let perda = Instant::now();
    certo(!ate(&mut e, 3)?.contains(&2), "sem medida: o visível não esperou")?;
    let vieram = ate(&mut e, 2)?;
    let esperou = perda.elapsed();
    certo(esperou >= Duration::from_millis(250), &format!("sem medida: o visível esperou só {} ms", esperou.as_millis()))?;
    certo(!vieram.contains(&1) && livro.livro.vivos() == 1, "sem medida: o adiantado andou, ou alguém ganhou crédito")?;
    ouvir(1 << 40);
    ate(&mut e, 1)?;
    certo(livro.livro.vivos() == 2, "sem medida: o adiantado voltou sem crédito")?;
    for (c, r) in &prontos {
        certo(ler(&disp, r).map_err(erro)? == dados(*c, 50_000), &format!("sem medida: o recurso {c} chegou diferente"))?;
    }
    drop((e, prontos, disp));
    certo(vivos() == 0 && livro.livro.vivos() == 0, "sem medida: sobrou recurso vivo")?;
    println!("envios sem medida da placa: essencial na hora, visível depois de {} ms e sem crédito, adiantado só com a medida de volta, 4 de 4 idênticos", esperou.as_millis());
    Ok(())
}

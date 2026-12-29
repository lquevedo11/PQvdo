//! Streaming de uma cena nossa com um teto de memória pequeno e inventado.
//!
//! O teto só existe na conta que a política ouve: nem a placa nem o Windows
//! ficam cheios. Três lados recebem os mesmos pedidos nos mesmos instantes: sem
//! teto, com um teto cego às classes, e com a [`Admissao`] de verdade ouvindo o
//! mesmo teto. Tudo o que chega é lido de volta e conferido.
//!
//! O que isto não alcança: o essencial nunca espera, porque os [`Envios`] não o
//! deixam adiar. Sem reserva ele passa do teto, e aqui passar não custa nada;
//! numa placa cheia custaria, e só ela diz quanto.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt::Write as _;
use std::path::Path;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use fruki_contrato::{Admissao, Conta, FrukiClass, FrukiHostState, Onde, Pedido, Politica};
use fruki_core::fruki_stream::FrukiQueueError;
use fruki_d3d12::{Envios, ErroEnvio, envolver, medir, retidas, vivos};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::enviar::{dados, desc, ler};
use crate::medir::{BYTES, Cena, Falha, R, TELHA, TELHAS, certo, com_folga, comparar, do_buffer, inteira, passa, pct, us};
use crate::{conferir, placa};

use FrukiClass::{Essential, Prefetch, Visible};

/// Tudo o que o streaming pode ter vivo, e quanto disso a `Admissao` guarda
/// para o essencial.
const TETO: u64 = 5 << 20;
const RESERVA: u64 = 512 << 10;
/// O que a `FrukiMemory` tira de qualquer orçamento antes de olhar o pedido.
const FIXO: u64 = 128 << 20;
/// Os pedidos vêm neste passo, ande a placa como andar: quem atrasa não pode
/// receber menos pressão por isso.
const TIQUE: Duration = Duration::from_millis(5);
const CICLO: u64 = 60;
/// O começo de cada ciclo pede muito mais do que o teto deixa passar.
const RAJADA: u64 = 16;
const CICLOS: u64 = 8;
const QUADROS: u64 = CICLO * CICLOS;
/// Quantos quadros um recurso fica na cena depois de chegar.
const FICA: u64 = 12;
const PEQUENO: usize = 64 << 10;
/// O que pode estar a caminho, e por isso o máximo que chega num quadro.
const ANEL: u64 = 8 << 20;
const FILA: usize = 64;
/// O uso da placa não pode crescer mais que isto. No Windows a conta é do
/// processo; por software, é a RAM de todos.
const REAL: u64 = 256 << 20;
/// Mais quadros atrasados que isto, em cem, e a pressão não foi a mesma.
const ATRASO: u64 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lado {
    Livre,
    /// O que não cabe espera, seja o que for. É a base da comparação.
    Cego,
    Admissao,
}
use Lado::{Cego, Livre};

/// Cada lado pega cada lugar da ordem o mesmo tanto.
const ORDEM: [Lado; 12] = {
    use Lado::Admissao as Adm;
    [Livre, Cego, Adm, Adm, Cego, Livre, Livre, Cego, Adm, Adm, Cego, Livre]
};
const LADOS: [(Lado, &str); 3] = [(Livre, "sem teto"), (Cego, "teto cego"), (Lado::Admissao, "admissão")];
const CLASSES: [(FrukiClass, &str); 3] = [(Essential, "essencial"), (Visible, "visível"), (Prefetch, "adiantado")];

fn lugar(c: FrukiClass) -> usize {
    CLASSES.iter().position(|(x, _)| *x == c).expect("toda classe está na lista")
}

/// O que a política viu. Só conta o streaming: a cena e os buffers são iguais
/// nos três lados e ficam fora do teto.
#[derive(Default)]
struct Visto {
    vivos: HashMap<u64, u64>,
    bytes: u64,
    pico: u64,
    negados: [u64; 3],
    /// Um visível ouviu "agora não" e ainda espera.
    visivel_espera: bool,
    /// Adiantados que entraram enquanto um visível esperava lugar.
    na_frente: u64,
    /// Adiáveis que passaram do teto deste lado. Tem de ser zero.
    furos: u64,
    no_pc: u64,
    /// Vezes em que o PC não estava folgado, e o adiantado parou por isso.
    pc_apertado: u64,
}

struct Teto {
    lado: Lado,
    livro: Admissao,
    visto: Mutex<Visto>,
}

impl Teto {
    fn novo(lado: Lado) -> Self {
        Self { lado, livro: Admissao::nova(RESERVA, 0), visto: Mutex::default() }
    }
    fn visto(&self) -> MutexGuard<'_, Visto> {
        self.visto.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// A medida do sistema com o teto no lugar do orçamento e só o streaming
    /// como uso. Unificada em qualquer placa: ninguém transborda para o PC, que
    /// seria outro trabalho, e o `transbordo` já o prova.
    fn conta(&self, medir: &dyn Fn() -> Conta) -> Conta {
        Conta { orcamento: FIXO + TETO, usado: self.visto().bytes, unificada: true, ..medir() }
    }
    fn e_nosso(p: &Pedido) -> bool {
        p.adiavel || p.classe == Essential
    }
}

impl Politica for Teto {
    fn colocar(&self, p: &Pedido, medir: &dyn Fn() -> Conta) -> Option<Onde> {
        if !Self::e_nosso(p) {
            return Some(Onde::Placa);
        }
        let onde = match self.lado {
            Livre => Some(Onde::Placa),
            Cego => (!p.adiavel || self.visto().bytes + p.bytes <= TETO).then_some(Onde::Placa),
            Lado::Admissao => self.livro.colocar(p, &|| self.conta(medir)),
        };
        let v = &mut *self.visto();
        v.negados[lugar(p.classe)] += u64::from(onde.is_none());
        match p.classe {
            Visible => v.visivel_espera = onde.is_none(),
            Prefetch if onde.is_some() => v.na_frente += u64::from(v.visivel_espera),
            _ => {}
        }
        onde
    }
    fn pc(&self, medir: &dyn Fn() -> Conta) -> FrukiHostState {
        // A mesma pergunta nos três lados, para o PC os parar igual.
        let e = self.livro.pc(&|| self.conta(medir));
        self.visto().pc_apertado += u64::from(e != FrukiHostState::Healthy);
        e
    }
    fn criado(&self, p: &Pedido, onde: Onde) {
        if !Self::e_nosso(p) {
            return;
        }
        {
            let v = &mut *self.visto();
            v.vivos.insert(p.id, p.bytes);
            v.bytes += p.bytes;
            v.pico = v.pico.max(v.bytes);
            v.no_pc += u64::from(onde == Onde::Pc);
            let ate = match self.lado {
                Livre => u64::MAX,
                Cego => TETO,
                Lado::Admissao => TETO - RESERVA,
            };
            v.furos += u64::from(p.adiavel && v.bytes > ate);
        }
        if self.lado == Lado::Admissao {
            self.livro.criado(p, onde);
        }
    }
    fn desfeito(&self, id: u64) {
        self.livro.desfeito(id);
    }
    fn liberado(&self, id: u64) {
        let v = &mut *self.visto();
        if let Some(b) = v.vivos.remove(&id) {
            v.bytes -= b;
        }
        self.livro.liberado(id);
    }
}

/// O que a cena pede em cada quadro. O número é da classe, e a chave traz os dois.
fn roteiro() -> Vec<Vec<(u64, FrukiClass)>> {
    let mut n = [0; 3];
    (0..QUADROS)
        .map(|q| {
            let (v, a) = if q % CICLO < RAJADA { (2, 4) } else { (u64::from(q % 4 == 0), u64::from(q % 4 == 2)) };
            let quantos = [(Essential, u64::from(q % 3 == 0)), (Visible, v), (Prefetch, a)];
            let mut todos = Vec::new();
            for (c, quantos) in quantos {
                for _ in 0..quantos {
                    todos.push((n[lugar(c)] * 4 + lugar(c) as u64, c));
                    n[lugar(c)] += 1;
                }
            }
            todos
        })
        .collect()
}

/// Oito bytes por vez, e cada passo tem volta: um bit trocado muda o fim.
fn soma(b: &[u8]) -> u64 {
    b.chunks_exact(8).fold(0xcbf2_9ce4_8422_2325, |h, p| {
        (h ^ u64::from_le_bytes(p.try_into().expect("oito bytes"))).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(23)
    })
}

/// Os bytes de uma chave, que começam por ela: nenhum é igual a outro.
fn bytes_de(base: &[Vec<u8>], chave: u64, classe: FrukiClass) -> Vec<u8> {
    let n = if classe == Visible { BYTES } else { PEQUENO };
    let mut b = base[chave as usize % base.len()][..n].to_vec();
    b[..8].copy_from_slice(&chave.to_le_bytes());
    b
}

struct Chegada {
    chave: u64,
    classe: FrukiClass,
    pedido: u64,
    entregue: u64,
    us: f64,
}

struct Corrida {
    lado: Lado,
    chegadas: Vec<Chegada>,
    visto: Visto,
    /// Bytes que saíram pela fila de cópia, e que a cena leu de volta.
    enviados: u64,
    lidos: u64,
    recusas: u64,
    /// Quadros depois do último pedido até a cena ficar vazia.
    a_mais: u64,
    atrasados: u64,
    real: u64,
    imagem: Vec<u8>,
}

/// Onde a placa escreve o que chegou, para o programa conferir.
struct Volta {
    buffer: ID3D12Resource,
    /// Por vez da cena: a chave, onde ficou e quantos bytes.
    por_ler: [Vec<(u64, usize, usize)>; 2],
    somas: BTreeMap<u64, u64>,
}

impl Volta {
    fn nova(d: &ID3D12Device) -> windows::core::Result<Self> {
        let p = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        let x = desc(D3D12_RESOURCE_DIMENSION_BUFFER, 2 * ANEL, 1, 1, 1, DXGI_FORMAT_UNKNOWN);
        let mut r: Option<ID3D12Resource> = None;
        // SAFETY: descrições nossas, num dispositivo vivo.
        unsafe { d.CreateCommittedResource(&p, D3D12_HEAP_FLAG_NONE, &x, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut r) }?;
        Ok(Self { buffer: r.ok_or_else(windows::core::Error::empty)?, por_ler: Default::default(), somas: BTreeMap::new() })
    }

    /// Só depois de a cena esperar a vez `i`.
    fn conferir(&mut self, i: usize) -> R<u64> {
        let mut total = 0;
        for (chave, em, n) in std::mem::take(&mut self.por_ler[i]) {
            let mut m = std::ptr::null_mut();
            // SAFETY: a placa já escreveu este pedaço, que é todo do buffer.
            let s = unsafe {
                self.buffer.Map(0, Some(&D3D12_RANGE { Begin: em, End: em + n }), Some(&mut m))?;
                let s = soma(std::slice::from_raw_parts(m.cast::<u8>().add(em), n));
                self.buffer.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
                s
            };
            certo(self.somas.insert(chave, s).is_none(), "um recurso chegou duas vezes")?;
            total += n as u64;
        }
        Ok(total)
    }
}

fn correr(lado: Lado, roteiro: &[Vec<(u64, FrukiClass)>], base: &[Vec<u8>], esperado: &BTreeMap<u64, u64>) -> R<Corrida> {
    let teto = Arc::new(Teto::novo(lado));
    let d = envolver(placa::dispositivo()?, Box::new(teto.clone()))?;
    let usado = || medir(&d).map_or(0, |(c, _)| c.usado);
    let antes = usado();
    let mut cena = Cena::nova(&d)?;
    let mut volta = Volta::nova(&d)?;
    let mut envios = Envios::novo(&d, ANEL, ANEL / 4, FILA)?;
    let mut c = Corrida { lado, chegadas: Vec::new(), visto: Visto::default(), enviados: 0, lidos: 0, recusas: 0, a_mais: 0, atrasados: 0, real: 0, imagem: Vec::new() };
    let mut fora: VecDeque<(u64, FrukiClass, Vec<u8>)> = VecDeque::new();
    let mut pedido_em: HashMap<u64, (FrukiClass, u64, Instant)> = HashMap::new();
    let mut na_cena: VecDeque<(u64, ID3D12Resource)> = VecDeque::new();
    let comeco = Instant::now();
    let mut n = 0;
    while n < QUADROS || !pedido_em.is_empty() || !na_cena.is_empty() {
        let hora = comeco + TIQUE * n as u32;
        let agora = Instant::now();
        match hora.checked_duration_since(agora) {
            Some(falta) => std::thread::sleep(falta),
            None => c.atrasados += u64::from(n < QUADROS && agora - hora > TIQUE),
        }
        if n > QUADROS + 2000 {
            let v = teto.visto();
            return Err(Falha::NaoMede(format!("{lado:?}: {} pedidos não chegaram em 10 s depois do último; negados {:?}", pedido_em.len(), v.negados)));
        }
        let i = cena.vez();
        cena.esperar()?;
        c.lidos += volta.conferir(i)?;
        while na_cena.front().is_some_and(|(ate, _)| *ate <= n) {
            na_cena.pop_front();
        }

        for &(chave, classe) in roteiro.get(n as usize).into_iter().flatten() {
            let b = bytes_de(base, chave, classe);
            pedido_em.insert(chave, (classe, n, Instant::now()));
            fora.push_back((chave, classe, b));
        }
        for _ in 0..fora.len() {
            let Some((chave, classe, b)) = fora.pop_front() else { break };
            let feitio = match classe {
                Visible => desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, TELHA.into(), TELHA, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM),
                _ => desc(D3D12_RESOURCE_DIMENSION_BUFFER, b.len() as u64, 1, 1, 1, DXGI_FORMAT_UNKNOWN),
            };
            match envios.pedir(chave, classe, feitio, b) {
                Ok(()) => {}
                Err((ErroEnvio::Fila(FrukiQueueError::Full), b)) => {
                    c.recusas += 1;
                    fora.push_back((chave, classe, b));
                }
                Err((x, _)) => return Err(Falha::Erro(format!("pedido {chave}: {x:?}"))),
            }
        }

        let passo = envios.quadro()?;
        c.enviados += passo.enviados;
        let mut em = i * ANEL as usize;
        let mut copias = Vec::new();
        for x in passo.entregas {
            let r = x.recurso?;
            let (classe, pedido, t) = pedido_em.remove(&x.chave).ok_or_else(|| "chegou o que ninguém pediu".to_owned())?;
            c.chegadas.push(Chegada { chave: x.chave, classe, pedido, entregue: n, us: us(t.elapsed()) });
            let tam = if classe == Visible { BYTES } else { PEQUENO };
            certo(em + tam <= (i + 1) * ANEL as usize, "chegou mais do que cabia a caminho")?;
            volta.por_ler[i].push((x.chave, em, tam));
            copias.push((r.clone(), em as u64, tam as u64, classe == Visible));
            em += tam;
            if classe == Visible {
                cena.telhas[(x.chave / 4) as usize % TELHAS] = Some((x.chave, r.clone()));
            }
            na_cena.push_back((n + FICA, r));
        }
        cena.desenhar_com(None, n as u32, |lista, guarda| {
            for (r, em, tam, textura) in copias {
                // SAFETY: os dois lados ficam guardados com a vez, e o pedaço é só dela.
                unsafe {
                    if textura {
                        lista.CopyTextureRegion(&do_buffer(&volta.buffer, em), 0, 0, 0, &inteira(&r), None);
                    } else {
                        lista.CopyBufferRegion(&volta.buffer, em, &r, 0, tam);
                    }
                }
                guarda.extend([r, volta.buffer.clone()]);
            }
        })?;
        if n % CICLO == RAJADA {
            c.real = c.real.max(usado().saturating_sub(antes));
        }
        n += 1;
    }
    c.a_mais = n - QUADROS;
    for _ in 0..2 {
        let i = cena.vez();
        cena.esperar()?;
        c.lidos += volta.conferir(i)?;
        cena.desenhar(None, 77)?;
    }
    let fim = cena.marco.enviado;
    cena.marco.esperar(fim)?;
    c.imagem = ler(&d, &cena.alvo)?;
    let erradas = esperado.iter().filter(|(k, s)| volta.somas.get(k) != Some(s)).count();
    certo(erradas == 0 && volta.somas.len() == esperado.len(), &format!("{lado:?}: {erradas} recursos com outros bytes ou que não chegaram"))?;
    drop((envios, volta, cena, na_cena, d));
    c.visto = std::mem::take(&mut *teto.visto());
    certo(vivos() == 0 && teto.livro.vivos() == 0 && c.visto.bytes == 0, "sobrou recurso vivo")?;
    certo(c.visto.furos == 0, &format!("{lado:?}: {} adiáveis entraram acima do teto", c.visto.furos))?;
    certo(c.visto.no_pc == 0, "um recurso foi para a memória do PC, e ninguém mandou")?;
    if c.real > REAL {
        return Err(Falha::NaoMede(format!("o uso da placa cresceu {} MB, muito mais que este teste; algo mais está rodando", c.real >> 20)));
    }
    Ok(c)
}

/// Se os três lados fizeram o mesmo trabalho sob a pressão combinada. Só com
/// isto faz sentido pôr os números lado a lado.
fn comparavel(corridas: &[Corrida]) -> R<()> {
    let p = &corridas[0];
    let chaves = |c: &Corrida| {
        let mut v: Vec<_> = c.chegadas.iter().map(|x| (x.chave, x.pedido)).collect();
        v.sort_unstable();
        v
    };
    for c in corridas {
        let nao = |o: String| Err(Falha::NaoMede(format!("{:?}: {o}", c.lado)));
        if chaves(c) != chaves(p) || (c.enviados, c.lidos) != (p.enviados, p.lidos) {
            return nao("não pediu ou não copiou o mesmo que a primeira corrida".to_owned());
        }
        if c.atrasados * 100 > QUADROS * ATRASO {
            return nao(format!("{} de {QUADROS} quadros atrasaram; a pressão não foi a combinada", c.atrasados));
        }
        if c.visto.pc_apertado > 0 {
            return nao("o PC ficou sem folga no meio, e parou o adiantado".to_owned());
        }
        if (c.lado != Livre) != (c.visto.negados.iter().sum::<u64>() > 0) {
            return nao("o teto não apertou onde devia, ou apertou onde não há".to_owned());
        }
    }
    certo(corridas.iter().all(|c| c.imagem == p.imagem), "a imagem final muda de uma corrida para outra")
}

fn tudo(pasta: &Path) -> R<()> {
    std::fs::create_dir_all(pasta).map_err(|e| e.to_string())?;
    com_folga()?;
    let roteiro = roteiro();
    let base: Vec<_> = (0..16).map(|c| dados(c, BYTES)).collect();
    let esperado: BTreeMap<_, _> = roteiro.iter().flatten().map(|&(k, c)| (k, soma(&bytes_de(&base, k, c)))).collect();
    let quantos = |c| roteiro.iter().flatten().filter(|(_, x)| *x == c).count();
    println!(
        "cena: {QUADROS} quadros de {} ms em {CICLOS} ciclos; {} essenciais e {} adiantados de {} KB, {} visíveis de {} KB; cada um fica {FICA} quadros",
        TIQUE.as_millis(),
        quantos(Essential),
        quantos(Prefetch),
        PEQUENO >> 10,
        quantos(Visible),
        BYTES >> 10
    );
    println!("teto inventado: {} KB para o streaming, e a admissão guarda {} KB deles para o essencial; a placa e o Windows não ficam cheios", TETO >> 10, RESERVA >> 10);
    println!("{} corridas, e uma antes, jogada fora; o primeiro ciclo de cada uma não conta", ORDEM.len());
    correr(Livre, &roteiro, &base, &esperado)?;
    let mut corridas = Vec::new();
    for lado in ORDEM {
        corridas.push(correr(lado, &roteiro, &base, &esperado)?);
    }

    let mut csv = "corrida,lado,classe,chave,quadro_pedido,quadro_entrega,medido,us\n".to_owned();
    for (i, c) in corridas.iter().enumerate() {
        for x in &c.chegadas {
            let _ = writeln!(csv, "{i},{:?},{:?},{},{},{},{},{:.1}", c.lado, x.classe, x.chave, x.pedido, x.entregue, u8::from(x.pedido >= CICLO), x.us);
        }
    }
    std::fs::write(pasta.join("entregas.csv"), csv).map_err(|e| e.to_string())?;

    println!("{:32} {:>10} {:>10} {:>10}", "o pior das corridas de cada lado", LADOS[0].1, LADOS[1].1, LADOS[2].1);
    let linha = |nome: &str, f: &dyn Fn(&Corrida) -> u64| {
        let v = LADOS.map(|(l, _)| corridas.iter().filter(|c| c.lado == l).map(f).max().unwrap_or(0));
        println!("{nome:32} {:>10} {:>10} {:>10}", v[0], v[1], v[2]);
    };
    linha("enviado (KB)", &|c| c.enviados >> 10);
    linha("lido de volta (KB)", &|c| c.lidos >> 10);
    linha("cópias", &|c| c.chegadas.len() as u64);
    linha("streaming vivo no pico (KB)", &|c| c.visto.pico >> 10);
    linha("passou do teto (KB)", &|c| c.visto.pico.saturating_sub(TETO) >> 10);
    for (classe, nome) in CLASSES {
        linha(&format!("adiamentos, {nome}"), &|c| c.visto.negados[lugar(classe)]);
    }
    linha("recusas com a fila cheia", &|c| c.recusas);
    linha("adiantado na frente de visível", &|c| c.visto.na_frente);
    linha("quadros a mais até esvaziar", &|c| c.a_mais);
    linha("quadros atrasados", &|c| c.atrasados);
    linha("uso real da placa, a mais (MB)", &|c| c.real >> 20);
    println!("retidas: {}", retidas());
    comparavel(&corridas)?;
    let todas = esperado.iter().fold(Vec::new(), |mut v, (k, s)| {
        v.extend(k.to_le_bytes());
        v.extend(s.to_le_bytes());
        v
    });
    println!("mesmo trabalho nas {} corridas: {} recursos lidos de volta, soma {:016x}; imagem final idêntica", corridas.len(), esperado.len(), soma(&todas));

    println!("{:32} {:>10} {:>10} {:>10} {:>9} {:>8}", "do pedido à entrega (ms)", LADOS[0].1, LADOS[1].1, LADOS[2].1, "adm/cego", "ruído");
    for (classe, nome) in CLASSES {
        for p in [50, 95, 99] {
            let de = |l| {
                let deste = corridas.iter().filter(|c| c.lado == l);
                deste.map(|c| pct(&c.chegadas.iter().filter(|x| x.classe == classe && x.pedido >= CICLO).map(|x| x.us / 1e3).collect::<Vec<_>>(), p)).collect::<Vec<_>>()
            };
            let [livre, cego, adm] = LADOS.map(|(l, _)| de(l));
            let (dif, ruido) = comparar(&cego, &adm);
            let diz = if passa(dif, ruido) { "acima do ruído" } else { "não se distingue" };
            println!("{:32} {:>10.1} {:>10.1} {:>10.1} {dif:>+8.1}% {ruido:>7.1}%  {diz}", format!("{nome} p{p}"), pct(&livre, 50), pct(&cego, 50), pct(&adm, 50));
        }
    }
    println!("o essencial nunca é adiado, em lado nenhum: o que a reserva muda é ele caber no teto");
    println!("teto inventado, cena sintética: isto não diz como a placa anda com a memória cheia, nem nada de jogo");
    Ok(())
}

pub fn rodar(pasta: &Path) -> ExitCode {
    conferir::limite(Duration::from_secs(180));
    crate::medir::sair(tudo(pasta), "teto")
}

#[cfg(test)]
mod provas {
    use super::*;
    use fruki_core::fruki_memory::FrukiHostMemory;

    fn folgado() -> Conta {
        let g = 16 << 30;
        // Um orçamento real enorme e uma placa com memória própria: nada disso
        // pode mudar a resposta.
        let pc = Some(FrukiHostMemory { physical_total: g, physical_free: g / 2, commit_limit: g, commit_free: g / 2 });
        Conta { orcamento: 8 << 30, usado: 1 << 30, orcamento_pc: g, usado_pc: 0, unificada: false, pc }
    }
    /// Pede até ouvir "agora não", e diz quantos entraram.
    fn encher(t: &Teto, classe: FrukiClass, bytes: u64, de: u64) -> u64 {
        assert_eq!(t.pc(&folgado), FrukiHostState::Healthy);
        (0..1000).take_while(|i| pedir(t, classe, bytes, de + i)).count() as u64
    }
    fn pedir(t: &Teto, classe: FrukiClass, bytes: u64, id: u64) -> bool {
        let p = Pedido { id, bytes, uso: fruki_contrato::Uso::Buffer, classe, adiavel: classe != Essential };
        let onde = t.colocar(&p, &folgado);
        assert_ne!(onde, Some(Onde::Pc));
        onde.inspect(|o| t.criado(&p, *o)).is_some()
    }

    #[test]
    fn o_mesmo_teto_aperta_os_dois_lados() {
        for (lado, cabem) in [(Cego, 20), (Lado::Admissao, 18)] {
            for classe in [Visible, Prefetch] {
                let t = Teto::novo(lado);
                assert_eq!(encher(&t, classe, 256 << 10, 1), cabem, "{lado:?} {classe:?}");
                // O essencial entra sempre; só com a reserva ainda cabe no teto.
                for i in 0..8 {
                    assert!(pedir(&t, Essential, PEQUENO as u64, 500 + i));
                }
                assert_eq!(t.visto().pico > TETO, lado == Cego);
                assert!(!pedir(&t, classe, 256 << 10, 600));
                (500..508).chain([1]).for_each(|id| t.liberado(id));
                assert!(pedir(&t, classe, 256 << 10, 601), "{lado:?}: a memória solta não voltou");
                assert_eq!(t.visto().furos, 0);
            }
        }
        assert_eq!(encher(&Teto::novo(Livre), Visible, 256 << 10, 1), 1000);
    }

    #[test]
    fn a_cena_nao_conta_no_teto() {
        let t = Teto::novo(Lado::Admissao);
        let p = Pedido { id: 9, bytes: 1 << 30, uso: fruki_contrato::Uso::Alvo, classe: Visible, adiavel: false };
        assert_eq!(t.colocar(&p, &folgado), Some(Onde::Placa));
        t.criado(&p, Onde::Placa);
        assert_eq!((t.visto().bytes, t.livro.vivos()), (0, 0));
    }

    #[test]
    fn a_soma_ve_um_bit_e_as_chaves_nao_repetem() {
        let base: Vec<_> = (0..16).map(|c| dados(c, BYTES)).collect();
        let b = bytes_de(&base, 5, Visible);
        for em in [0, 1000, BYTES - 1] {
            let mut x = b.clone();
            x[em] ^= 1;
            assert_ne!(soma(&x), soma(&b));
        }
        let r = roteiro();
        let mut k: Vec<_> = r.iter().flatten().map(|x| x.0).collect();
        let n = k.len();
        k.sort_unstable();
        k.dedup();
        assert_eq!(k.len(), n);
        let lugares = |l| (0..12).filter(|i| ORDEM[*i] == l).sum::<usize>();
        assert_eq!(LADOS.map(|(l, _)| lugares(l)), [22; 3]);
    }
}

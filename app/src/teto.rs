//! Streaming de uma cena nossa com um teto de memória pequeno e inventado.
//!
//! O teto só existe na conta que a política ouve: nem a placa nem o Windows
//! ficam cheios. Quatro lados recebem as mesmas ofertas nos mesmos instantes: sem
//! teto, com um teto cego às classes, com a [`Admissao`] de verdade ouvindo o
//! mesmo teto, e com ela segurando o adiantado enquanto um visível espera, que é
//! só experiência daqui. Tudo o que chega é lido de volta e conferido.
//!
//! O que vale é a oferta entregue no prazo. As ofertas saem do calendário e não
//! do que chegou, e contam até um corte fixo: perder ou atrasar uma só piora a
//! conta. Os percentis só veem o que chegou, e por isso são secundários.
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
/// O corte: a rajada do último ciclo acabou de passar, e ainda há fila. O que
/// vem depois é para esvaziar e conferir, e não pontua.
const CORTE: u64 = CICLO * (CICLOS - 1) + RAJADA + 8;
/// Prazos de cada classe em passos, na ordem de `CLASSES`; o do meio de cada
/// linha, em `PRAZO`, é o que pontua. São escolha nossa, não de jogo nenhum:
/// por isso os outros saem ao lado.
const PRAZOS: [[u64; 4]; 3] = [[1, 2, 3, 5], [5, 10, 15, 20], [10, 20, 30, 40]];
const PRAZO: [usize; 3] = [2, 1, 1];
/// Menos que isto, em pontos de cem, não se afirma.
const PISO_PONTOS: f64 = 1.0;
/// Mais quadros atrasados que isto, em cem, e a pressão não foi a mesma.
const ATRASO: u64 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lado {
    Livre,
    /// O que não cabe espera, seja o que for. É a base da comparação.
    Cego,
    Admissao,
    /// A `Admissao` com a mesma reserva, e o adiantado parado enquanto um
    /// visível espera lugar.
    Segura,
}
use Lado::{Cego, Livre, Segura};

/// Cada lado pega cada lugar da ordem o mesmo tanto.
const ORDEM: [Lado; 16] = {
    use Lado::Admissao as Adm;
    [Livre, Cego, Adm, Segura, Segura, Adm, Cego, Livre, Livre, Cego, Adm, Segura, Segura, Adm, Cego, Livre]
};
const LADOS: [(Lado, &str); 4] = [(Livre, "sem teto"), (Cego, "teto cego"), (Lado::Admissao, "admissão"), (Segura, "segura")];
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
    /// As respostas do quadro, na ordem: a classe e se entrou.
    respostas: Vec<(usize, bool)>,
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
            Segura if p.classe == Prefetch && self.visto().visivel_espera => None,
            Lado::Admissao | Segura => self.livro.colocar(p, &|| self.conta(medir)),
        };
        let v = &mut *self.visto();
        v.negados[lugar(p.classe)] += u64::from(onde.is_none());
        v.respostas.push((lugar(p.classe), onde.is_some()));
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
                Lado::Admissao | Segura => TETO - RESERVA,
            };
            v.furos += u64::from(p.adiavel && v.bytes > ate);
        }
        if matches!(self.lado, Lado::Admissao | Segura) {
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

/// Uma linha do calendário e o que foi dela. Os instantes são em microssegundos
/// desde o começo da corrida.
#[derive(Clone)]
struct Oferta {
    chave: u64,
    classe: FrukiClass,
    quadro: u64,
    /// Vezes que se pediu lugar na fila; todas menos a última deram com ela cheia.
    pedidos: u32,
    /// Vezes que, já na fila, ouviu "agora não".
    adiamentos: u32,
    admitida: Option<u64>,
    /// O quadro e o instante em que o programa recebeu o recurso pronto.
    entrega: Option<(u64, f64)>,
    /// O instante de um erro que não se tenta de novo.
    recusa: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Estado {
    NoPrazo,
    Tarde,
    /// Sem entrega no corte, com o prazo já passado.
    Vencida,
    /// Sem entrega no corte, e ainda dentro do prazo.
    AVencer,
    Recusada,
}
const ESTADOS: [(Estado, &str); 5] =
    [(Estado::NoPrazo, "no_prazo"), (Estado::Tarde, "tarde"), (Estado::Vencida, "pendente_vencida"), (Estado::AVencer, "pendente_a_vencer"), (Estado::Recusada, "recusada")];

/// O meio do passo `t`: as entregas só se veem no começo de cada um, e o tremor
/// do relógio não pode decidir de que lado caem.
fn meio(t: u64) -> f64 {
    (t as f64 + 0.5) * us(TIQUE)
}

impl Oferta {
    /// Do calendário, e não de quando se pediu: pedir atrasado não ganha prazo.
    fn feita(&self) -> f64 {
        self.quadro as f64 * us(TIQUE)
    }
    fn bytes(&self) -> usize {
        if self.classe == Visible { BYTES } else { PEQUENO }
    }
    fn pontua(&self) -> bool {
        (CICLO..CORTE).contains(&self.quadro)
    }
    fn prazo(&self) -> u64 {
        PRAZOS[lugar(self.classe)][PRAZO[lugar(self.classe)]]
    }
    /// Como estava no corte. O que vem depois dele não muda a resposta.
    fn estado(&self, prazo: u64) -> Estado {
        let (corte, limite) = (meio(CORTE), self.feita() + meio(prazo));
        match (self.entrega, self.recusa) {
            (Some((_, em)), _) if em <= corte => if em <= limite { Estado::NoPrazo } else { Estado::Tarde },
            (_, Some(em)) if em <= corte => Estado::Recusada,
            _ if limite <= corte => Estado::Vencida,
            _ => Estado::AVencer,
        }
    }
}

struct Corrida {
    lado: Lado,
    ofertas: Vec<Oferta>,
    visto: Visto,
    /// Bytes que saíram pela fila de cópia, e que a cena leu de volta.
    enviados: u64,
    lidos: u64,
    /// Quadros depois da última oferta até a cena ficar vazia.
    a_mais: u64,
    atrasados: u64,
    real: u64,
    imagem: Vec<u8>,
}

impl Corrida {
    fn da_classe(&self, classe: FrukiClass) -> impl Iterator<Item = &Oferta> {
        self.ofertas.iter().filter(move |o| o.classe == classe && o.pontua())
    }
    /// De cada cem ofertas da classe, quantas chegaram neste prazo.
    fn no_prazo(&self, classe: FrukiClass, prazo: u64) -> f64 {
        let certas = self.da_classe(classe).filter(|o| o.estado(prazo) == Estado::NoPrazo).count();
        certas as f64 * 100.0 / self.da_classe(classe).count() as f64
    }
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

fn do_calendario(roteiro: &[Vec<(u64, FrukiClass)>]) -> Vec<Oferta> {
    let linha = |(q, v): (usize, &Vec<(u64, FrukiClass)>)| {
        let feita = move |&(chave, classe): &_| Oferta { chave, classe, quadro: q as u64, pedidos: 0, adiamentos: 0, admitida: None, entrega: None, recusa: None };
        v.iter().map(feita).collect::<Vec<_>>()
    };
    roteiro.iter().enumerate().flat_map(linha).collect()
}

fn correr(lado: Lado, roteiro: &[Vec<(u64, FrukiClass)>], base: &[Vec<u8>], esperado: &BTreeMap<u64, u64>) -> R<Corrida> {
    let teto = Arc::new(Teto::novo(lado));
    let d = envolver(placa::dispositivo()?, Box::new(teto.clone()))?;
    let usado = || medir(&d).map_or(0, |(c, _)| c.usado);
    let antes = usado();
    let mut cena = Cena::nova(&d)?;
    let mut volta = Volta::nova(&d)?;
    let mut envios = Envios::novo(&d, ANEL, ANEL / 4, FILA)?;
    let mut c = Corrida { lado, ofertas: do_calendario(roteiro), visto: Visto::default(), enviados: 0, lidos: 0, a_mais: 0, atrasados: 0, real: 0, imagem: Vec::new() };
    // Os números são lugares em `ofertas`.
    let de_chave: HashMap<u64, usize> = c.ofertas.iter().enumerate().map(|(i, o)| (o.chave, i)).collect();
    let mut proxima = 0;
    let mut abertas = c.ofertas.len();
    let mut fora: VecDeque<(usize, Vec<u8>)> = VecDeque::new();
    let mut na_fila: [VecDeque<usize>; 3] = Default::default();
    let mut na_cena: VecDeque<(u64, ID3D12Resource)> = VecDeque::new();
    let comeco = Instant::now();
    let mut n = 0;
    while n < QUADROS || abertas > 0 || !na_cena.is_empty() {
        let hora = comeco + TIQUE * n as u32;
        let agora = Instant::now();
        match hora.checked_duration_since(agora) {
            Some(falta) => std::thread::sleep(falta),
            None => c.atrasados += u64::from(n < QUADROS && agora - hora > TIQUE),
        }
        if n > QUADROS + 1000 {
            // O que não chegou fica no papel como não chegou, e reprova no fim.
            break;
        }
        let i = cena.vez();
        cena.esperar()?;
        c.lidos += volta.conferir(i)?;
        while na_cena.front().is_some_and(|(ate, _)| *ate <= n) {
            na_cena.pop_front();
        }

        while let Some(o) = c.ofertas.get(proxima).filter(|o| o.quadro == n) {
            fora.push_back((proxima, bytes_de(base, o.chave, o.classe)));
            proxima += 1;
        }
        for _ in 0..fora.len() {
            let Some((qual, b)) = fora.pop_front() else { break };
            let o = &mut c.ofertas[qual];
            let feitio = match o.classe {
                Visible => desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, TELHA.into(), TELHA, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM),
                _ => desc(D3D12_RESOURCE_DIMENSION_BUFFER, b.len() as u64, 1, 1, 1, DXGI_FORMAT_UNKNOWN),
            };
            o.pedidos += 1;
            match envios.pedir(o.chave, o.classe, feitio, b) {
                Ok(()) => na_fila[lugar(o.classe)].push_back(qual),
                Err((ErroEnvio::Fila(FrukiQueueError::Full), b)) => fora.push_back((qual, b)),
                Err(_) => {
                    o.recusa = Some(us(comeco.elapsed()));
                    abertas -= 1;
                }
            }
        }

        let passo = envios.quadro()?;
        c.enviados += passo.enviados;
        // A política não sabe a chave, mas cada classe pergunta na ordem da fila.
        let respostas = std::mem::take(&mut teto.visto().respostas);
        let mut onde = [0; 3];
        for &(classe, entrou) in &respostas {
            let qual = *na_fila[classe].get(onde[classe]).ok_or_else(|| "a política respondeu por quem não estava na fila".to_owned())?;
            if entrou {
                na_fila[classe].remove(onde[classe]);
                c.ofertas[qual].admitida = Some(n);
            } else {
                c.ofertas[qual].adiamentos += 1;
                onde[classe] += 1;
            }
        }
        if passo.adiados != respostas.iter().filter(|(_, entrou)| !entrou).count() {
            return Err(Falha::NaoMede(format!("{lado:?}: um pedido admitido voltou para a fila, por falta de buffer ou de memória")));
        }
        let mut em = i * ANEL as usize;
        let mut copias = Vec::new();
        for x in passo.entregas {
            let o = &mut c.ofertas[de_chave[&x.chave]];
            certo(o.admitida.is_some() && o.entrega.is_none(), "chegou o que ninguém admitiu, ou duas vezes")?;
            abertas -= 1;
            let agora = us(comeco.elapsed());
            let Ok(r) = x.recurso else {
                o.recusa = Some(agora);
                continue;
            };
            o.entrega = Some((n, agora));
            let (classe, tam) = (o.classe, o.bytes());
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
    let erradas = volta.somas.iter().filter(|(k, s)| esperado.get(k) != Some(s)).count();
    certo(erradas == 0, &format!("{lado:?}: {erradas} recursos chegaram com outros bytes"))?;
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

/// Se todos os lados fizeram o mesmo trabalho sob a pressão combinada. Só com
/// isto faz sentido pôr os números lado a lado.
fn comparavel(corridas: &[Corrida]) -> R<()> {
    let p = &corridas[0];
    for c in corridas {
        let nao = |o: String| Err(Falha::NaoMede(format!("{:?}: {o}", c.lado)));
        let faltam = c.ofertas.iter().filter(|o| o.entrega.is_none()).count();
        if faltam > 0 {
            return nao(format!("{faltam} ofertas nunca chegaram, nem depois do corte; negadas {:?}", c.visto.negados));
        }
        if (c.enviados, c.lidos) != (p.enviados, p.lidos) {
            return nao("não copiou o mesmo que a primeira corrida".to_owned());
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

fn em_csv(corridas: &[Corrida]) -> String {
    let mut csv = "corrida,lado,classe,chave,bytes,quadro_oferta,oferta_us,pontua,limite_us,corte_us,pedidos,tentativas_fila_cheia,adiamentos,quadro_admitida,quadro_entrega,entrega_us,recusa_us,no_corte,no_fim\n".to_owned();
    let ou = |x: Option<String>| x.unwrap_or_default();
    for (i, c) in corridas.iter().enumerate() {
        for o in &c.ofertas {
            let estado = o.estado(o.prazo());
            let no_corte = ESTADOS.iter().find(|(e, _)| *e == estado).map_or("", |x| x.1);
            let no_fim = if o.entrega.is_some() { "entregue" } else if o.recusa.is_some() { "recusada" } else { "nunca" };
            let _ = write!(csv, "{i},{:?},{:?},{},{},{},{:.0},", c.lado, o.classe, o.chave, o.bytes(), o.quadro, o.feita());
            let _ = write!(csv, "{},{:.0},{:.0},{},{},{},", u8::from(o.pontua()), o.feita() + meio(o.prazo()), meio(CORTE), o.pedidos, o.pedidos.saturating_sub(1), o.adiamentos);
            let _ = write!(csv, "{},{},{},", ou(o.admitida.map(|q| q.to_string())), ou(o.entrega.map(|e| e.0.to_string())), ou(o.entrega.map(|e| format!("{:.1}", e.1))));
            let _ = writeln!(csv, "{},{no_corte},{no_fim}", ou(o.recusa.map(|r| format!("{r:.1}"))));
        }
    }
    csv
}

/// A conta das ofertas no corte. Cada uma cai em um só lugar, e todos somam o
/// que o calendário ofereceu.
fn pontos(corridas: &[Corrida]) {
    println!("ofertas dos quadros {CICLO} a {} no corte de {:.1} ms, soma das corridas de cada lado:", CORTE - 1, meio(CORTE) / 1e3);
    println!("{:9} {:>8} {:10} {:>9} {:>8} {:>6} {:>8} {:>8} {:>8} {:>11}", "classe", "prazo ms", "lado", "ofertas", "no prazo", "tarde", "vencidas", "a vencer", "recusas", "KB no prazo");
    for (classe, nome) in CLASSES {
        let prazo = PRAZOS[lugar(classe)][PRAZO[lugar(classe)]];
        for (l, lado) in LADOS {
            let todas: Vec<_> = corridas.iter().filter(|c| c.lado == l).flat_map(|c| c.da_classe(classe)).collect();
            let n = ESTADOS.map(|(e, _)| todas.iter().filter(|o| o.estado(prazo) == e).count());
            let kb = todas.iter().filter(|o| o.estado(prazo) == Estado::NoPrazo).map(|o| o.bytes()).sum::<usize>() >> 10;
            println!("{nome:9} {:>8.1} {lado:10} {:>9} {:>8} {:>6} {:>8} {:>8} {:>8} {kb:>11}", meio(prazo) / 1e3, todas.len(), n[0], n[1], n[2], n[3], n[4]);
        }
    }
}

/// Só depois de `comparavel`.
fn julgar(corridas: &[Corrida]) {
    let de = |l: Lado, f: &dyn Fn(&Corrida) -> f64| corridas.iter().filter(|c| c.lado == l).map(f).collect::<Vec<_>>();
    println!("{:24} {:>9} {:>9} {:>9} {:>9} {:>10} {:>7}", "no prazo, em cada 100", LADOS[0].1, LADOS[1].1, LADOS[2].1, LADOS[3].1, "segura-adm", "ruído");
    for (classe, nome) in CLASSES {
        for (i, prazo) in PRAZOS[lugar(classe)].into_iter().enumerate() {
            let v = LADOS.map(|(l, _)| de(l, &|c| c.no_prazo(classe, prazo)));
            let faixa = |v: &[f64]| pct(v, 100) - pct(v, 0);
            let (dif, ruido) = (pct(&v[3], 50) - pct(&v[2], 50), faixa(&v[2]).max(faixa(&v[3])));
            let diz = if dif.abs() > ruido.max(PISO_PONTOS) { "acima do ruído" } else { "não se distingue" };
            let marca = if i == PRAZO[lugar(classe)] { "*" } else { " " };
            let m = v.each_ref().map(|v| pct(v, 50));
            println!("{:24} {:>9.1} {:>9.1} {:>9.1} {:>9.1} {dif:>+10.1} {ruido:>7.1}  {diz}", format!("{marca}{nome} {:.1} ms", meio(prazo) / 1e3), m[0], m[1], m[2], m[3]);
        }
    }
    println!("(* o prazo que pontua; os outros mostram se a resposta depende dele)");
    println!("{:24} {:>9} {:>9} {:>9} {:>9} {:>10} {:>7}", "SECUNDÁRIO, só entregues", LADOS[0].1, LADOS[1].1, LADOS[2].1, LADOS[3].1, "segura/adm", "ruído");
    for (classe, nome) in CLASSES {
        for p in [95, 99] {
            let ms = |c: &Corrida| {
                let ate_o_corte = c.da_classe(classe).filter_map(|o| o.entrega.filter(|e| e.1 <= meio(CORTE)).map(|e| (e.1 - o.feita()) / 1e3));
                pct(&ate_o_corte.collect::<Vec<_>>(), p)
            };
            let v = LADOS.map(|(l, _)| de(l, &ms));
            let (dif, ruido) = comparar(&v[2], &v[3]);
            let diz = if passa(dif, ruido) { "acima do ruído" } else { "não se distingue" };
            let m = v.each_ref().map(|v| pct(v, 50));
            println!("{:24} {:>9.1} {:>9.1} {:>9.1} {:>9.1} {dif:>+9.1}% {ruido:>6.1}%  {diz}", format!(" {nome} p{p} (ms)"), m[0], m[1], m[2], m[3]);
        }
    }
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

    std::fs::write(pasta.join("ofertas.csv"), em_csv(&corridas)).map_err(|e| e.to_string())?;

    println!("{:32} {:>10} {:>10} {:>10} {:>10}", "o pior das corridas de cada lado", LADOS[0].1, LADOS[1].1, LADOS[2].1, LADOS[3].1);
    let linha = |nome: &str, f: &dyn Fn(&Corrida) -> u64| {
        let v = LADOS.map(|(l, _)| corridas.iter().filter(|c| c.lado == l).map(f).max().unwrap_or(0));
        println!("{nome:32} {:>10} {:>10} {:>10} {:>10}", v[0], v[1], v[2], v[3]);
    };
    linha("enviado (KB)", &|c| c.enviados >> 10);
    linha("lido de volta (KB)", &|c| c.lidos >> 10);
    linha("streaming vivo no pico (KB)", &|c| c.visto.pico >> 10);
    linha("passou do teto (KB)", &|c| c.visto.pico.saturating_sub(TETO) >> 10);
    for (classe, nome) in CLASSES {
        linha(&format!("adiamentos, {nome}"), &|c| c.visto.negados[lugar(classe)]);
    }
    linha("tentativas com a fila cheia", &|c| c.ofertas.iter().map(|o| u64::from(o.pedidos.saturating_sub(1))).sum());
    linha("adiantado na frente de visível", &|c| c.visto.na_frente);
    linha("quadros a mais até esvaziar", &|c| c.a_mais);
    linha("quadros atrasados", &|c| c.atrasados);
    linha("uso real da placa, a mais (MB)", &|c| c.real >> 20);
    pontos(&corridas);
    println!("retidas: {}", retidas());
    comparavel(&corridas)?;
    let todas = esperado.iter().fold(Vec::new(), |mut v, (k, s)| {
        v.extend(k.to_le_bytes());
        v.extend(s.to_le_bytes());
        v
    });
    println!("mesmo trabalho nas {} corridas: {} recursos lidos de volta, soma {:016x}; imagem final idêntica", corridas.len(), esperado.len(), soma(&todas));

    julgar(&corridas);
    println!("o essencial nunca é adiado, em lado nenhum: o que a reserva muda é ele caber no teto");
    println!("\"segura\" é experiência deste teste; a política da Fruki não mudou. Os prazos são escolha nossa");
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
        for (lado, cabem) in [(Cego, 20), (Lado::Admissao, 18), (Segura, 18)] {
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
        let lugares = |l| (0..16).filter(|i| ORDEM[*i] == l).sum::<usize>();
        assert_eq!(LADOS.map(|(l, _)| lugares(l)), [30; 4]);
    }

    #[test]
    fn segurar_so_para_o_adiantado_enquanto_um_visivel_espera() {
        for (lado, passa) in [(Lado::Admissao, true), (Segura, false)] {
            let t = Teto::novo(lado);
            assert_eq!(encher(&t, Visible, 256 << 10, 1), 18);
            t.liberado(1);
            // Sobram 256 KB: não cabe o visível de 512, caberia o adiantado de 64.
            assert!(!pedir(&t, Visible, 512 << 10, 100));
            assert_eq!(pedir(&t, Prefetch, PEQUENO as u64, 101), passa, "{lado:?}");
            assert!(pedir(&t, Essential, PEQUENO as u64, 102));
            [2, 3].into_iter().for_each(|id| t.liberado(id));
            assert!(pedir(&t, Visible, 512 << 10, 103));
            assert!(pedir(&t, Prefetch, PEQUENO as u64, 104), "{lado:?}: ninguém mais espera");
        }
    }

    fn oferta(classe: FrukiClass, quadro: u64, depois_ms: Option<f64>) -> Oferta {
        let entrega = depois_ms.map(|ms| (0, quadro as f64 * 5e3 + ms * 1e3));
        Oferta { chave: 0, classe, quadro, pedidos: 1, adiamentos: 0, admitida: None, entrega, recusa: None }
    }

    #[test]
    fn cada_oferta_cai_num_so_estado_e_o_que_vem_depois_do_corte_nao_muda() {
        let e = |o: &Oferta| o.estado(o.prazo());
        assert_eq!(e(&oferta(Visible, 100, Some(52.4))), Estado::NoPrazo);
        assert_eq!(e(&oferta(Visible, 100, Some(52.6))), Estado::Tarde);
        assert_eq!(e(&oferta(Visible, 100, None)), Estado::Vencida);
        assert_eq!(e(&oferta(Visible, CORTE - 1, None)), Estado::AVencer);
        assert_eq!(e(&Oferta { recusa: Some(600e3), ..oferta(Visible, 100, None) }), Estado::Recusada);
        for (quadro, quer) in [(CORTE - 1, Estado::AVencer), (CORTE - 20, Estado::Vencida)] {
            for depois in [150.0, 9e3] {
                let fim = oferta(Visible, quadro, Some(depois));
                assert_eq!(e(&fim), quer);
                assert_eq!(e(&Oferta { entrega: None, recusa: fim.entrega.map(|x| x.1), ..fim }), quer);
            }
        }
        assert!(!oferta(Visible, CICLO - 1, None).pontua() && !oferta(Visible, CORTE, None).pontua());
    }

    /// Perder ou atrasar qualquer oferta nunca sobe a conta, em prazo nenhum; o
    /// p95 dos entregues, sim, melhora quando se perde o que demora.
    #[test]
    fn perder_ou_atrasar_nao_passa_por_melhora() {
        let c = |ofertas| Corrida { lado: Livre, ofertas, visto: Visto::default(), enviados: 0, lidos: 0, a_mais: 0, atrasados: 0, real: 0, imagem: Vec::new() };
        let todas: Vec<_> = (0..200).map(|i| oferta(Visible, 60 + i, Some(5.0 + (i * 37 % 120) as f64))).collect();
        let antes = PRAZOS[1].map(|p| c(todas.clone()).no_prazo(Visible, p));
        assert!(antes[1] > 30.0 && antes[1] < 60.0);
        for i in 0..todas.len() {
            for depois in [None, Some(1.0), Some(40.0), Some(5e3)] {
                let mut x = todas.clone();
                x[i].entrega = depois.and_then(|ms| x[i].entrega.map(|(q, em)| (q, em + ms * 1e3)));
                let x = c(x);
                assert_eq!(x.da_classe(Visible).count(), 200);
                PRAZOS[1].iter().zip(antes).for_each(|(p, a)| assert!(x.no_prazo(Visible, *p) <= a));
            }
        }
        let p95 = |v: &[Oferta]| pct(&v.iter().filter_map(|o| o.entrega.map(|e| e.1 - o.feita())).collect::<Vec<_>>(), 95);
        let sem_as_lentas: Vec<_> = todas.iter().map(|o| Oferta { entrega: o.entrega.filter(|e| e.1 - o.feita() < 60e3), ..o.clone() }).collect();
        assert!(p95(&sem_as_lentas) < p95(&todas) / 1.5);
        assert_eq!(c(sem_as_lentas).no_prazo(Visible, 10), antes[1]);
    }
}

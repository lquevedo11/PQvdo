//! Prova o transbordo para a memória do PC numa placa de verdade, com uma
//! textura só: uma vez sem teto, de controle, e outra com um teto que vale
//! apenas para a resposta da admissão.
//!
//! Quem decide é a `Admissao` de sempre, com as medidas reais. O [`Vigia`] só
//! anota. Sem folga no PC o envio espera, e isso não conta como prova.

use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use fruki_contrato::{Admissao, Conta, ContabilidadePc, Decisao, Epocas, FrukiClass, FrukiHostState, FrukiSpillError, Negada, Onde, Pedido, Politica, Retrato};
use fruki_d3d12::{Envios, envolver, lugar_real, medir, vivos};
use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;

use crate::enviar::{dados, desc, ler};
use crate::{conferir, placa};

const LADO: u32 = 256;
const BYTES: usize = (LADO * LADO * 4) as usize;
/// Abaixo da textura, que ocupa 256 KB.
const TETO: u64 = 64 << 10;
/// Quanto o envio pode ouvir "agora não" antes de a rota desistir.
const ESPERA: Duration = Duration::from_secs(3);
/// Para tudo: uma espera da placa pode não voltar.
const MAXIMO: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug)]
enum Fato {
    Decidiu(Decisao, Retrato),
    Recusado(Onde, i32),
    Criado(Onde),
    Desfeito,
    /// A cerca da fila de cópia passou, e o envio foi entregue.
    Copiado,
    /// A cerca da leitura passou, e os bytes conferem.
    Lido,
    Liberado,
}

struct Vigia {
    livro: Admissao,
    comeco: Instant,
    /// O recurso em prova: só ele passa por `colocar`.
    id: AtomicU64,
    fatos: Mutex<Vec<(u128, Fato)>>,
}

impl Vigia {
    fn nova(teto: Option<u64>) -> Self {
        let livro = teto.map_or_else(|| Admissao::nova(0, 0), |t| Admissao::com_teto(0, 0, t));
        Self { livro, comeco: Instant::now(), id: AtomicU64::new(0), fatos: Mutex::default() }
    }
    fn anotar(&self, f: Fato) {
        self.fatos.lock().unwrap_or_else(PoisonError::into_inner).push((self.comeco.elapsed().as_millis(), f));
    }
    fn do_recurso(&self, id: u64, f: Fato) {
        if id == self.id.load(Relaxed) {
            self.anotar(f);
        }
    }
    fn fatos(&self) -> Vec<(u128, Fato)> {
        self.fatos.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Politica for Vigia {
    fn colocar(&self, p: &Pedido, medir: &dyn Fn() -> Conta) -> Option<Onde> {
        let antes = self.livro.retrato();
        let onde = self.livro.colocar(p, medir);
        self.id.store(p.id, Relaxed);
        if let Some(d) = self.livro.decisao() {
            self.anotar(Fato::Decidiu(d, antes));
        }
        onde
    }
    fn pc(&self, medir: &dyn Fn() -> Conta) -> FrukiHostState {
        self.livro.pc(medir)
    }
    fn criado(&self, p: &Pedido, onde: Onde) {
        self.livro.criado(p, onde);
        self.do_recurso(p.id, Fato::Criado(onde));
    }
    fn recusado(&self, id: u64, onde: Onde, codigo: i32) {
        self.do_recurso(id, Fato::Recusado(onde, codigo));
    }
    fn desfeito(&self, id: u64) {
        self.livro.desfeito(id);
        self.do_recurso(id, Fato::Desfeito);
    }
    fn liberado(&self, id: u64) {
        self.livro.liberado(id);
        self.do_recurso(id, Fato::Liberado);
    }
    fn enviado(&self, a: &Epocas, b: &Epocas) {
        self.livro.enviado(a, b);
    }
}

enum Fim {
    Provado,
    /// A política mandou esperar, com o motivo. Certo, mas não prova nada.
    Adiado(String),
}

fn kb(b: u64) -> u64 {
    b >> 10
}

fn conta(c: &Conta) -> String {
    let pc = c.pc.map_or("RAM e commit sem medida".to_owned(), |h| {
        format!("RAM livre {} de {}, commit livre {} de {}", kb(h.physical_free), kb(h.physical_total), kb(h.commit_free), kb(h.commit_limit))
    });
    format!("DXGI local {} de {}, não local {} de {}, {pc} (KB)", kb(c.usado), kb(c.orcamento), kb(c.usado_pc), kb(c.orcamento_pc))
}

fn retrato(r: &Retrato) -> String {
    format!(
        "{} na placa, {} no PC, reserva pendente no PC {} bytes, {} confirmados, watermark {}",
        r.na_placa, r.no_pc, r.reservado_pc, r.confirmados_pc, r.watermark_pc
    )
}

fn contabilidade_pc(c: &ContabilidadePc) -> String {
    format!("nativos PC vivos {}, bytes lógicos alinhados {} (saturado: {}, sem tamanho: {}); spill {} reservas / {} bytes; folga conservadora {:?}, idade amostra spill aceita {:?} ms; não é residência DXGI",
        c.nativos_vivos, c.bytes_nativos_alinhados, c.bytes_nativos_saturados, c.nativos_sem_tamanho,
        c.reservas_spill, c.bytes_spill, c.folga_conservadora, c.idade_spill_ms)
}

/// Por que a memória do PC não recebeu.
fn sem_pc(d: &Decisao) -> String {
    match d.pc {
        None if d.conta.unificada => "esta placa usa a própria memória do PC, e transbordar não existe".to_owned(),
        None => "a memória do PC não foi tentada".to_owned(),
        Some(Err(FrukiSpillError::Unknown)) => "a memória do PC está sem medida válida".to_owned(),
        Some(Err(FrukiSpillError::Pressure)) => format!("a memória do PC está sob pressão ({:?})", d.estado_pc),
        Some(Err(FrukiSpillError::Insufficient)) => {
            format!("folga no PC de {} KB para {} KB", kb(d.folga_pc.unwrap_or(0)), kb(d.pedido.bytes))
        }
        Some(outro) => format!("{outro:?}"),
    }
}

fn motivo(d: &Decisao) -> String {
    let real = d.folga_placa.map_or("sem orçamento medido".to_owned(), |f| format!("folga real de {} KB", kb(f)));
    match d.placa {
        Ok(()) => format!("coube na placa ({real})"),
        Err(Negada::Teto) => format!("teto artificial ({real})"),
        Err(Negada::Livro(e)) => format!("recusa do livro, sem teto: {e:?} ({real})"),
    }
}

fn certo(c: bool, o: &str) -> Result<(), String> {
    if c { Ok(()) } else { Err(o.to_owned()) }
}

fn par(l: LUID) -> (i32, u32) {
    (l.HighPart, l.LowPart)
}

fn rota(nome: &str, teto: Option<u64>) -> Result<Fim, String> {
    let diz = |o: &str, t: &str| println!("[{nome}] {o}: {t}");
    let do_driver = |e: windows::core::Error| format!("falha do driver: {e}");
    diz("teto artificial", &teto.map_or("nenhum".to_owned(), |t| format!("{t} bytes por pedido, só na admissão")));
    let v = Arc::new(Vigia::nova(teto));
    let disp = envolver(placa::dispositivo()?, Box::new(v.clone())).map_err(do_driver)?;
    let agora = || medir(&disp).ok_or("a placa não se deixa consultar");
    let (antes, luid) = agora()?;
    // SAFETY: consulta.
    let do_disp = unsafe { disp.GetAdapterLuid() };
    certo(par(luid) == par(do_disp) && placa::luid().map(par) == Some(par(luid)), "as consultas DXGI são de outra placa")?;
    diz("LUID", &format!("{:08x}:{:08x} na placa escolhida, no dispositivo e nas consultas", luid.HighPart, luid.LowPart));
    diz("antes", &conta(&antes));
    diz("antes", &retrato(&v.livro.retrato()));

    let mut e = Envios::novo(&disp, 2 * BYTES as u64, BYTES as u64, 1).map_err(do_driver)?;
    let d = desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, LADO.into(), LADO, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM);
    e.pedir(1, FrukiClass::Visible, d, dados(1, BYTES)).map_err(|(x, _)| format!("pedido: {x:?}"))?;
    let comeco = Instant::now();
    let mut veio = None;
    while veio.is_none() && comeco.elapsed() < ESPERA {
        veio = e.quadro().map_err(do_driver)?.entregas.pop();
        std::thread::sleep(Duration::from_millis(5));
    }

    let fatos = v.fatos();
    let decisoes: Vec<_> = fatos.iter().filter_map(|(_, f)| if let Fato::Decidiu(d, r) = f { Some((d, r)) } else { None }).collect();
    let &(dec, livro_antes) = decisoes.last().ok_or("a admissão não foi consultada")?;
    let adiados = decisoes.iter().filter(|(d, _)| d.onde.is_none()).count();
    diz("pedido", &format!("textura de {} bytes, classe {:?}, envio da própria Fruki", dec.pedido.bytes, dec.pedido.classe));
    diz("medida da decisão", &conta(&dec.conta));
    diz("placa", &motivo(dec));
    let folga_pc = dec.folga_pc.map_or_else(|e| format!("{e:?}"), |f| format!("{} KB", kb(f)));
    diz("PC", &format!("{:?}, folga {folga_pc}, reserva {}", dec.estado_pc, dec.pc.map_or("não tentada".to_owned(), |r| format!("{r:?}"))));
    diz("contabilidade PC", &contabilidade_pc(&v.livro.contabilidade_pc()));
    diz("política", &format!("{}; adiou {adiados} vezes", dec.onde.map_or("agora não".to_owned(), |o| format!("{o:?}"))));
    let recusas: Vec<_> = fatos.iter().filter_map(|(_, f)| if let Fato::Recusado(o, c) = f { Some(format!("{o:?} {c:#010x}")) } else { None }).collect();
    diz("driver", &if recusas.is_empty() { "não recusou nada".to_owned() } else { format!("recusou {}", recusas.join(", ")) });
    certo(recusas.is_empty(), &format!("falha do driver ao criar: {}", recusas.join(", ")))?;
    certo(teto.is_none_or(|t| dec.pedido.bytes > t), "o teto não ficou abaixo do pedido")?;

    let Some(x) = veio else {
        certo(dec.onde.is_none(), "criado, mas a cópia não terminou a tempo")?;
        let r = v.livro.retrato();
        diz("depois", &retrato(&r));
        drop((e, disp));
        certo(r.reservado_pc == 0 && r.confirmados_pc == 0 && v.livro.vivos() == 0 && vivos() == 0 && v.livro.contabilidade_pc().nativos_vivos == 0, "adiou e deixou sobra")?;
        return Ok(Fim::Adiado(format!("{}; {}", motivo(dec), sem_pc(dec))));
    };
    let r = x.recurso.map_err(do_driver)?;
    v.anotar(Fato::Copiado);
    let no_pc = teto.is_some();
    let quer = if no_pc { Onde::Pc } else { Onde::Placa };
    certo(dec.onde == Some(quer) && if no_pc { dec.placa == Err(Negada::Teto) && dec.pc == Some(Ok(())) } else { dec.placa.is_ok() && dec.pc.is_none() }, "a decisão não foi a esperada")?;
    certo(livro_antes.reservado_pc == 0, "já havia reserva antes")?;

    // O que o sistema diz do recurso, e não o que a política pediu.
    let lugar = lugar_real(&r).ok_or("o sistema não diz onde o recurso está")?;
    diz("criado", &format!("o sistema responde heap tipo {}, memória {}", lugar.Type.0, lugar.MemoryPoolPreference.0));
    let la = lugar.Type == D3D12_HEAP_TYPE_CUSTOM && lugar.MemoryPoolPreference == D3D12_MEMORY_POOL_L0;
    certo(if no_pc { la } else { lugar.Type == D3D12_HEAP_TYPE_DEFAULT }, "o recurso não está onde devia")?;

    // Passa do intervalo do guarda, para a admissão medir de novo já com o
    // recurso lá: a reserva não pode cair.
    std::thread::sleep(Duration::from_millis(300));
    v.livro.pc(&|| medir(&disp).map_or_else(Conta::default, |m| m.0));
    let reserva = if no_pc { dec.pedido.bytes.next_multiple_of(64 << 10) } else { 0 };
    let com = v.livro.retrato();
    diz("com o recurso", &conta(&agora()?.0));
    diz("com o recurso", &retrato(&com));
    let lidos = ler(&disp, &r).map_err(do_driver)?;
    certo(lidos == dados(1, BYTES), "a leitura voltou diferente")?;
    v.anotar(Fato::Lido);
    let esperado = Retrato { na_placa: usize::from(!no_pc), no_pc: usize::from(no_pc), reservado_pc: reserva, confirmados_pc: no_pc.into(), watermark_pc: 0 };
    certo(com == esperado && v.livro.retrato() == esperado, "a reserva não durou até a liberação")?;
    diz("leitura", &format!("{BYTES} bytes idênticos, com as cercas da cópia e da leitura concluídas"));

    drop(r);
    let fim = v.livro.retrato();
    diz("depois", &conta(&agora()?.0));
    diz("depois", &retrato(&fim));
    certo(fim == Retrato { na_placa: 0, no_pc: 0, reservado_pc: 0, ..esperado }, "a liberação não zerou os livros")?;
    let fatos = v.fatos();
    let ordem: Vec<_> = fatos.iter().filter(|(_, f)| !matches!(f, Fato::Decidiu(d, _) if d.onde.is_none())).collect();
    diz("ordem", &ordem.iter().map(|(ms, f)| format!("{} {ms} ms", if let Fato::Decidiu(..) = f { "Decidiu".to_owned() } else { format!("{f:?}") })).collect::<Vec<_>>().join(", "));
    certo(
        matches!(ordem[..], [(_, Fato::Decidiu(..)), (_, Fato::Criado(o)), (_, Fato::Copiado), (_, Fato::Lido), (_, Fato::Liberado)] if *o == quer),
        "fora de ordem",
    )?;
    drop((e, disp));
    let pc_fim = v.livro.contabilidade_pc();
    diz("PC após soltar envios", &contabilidade_pc(&pc_fim));
    certo(vivos() == 0 && v.livro.vivos() == 0 && pc_fim.nativos_vivos == 0, "sobrou recurso vivo")?;
    Ok(Fim::Provado)
}

pub fn rodar() -> ExitCode {
    conferir::limite(MAXIMO);
    for (nome, teto) in [("sem teto", None), ("com teto", Some(TETO))] {
        match rota(nome, teto) {
            Ok(Fim::Provado) => println!("[{nome}] certo"),
            Ok(Fim::Adiado(m)) => {
                println!("[{nome}] adiado pela política, sem falha do driver");
                println!("NÃO PROVADO: {m}");
                return ExitCode::from(3);
            }
            Err(e) => return conferir::sair(Err(format!("{nome}: {e}"))),
        }
    }
    println!("transbordo: reservado, criado no PC, lido idêntico e liberado depois das cercas");
    conferir::sair(Ok(()))
}

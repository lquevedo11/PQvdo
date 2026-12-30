use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use fruki_core::fruki_memory::{
    FrukiBudget, FrukiClass, FrukiFences, FrukiHostGuard, FrukiHostState, FrukiMemory, FrukiMemoryError, FrukiRequest, FrukiResourceId,
};

use fruki_core::fruki_spill::FrukiSpillError;

use crate::transbordo::Transbordo;
use crate::{Conta, Onde, Pedido, Politica};

/// Entre duas medidas. O livro da `fruki-core` já desconta o que nasce no meio.
const MEDIR_A_CADA_MS: u64 = 10;
/// O intervalo que o `FrukiHostGuard` aceita entre duas amostras do PC.
const PC_A_CADA_MS: u64 = 250;
/// O alinhamento padrão de um recurso do D3D12.
const ALINHAMENTO: u64 = 64 << 10;

/// Por que um pedido não coube na placa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Negada {
    /// O teto de diagnóstico de [`Admissao::com_teto`]. O orçamento real nem
    /// foi consultado para isto.
    Teto,
    Livro(FrukiMemoryError),
}

/// A última resposta de `colocar`, com tudo o que levou a ela.
#[derive(Clone, Copy, Debug)]
pub struct Decisao {
    pub pedido: Pedido,
    /// A medida do sistema que valeu, sem teto nenhum nela.
    pub conta: Conta,
    pub teto: Option<u64>,
    /// O que o livro ainda aceitaria na placa antes deste pedido, só pelo
    /// orçamento real.
    pub folga_placa: Option<u64>,
    pub folga_pc: Result<u64, FrukiSpillError>,
    pub estado_pc: FrukiHostState,
    pub placa: Result<(), Negada>,
    /// `None` se a memória do PC nem foi tentada.
    pub pc: Option<Result<(), FrukiSpillError>>,
    /// `None` é "agora não".
    pub onde: Option<Onde>,
}

/// O que os livros contam num instante.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Retrato {
    pub na_placa: usize,
    pub no_pc: usize,
    /// Bytes do PC reservados e ainda não liberados.
    pub reservado_pc: u64,
    /// Quantos já nasceram no PC com reserva, desde o começo.
    pub confirmados_pc: u64,
    pub watermark_pc: u64,
}

/// Contabilidade lógica do PC separada da última amostra física do sistema.
/// As quantidades de recursos em Retrato/vivos continuam só os livros de
/// admissão, não um inventário de todos os objetos D3D12.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContabilidadePc {
    pub ultima_medida: Option<Conta>,
    pub idade_ms: Option<u64>,
    /// A amostra efetivamente aceita pelo livro de spill, separada da última
    /// consulta porque duas leituras podem chegar no mesmo milissegundo.
    pub amostra_spill: Option<Conta>,
    pub idade_spill_ms: Option<u64>,
    pub estado_pc: FrukiHostState,
    /// Headroom para spill após suas reservas e dívida lógica nativa.
    pub folga_conservadora: Result<u64, FrukiSpillError>,
    pub reservas_spill: usize,
    pub bytes_spill: u64,
    pub nativos_vivos: usize,
    /// Tamanhos de alocação alinhados, NÃO bytes fisicamente residentes.
    pub bytes_nativos_alinhados: u64,
    pub bytes_nativos_saturados: bool,
    pub nativos_sem_tamanho: usize,
}

/// Liga os livros de memória da `fruki-core` às chamadas do runtime: o que não
/// cabe no orçamento da placa nasce na memória do PC, com a mesma imagem, se lá
/// houver folga medida e reservada.
///
/// Sem folga em lugar nenhum, o que é do programa vai para a placa assim mesmo,
/// e o Windows se vira como sem a Fruki; só o que é nosso espera.
///
/// O que o programa cria à força (alvos, blocos) entra no livro quando cabe;
/// quando não cabe existe do mesmo jeito, e aparece na próxima medida.
pub struct Admissao {
    dentro: Mutex<Dentro>,
    essencial: u64,
    externa: u64,
    teto: Option<u64>,
}

struct Dentro {
    /// Aqui dentro para só se ler a hora com a trava na mão: lida antes, quem
    /// esperou por ela chega com uma hora mais velha que a última medida.
    comeco: Instant,
    livro: FrukiMemory,
    transbordo: Transbordo,
    pc: FrukiHostGuard,
    conta: Conta,
    decisao: Option<Decisao>,
    epoca: u64,
    medido_em: Option<u64>,
    /// Local budget validity of the most recent observation. Retain the book
    /// and its allocations across loss of telemetry, not its admission credit.
    local_valida: bool,
    teve_medida_placa: bool,
    perda_desde: Option<u64>,
    /// Do número do runtime para o do livro.
    ids: HashMap<u64, FrukiResourceId>,
}

impl Dentro {
    fn agora(&self) -> u64 {
        self.comeco.elapsed().as_millis() as u64
    }

    fn medir(&mut self, agora: u64, essencial: u64, externa: u64, medir: &dyn Fn() -> Conta) {
        // Antes da medida: o que for confirmado depois não pode contar como visto.
        let accounted_through = self.livro.committed_sequence();
        let c = medir();
        self.epoca += 1;
        self.medido_em = Some(agora);
        self.conta = c;
        self.pc.observe(agora, c.pc);
        self.transbordo.medir(agora, &c);
        // Keep the last valid snapshot for accounting outstanding objects;
        // do not use it for a fresh reservation when measurement failed.
        self.local_valida = self.livro.update_budget(FrukiBudget {
            epoch: self.epoca,
            limit_bytes: c.orcamento,
            usage_bytes: c.usado,
            accounted_through,
            external_reserve_bytes: externa,
            essential_reserve_bytes: essencial,
        }).is_ok();
        if self.local_valida {
            self.teve_medida_placa = true;
            self.perda_desde = None;
        } else if self.teve_medida_placa {
            self.perda_desde.get_or_insert(agora);
        }
    }

    fn folga_placa(&self, classe: FrukiClass) -> Option<u64> {
        if self.local_valida { self.livro.headroom(classe) } else { None }
    }

    fn reservar(&mut self, p: &Pedido, class: FrukiClass, agora: u64) -> Result<(), FrukiMemoryError> {
        if !self.local_valida {
            return Err(FrukiMemoryError::BudgetUnknown);
        }
        let pedido = FrukiRequest { bytes: p.bytes, alignment: ALINHAMENTO, class };
        let id = self.livro.reserve(pedido, self.pc.state(agora))?;
        self.ids.insert(p.id, id);
        Ok(())
    }
}

impl Admissao {
    /// `essencial` fica guardado para o que não pode sair da placa; `externa`,
    /// para quem usa a placa por fora do runtime.
    pub fn nova(essencial: u64, externa: u64) -> Self {
        let dentro = Dentro {
            comeco: Instant::now(),
            livro: FrukiMemory::default(),
            transbordo: Transbordo::default(),
            pc: FrukiHostGuard::default(),
            conta: Conta::default(),
            decisao: None,
            epoca: 0,
            medido_em: None,
            local_valida: false,
            teve_medida_placa: false,
            perda_desde: None,
            ids: HashMap::new(),
        };
        Self { dentro: Mutex::new(dentro), essencial, externa, teto: None }
    }

    /// Só para diagnóstico: um pedido com mais de `teto` bytes conta como se
    /// não coubesse na placa. Nada mais muda: as medidas do sistema seguem as
    /// reais, e o PC só recebe pelas regras de sempre.
    pub fn com_teto(essencial: u64, externa: u64, teto: u64) -> Self {
        Self { teto: Some(teto), ..Self::nova(essencial, externa) }
    }

    pub fn decisao(&self) -> Option<Decisao> {
        self.dentro().decisao
    }

    pub fn retrato(&self) -> Retrato {
        let d = self.dentro();
        Retrato {
            na_placa: d.livro.live_count(),
            no_pc: d.transbordo.vivos(),
            reservado_pc: d.transbordo.reservado(),
            confirmados_pc: d.transbordo.confirmados(),
            watermark_pc: d.transbordo.watermark(),
        }
    }

    pub fn contabilidade_pc(&self) -> ContabilidadePc {
        let d = self.dentro();
        let agora = d.agora();
        let estado_pc = d.pc.state(agora);
        ContabilidadePc {
            ultima_medida: d.medido_em.map(|_| d.conta),
            idade_ms: d.medido_em.map(|em| agora.saturating_sub(em)),
            amostra_spill: d.transbordo.amostra_aceita().map(|(_, c)| c),
            idade_spill_ms: d.transbordo.amostra_aceita().map(|(em, _)| agora.saturating_sub(em)),
            estado_pc,
            folga_conservadora: d.transbordo.folga(agora, estado_pc),
            reservas_spill: d.transbordo.vivos(),
            bytes_spill: d.transbordo.reservado(),
            nativos_vivos: d.transbordo.nativos(),
            bytes_nativos_alinhados: d.transbordo.bytes_nativos(),
            bytes_nativos_saturados: d.transbordo.bytes_nativos_saturados(),
            nativos_sem_tamanho: d.transbordo.nativos_sem_tamanho(),
        }
    }

    /// Quantos recursos os livros contam agora, na placa e no PC.
    pub fn vivos(&self) -> usize {
        let d = self.dentro();
        d.livro.live_count() + d.transbordo.vivos()
    }

    fn dentro(&self) -> std::sync::MutexGuard<'_, Dentro> {
        self.dentro.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Politica for Admissao {
    fn colocar(&self, p: &Pedido, medir: &dyn Fn() -> Conta) -> Option<Onde> {
        let d = &mut *self.dentro();
        let agora = d.agora();
        let velha = d.medido_em.is_none_or(|em| agora - em >= MEDIR_A_CADA_MS);
        if velha {
            d.medir(agora, self.essencial, self.externa, medir);
        }
        let acima = self.teto.is_some_and(|t| p.bytes > t);
        let mut folga_placa = d.folga_placa(p.classe);
        let mut r = if acima { Err(FrukiMemoryError::BudgetExceeded) } else { d.reservar(p, p.classe, agora) };
        if r == Err(FrukiMemoryError::BudgetExceeded) && !velha {
            // Pode ter sido solta memória desde a última medida.
            d.medir(agora, self.essencial, self.externa, medir);
            folga_placa = d.folga_placa(p.classe);
            if !acima {
                r = d.reservar(p, p.classe, agora);
            }
        }
        let estado_pc = d.pc.state(agora);
        let folga_pc = d.transbordo.folga(agora, estado_pc);
        // Adiantar trabalho não vale tirar o lugar de ninguém, em lado nenhum.
        let adiantado = p.classe == FrukiClass::Prefetch;
        let cheia = r == Err(FrukiMemoryError::BudgetExceeded);
        let perda_transitoria = d.perda_desde.is_some_and(|em| agora.saturating_sub(em) < PC_A_CADA_MS);
        let tenta = cheia && d.local_valida && !d.conta.unificada && !adiantado;
        let pc = tenta.then(|| d.transbordo.reservar(p.id, p.bytes, ALINHAMENTO, agora, estado_pc));
        let onde = match (r, pc) {
            (Ok(()), _) => Some(Onde::Placa),
            (_, Some(Ok(()))) => Some(Onde::Pc),
            // A driver that never reports a budget retains the compatibility
            // fallback. If a valid budget disappears, briefly defer our own
            // optional visible work. After one host-sampling interval, native
            // visible allocation without ledger credit is preferable to an
            // indefinite wait. Prefetch still waits for a valid reading.
            _ if p.adiavel && (adiantado || (cheia || perda_transitoria) && p.classe != FrukiClass::Essential) => None,
            _ => Some(Onde::Placa),
        };
        let placa = r.map_err(|e| if acima { Negada::Teto } else { Negada::Livro(e) });
        d.decisao = Some(Decisao { pedido: *p, conta: d.conta, teto: self.teto, folga_placa, folga_pc, estado_pc, placa, pc, onde });
        onde
    }

    fn pc(&self, medir: &dyn Fn() -> Conta) -> FrukiHostState {
        let d = &mut *self.dentro();
        let agora = d.agora();
        if d.medido_em.is_none_or(|em| agora - em >= PC_A_CADA_MS) {
            d.medir(agora, self.essencial, self.externa, medir);
        }
        d.pc.state(agora)
    }

    fn criado(&self, p: &Pedido, onde: Onde) {
        let d = &mut *self.dentro();
        if onde == Onde::Pc {
            d.transbordo.criado(p.id, p.bytes, ALINHAMENTO);
            return;
        }
        // O sistema pode ter recusado o PC que reservamos.
        d.transbordo.desfeito(p.id);
        let agora = d.agora();
        if !d.ids.contains_key(&p.id) && d.reservar(p, FrukiClass::Essential, agora).is_err() {
            return;
        }
        let certo = d.livro.commit(d.ids[&p.id]);
        debug_assert!(certo.is_ok(), "{certo:?}");
    }

    fn desfeito(&self, id: u64) {
        let d = &mut *self.dentro();
        d.transbordo.desfeito(id);
        if let Some(id) = d.ids.remove(&id) {
            let certo = d.livro.cancel(id);
            debug_assert!(certo.is_ok(), "{certo:?}");
        }
    }

    fn liberado(&self, id: u64) {
        let d = &mut *self.dentro();
        d.transbordo.liberado(id);
        let Some(id) = d.ids.remove(&id) else { return };
        // A memória já voltou, e o D3D12 só deixa o programa soltar o que a
        // placa terminou de usar: as três etapas do livro valem de uma vez.
        let certo = d.livro.retire(id).map(|()| d.livro.collect_releasable(FrukiFences::default())).and_then(|prontos| {
            debug_assert_eq!(prontos, [id]);
            d.livro.confirm_release(id)
        });
        debug_assert!(certo.is_ok(), "{certo:?}");
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::Uso;
    use fruki_core::fruki_memory::FrukiHostMemory;
    use std::cell::Cell;

    const MIB: u64 = 1 << 20;

    fn conta(usado_mib: u64) -> Conta {
        let pc = FrukiHostMemory { physical_total: 16384 * MIB, physical_free: 8192 * MIB, commit_limit: 32768 * MIB, commit_free: 16384 * MIB };
        Conta { orcamento: 5120 * MIB, usado: usado_mib * MIB, orcamento_pc: 16384 * MIB, pc: Some(pc), ..Default::default() }
    }
    fn textura(id: u64, mib: u64) -> Pedido {
        Pedido { id, bytes: mib * MIB, uso: Uso::Textura, classe: FrukiClass::Visible, adiavel: false }
    }

    #[test]
    fn enche_a_placa_transborda_para_o_pc_e_volta() {
        let a = Admissao::nova(256 * MIB, 0);
        let usado = Cell::new(1024);
        let medir = || conta(usado.get());
        let mut na_placa = Vec::new();
        for id in 1..=100 {
            let onde = a.colocar(&textura(id, 100), &medir).unwrap();
            if onde == Onde::Placa {
                usado.set(usado.get() + 100);
                na_placa.push(id);
            }
            a.criado(&textura(id, 100), onde);
        }
        // 5120 menos a margem (320), o essencial (256) e o usado (1024).
        assert_eq!(na_placa, (1..=35).collect::<Vec<_>>());
        assert_eq!(a.vivos(), 100, "35 na placa e 65 no PC");
        for id in 1..=100 {
            a.liberado(id);
        }
        assert_eq!(a.vivos(), 0);
        usado.set(1024);
        assert_eq!(a.colocar(&textura(101, 100), &medir), Some(Onde::Placa));
        a.desfeito(101);
        assert_eq!(a.vivos(), 0);
    }

    #[test]
    fn mede_de_novo_antes_de_mandar_para_o_pc() {
        let a = Admissao::nova(0, 0);
        let usado = Cell::new(5000);
        assert_eq!(a.colocar(&textura(1, 100), &|| conta(usado.get())), Some(Onde::Pc));
        usado.set(1000);
        assert_eq!(a.colocar(&textura(2, 100), &|| conta(usado.get())), Some(Onde::Placa));
    }

    #[test]
    fn sem_vantagem_ou_sem_numero_fica_na_placa() {
        let cheio = conta(5000);
        let host = cheio.pc.unwrap();
        for c in [
            Conta { unificada: true, ..cheio },
            Conta { orcamento: 0, ..cheio },
            // Sem um dos números do PC, ou com qualquer um deles apertado.
            Conta { pc: None, ..cheio },
            Conta { orcamento_pc: 0, ..cheio },
            Conta { usado_pc: 16300 * MIB, ..cheio },
            Conta { pc: Some(FrukiHostMemory { physical_free: 100 * MIB, ..host }), ..cheio },
            Conta { pc: Some(FrukiHostMemory { commit_free: 100 * MIB, ..host }), ..cheio },
        ] {
            let a = Admissao::nova(0, 0);
            // O programa segue com a placa; só o que é nosso espera.
            assert_eq!(a.colocar(&textura(1, 100), &|| c), Some(Onde::Placa), "{c:?}");
            let nosso = Pedido { adiavel: true, ..textura(2, 100) };
            let espera = c.orcamento != 0;
            assert_eq!(a.colocar(&nosso, &|| c), (!espera).then_some(Onde::Placa), "{c:?}");
            let essencial = Pedido { classe: FrukiClass::Essential, ..nosso };
            assert_eq!(a.colocar(&essencial, &|| c), Some(Onde::Placa), "{c:?}");
            assert_eq!(a.vivos(), 0);
        }
    }

    #[test]
    fn o_que_nasce_a_forca_entra_na_conta_quando_cabe() {
        let a = Admissao::nova(0, 0);
        let alvo = |id, mib| Pedido { id, bytes: mib * MIB, uso: Uso::Alvo, classe: FrukiClass::Visible, adiavel: false };
        // Antes de qualquer medida não há livro, e nada quebra.
        a.criado(&alvo(1, 10), Onde::Placa);
        a.liberado(1);
        a.colocar(&textura(2, 1), &|| conta(1024));
        a.criado(&textura(2, 1), Onde::Placa);
        a.criado(&alvo(3, 3000), Onde::Placa);
        assert_eq!(a.vivos(), 2);
        assert_eq!(a.colocar(&textura(4, 1000), &|| conta(1024 + 3001)), Some(Onde::Pc), "o alvo já ocupa o lugar");
    }

    #[test]
    fn adiantado_espera_e_nao_ocupa_o_livro() {
        let a = Admissao::nova(0, 0);
        let usado = Cell::new(5000);
        let medir = || conta(usado.get());
        let antes = |id, mib| Pedido { classe: FrukiClass::Prefetch, adiavel: true, ..textura(id, mib) };
        assert_eq!(a.colocar(&antes(1, 100), &medir), None);
        assert_eq!(a.vivos(), 0);
        // O mesmo tamanho, visível, tem para onde ir.
        assert_eq!(a.colocar(&textura(2, 100), &medir), Some(Onde::Pc));
        a.desfeito(2);
        usado.set(1000);
        assert_eq!(a.colocar(&antes(3, 100), &medir), Some(Onde::Placa));
        a.criado(&antes(3, 100), Onde::Placa);
        assert_eq!(a.vivos(), 1);
    }

    #[test]
    fn o_estado_do_pc_vem_de_uma_medida() {
        let falta = |c: Conta| Conta { pc: c.pc.map(|p| FrukiHostMemory { physical_free: 100 * MIB, ..p }), ..c };
        assert_eq!(Admissao::nova(0, 0).pc(&|| conta(0)), FrukiHostState::Healthy);
        assert_eq!(Admissao::nova(0, 0).pc(&|| falta(conta(0))), FrukiHostState::Constrained);
        assert_eq!(Admissao::nova(0, 0).pc(&|| Conta { pc: None, ..conta(0) }), FrukiHostState::Unknown);
    }

    /// Uma conta com a placa cheia e tantos MB já tirados do PC.
    fn no_pc(mib: u64) -> Conta {
        let c = conta(5000);
        let h = c.pc.unwrap();
        let pc = FrukiHostMemory { physical_free: h.physical_free - mib * MIB, commit_free: h.commit_free - mib * MIB, ..h };
        Conta { usado_pc: mib * MIB, pc: Some(pc), ..c }
    }

    #[test]
    fn alocacao_nativa_pc_nao_pode_reutilizar_a_folga_da_mesma_amostra() {
        let a = Admissao::com_teto(0, 0, 0);
        let c = no_pc(0);
        assert_eq!(a.pc(&|| c), FrukiHostState::Healthy);
        // O upload que o programa já conseguiu criar não passou por colocar.
        // A amostra continua igual; 7424 MiB úteis menos 7000 = 424 MiB.
        let nativo = Pedido { id: 1, bytes: 7000 * MIB, uso: Uso::Buffer, classe: FrukiClass::Visible, adiavel: false };
        a.criado(&nativo, Onde::Pc);
        let info = a.contabilidade_pc();
        assert_eq!(info.ultima_medida, Some(c));
        assert_eq!(info.amostra_spill, Some(c));
        assert_eq!((info.nativos_vivos, info.bytes_nativos_alinhados, info.bytes_spill), (1, 7000 * MIB, 0));
        assert_eq!(info.folga_conservadora, Ok(424 * MIB));
        let opcional = Pedido { adiavel: true, ..textura(2, 512) };
        assert_eq!(a.colocar(&opcional, &|| c), None, "upload nativo não pode dar crédito de novo na mesma amostra");
        a.liberado(nativo.id);
        assert_eq!(a.contabilidade_pc().bytes_nativos_alinhados, 0);
        assert_eq!(a.colocar(&opcional, &|| c), Some(Onde::Pc));
        a.desfeito(opcional.id);
        assert_eq!(a.vivos(), 0);
    }

    #[test]
    fn o_transbordo_reserva_e_para_na_folga_do_pc() {
        // 8192 livres menos 768 de margem: cabem 74 de 100, com a medida parada.
        let a = Admissao::nova(0, 0);
        let onde: Vec<_> = (1..=100).map(|id| a.colocar(&textura(id, 100), &|| no_pc(0)).unwrap()).collect();
        assert_eq!(onde.iter().filter(|o| **o == Onde::Pc).count(), 74);
        assert!(onde[..74].iter().all(|o| *o == Onde::Pc));
        // O sistema recusou um lá: a reserva volta, e outro cabe.
        a.criado(&textura(1, 100), Onde::Placa);
        assert_eq!(a.colocar(&textura(200, 100), &|| no_pc(0)), Some(Onde::Pc));
        assert_eq!(a.colocar(&textura(201, 100), &|| no_pc(0)), Some(Onde::Placa));
        a.desfeito(200);
        assert_eq!(a.colocar(&textura(202, 100), &|| no_pc(0)), Some(Onde::Pc));
    }

    #[test]
    fn saindo_de_um_aperto_o_pc_ainda_nao_recebe() {
        let a = Admissao::nova(0, 0);
        let bom = no_pc(0);
        let ruim = Conta { pc: Some(FrukiHostMemory { physical_free: 100 * MIB, ..bom.pc.unwrap() }), ..bom };
        assert_eq!(a.colocar(&textura(1, 1), &|| ruim), Some(Onde::Placa));
        std::thread::sleep(std::time::Duration::from_millis(PC_A_CADA_MS + 10));
        // Há folga, mas o guarda ainda não a deu por estável.
        assert_eq!(a.colocar(&textura(2, 1), &|| bom), Some(Onde::Placa));
        let d = a.dentro();
        assert_eq!(d.pc.state(d.agora()), FrukiHostState::Recovering);
    }

    #[test]
    fn a_reserva_conta_ate_o_recurso_ser_liberado() {
        let mut t = Transbordo::default();
        t.medir(250, &no_pc(0));
        t.reservar(1, 100 * MIB, ALINHAMENTO, 250, FrukiHostState::Healthy).unwrap();
        t.criado(1, 100 * MIB, ALINHAMENTO);
        t.criado(9, MIB, ALINHAMENTO); // buffer de envio, sem reserva
        // Os três contadores caem o tanto certo, ou muito mais: podia ser outro.
        for (i, mib) in [100, 3000, 0].into_iter().enumerate() {
            t.medir(500 + 250 * i as u64, &no_pc(mib));
            assert_eq!(t.reservado(), 100 * MIB, "{mib}");
        }
        // Uma medida perdida não dá crédito nem esquece o que já se sabia.
        t.medir(1250, &Conta { pc: None, ..no_pc(0) });
        assert_eq!(t.reservar(2, MIB, ALINHAMENTO, 1250, FrukiHostState::Healthy), Err(FrukiSpillError::Unknown));
        assert_eq!(t.reservado(), 100 * MIB);
        t.medir(1500, &no_pc(0));
        assert!(t.reservar(2, MIB, ALINHAMENTO, 1500, FrukiHostState::Unknown).is_err());
        t.liberado(9);
        t.liberado(1);
        assert_eq!((t.vivos(), t.reservado()), (0, 0));
    }

    #[test]
    fn o_teto_so_muda_a_resposta_da_placa() {
        let livre = Conta { usado: 1000 * MIB, ..no_pc(0) };
        let nosso = Pedido { adiavel: true, ..textura(1, 1) };
        // O controle: sem teto, na placa, e o PC nem é tentado.
        let a = Admissao::nova(0, 0);
        assert_eq!(a.colocar(&nosso, &|| livre), Some(Onde::Placa));
        let sem = a.decisao().unwrap();
        assert_eq!((sem.placa, sem.pc, sem.teto, sem.conta), (Ok(()), None, None, livre));

        // Um pedido do tamanho exato do teto ainda cabe.
        assert_eq!(Admissao::com_teto(0, 0, MIB).colocar(&nosso, &|| livre), Some(Onde::Placa));
        let a = Admissao::com_teto(0, 0, MIB - 1);
        assert_eq!(a.colocar(&nosso, &|| livre), Some(Onde::Pc));
        let com = a.decisao().unwrap();
        assert_eq!((com.placa, com.pc, com.teto), (Err(Negada::Teto), Some(Ok(())), Some(MIB - 1)));
        // As medidas e a folga real são as mesmas do controle.
        assert_eq!((com.conta, com.folga_placa, com.folga_pc), (sem.conta, sem.folga_placa, sem.folga_pc));
        let r = |no_pc, reservado_pc, confirmados_pc| Retrato { na_placa: 0, no_pc, reservado_pc, confirmados_pc, watermark_pc: 0 };
        assert_eq!(a.retrato(), r(1, MIB, 0));
        a.criado(&nosso, Onde::Pc);
        assert_eq!(a.retrato(), r(1, MIB, 1));
        a.liberado(1);
        assert_eq!(a.retrato(), r(0, 0, 1));

        // Sem folga ou sem medida o teto não inventa lugar: o nosso espera.
        let host = livre.pc.unwrap();
        let sem_ram = Conta { pc: Some(FrukiHostMemory { physical_free: 100 * MIB, ..host }), ..livre };
        for (c, pc) in [
            (sem_ram, Some(Err(FrukiSpillError::Pressure))),
            (Conta { pc: None, ..livre }, Some(Err(FrukiSpillError::Unknown))),
            (Conta { usado_pc: 16384 * MIB, ..livre }, Some(Err(FrukiSpillError::Insufficient))),
            (Conta { unificada: true, ..livre }, None),
        ] {
            let a = Admissao::com_teto(0, 0, 0);
            assert_eq!(a.colocar(&nosso, &|| c), None, "{c:?}");
            let d = a.decisao().unwrap();
            assert_eq!((d.placa, d.pc, a.retrato()), (Err(Negada::Teto), pc, r(0, 0, 0)), "{c:?}");
        }
    }

    #[test]
    fn muitas_threads_ao_mesmo_tempo() {
        use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
        // A medida demora, para todos se amontoarem na trava.
        let a = Admissao::nova(0, 0);
        let medidas = AtomicU64::new(0);
        std::thread::scope(|s| {
            for n in 0..16 {
                let (a, medidas) = (&a, &medidas);
                s.spawn(move || {
                    for i in 0..60 {
                        let p = textura(n * 1000 + i, 1);
                        let onde = a.colocar(&p, &|| {
                            medidas.fetch_add(1, Relaxed);
                            std::thread::sleep(std::time::Duration::from_millis(2));
                            no_pc(0)
                        });
                        assert_eq!(onde, Some(Onde::Pc), "uma medida fora de ordem deixa o PC sem resposta");
                        a.criado(&p, Onde::Pc);
                        a.liberado(p.id);
                    }
                });
            }
        });
        assert_eq!(a.vivos(), 0);
        assert!(medidas.load(Relaxed) >= 1);
    }

    #[test]
    fn perder_uma_medida_nao_usa_folga_velha() {
        let a = Admissao::nova(0, 0);
        let bom = conta(1000);
        let ruim = Conta { orcamento: 0, usado: 0, ..bom };
        let p = |id, classe, adiavel| Pedido { classe, adiavel, ..textura(id, 10) };
        let anterior = p(1, FrukiClass::Visible, true);
        assert_eq!(a.colocar(&anterior, &|| bom), Some(Onde::Placa));
        a.criado(&anterior, Onde::Placa);
        a.dentro().medido_em = None; // independent of wall clock
        let adiantado = p(2, FrukiClass::Prefetch, true);
        assert_eq!(a.colocar(&adiantado, &|| ruim), None);
        assert_eq!(a.decisao().unwrap().folga_placa, None);
        assert_eq!(a.colocar(&p(3, FrukiClass::Visible, true), &|| ruim), None);
        assert_eq!(a.colocar(&p(4, FrukiClass::Essential, false), &|| ruim), Some(Onde::Placa));
        a.criado(&p(4, FrukiClass::Essential, false), Onde::Placa);
        assert_eq!(a.vivos(), 1, "mandatory native allocation must not credit stale budget");
        a.liberado(1);
        assert_eq!(a.vivos(), 0);
        {
            let mut d = a.dentro();
            d.comeco = Instant::now() - std::time::Duration::from_millis(PC_A_CADA_MS + 1);
            d.perda_desde = Some(0);
            d.medido_em = None;
        }
        // Persistent missing telemetry does not deadlock visible streaming.
        let visivel = p(5, FrukiClass::Visible, true);
        assert_eq!(a.colocar(&visivel, &|| ruim), Some(Onde::Placa));
        a.criado(&visivel, Onde::Placa);
        assert_eq!(a.vivos(), 0);
        assert_eq!(a.decisao().unwrap().folga_placa, None);
        assert_eq!(a.colocar(&adiantado, &|| ruim), None);
        a.dentro().medido_em = None;
        assert_eq!(a.colocar(&adiantado, &|| bom), Some(Onde::Placa));
        a.desfeito(2);
        assert_eq!(a.vivos(), 0);
    }
}

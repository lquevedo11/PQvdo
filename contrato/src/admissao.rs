use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use fruki_core::fruki_memory::{
    FrukiBudget, FrukiClass, FrukiFences, FrukiHostGuard, FrukiHostState, FrukiMemory, FrukiMemoryError, FrukiRequest, FrukiResourceId,
};

use crate::transbordo::Transbordo;
use crate::{Conta, Onde, Pedido, Politica};

/// Entre duas medidas. O livro da `fruki-core` já desconta o que nasce no meio.
const MEDIR_A_CADA_MS: u64 = 10;
/// O intervalo que o `FrukiHostGuard` aceita entre duas amostras do PC.
const PC_A_CADA_MS: u64 = 250;
/// O alinhamento padrão de um recurso do D3D12.
const ALINHAMENTO: u64 = 64 << 10;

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
}

struct Dentro {
    /// Aqui dentro para só se ler a hora com a trava na mão: lida antes, quem
    /// esperou por ela chega com uma hora mais velha que a última medida.
    comeco: Instant,
    livro: FrukiMemory,
    transbordo: Transbordo,
    pc: FrukiHostGuard,
    unificada: bool,
    epoca: u64,
    medido_em: Option<u64>,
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
        self.unificada = c.unificada;
        self.pc.observe(agora, c.pc);
        self.transbordo.medir(agora, &c);
        // Orçamento zero é recusado aqui, e a última medida boa continua valendo.
        let _ = self.livro.update_budget(FrukiBudget {
            epoch: self.epoca,
            limit_bytes: c.orcamento,
            usage_bytes: c.usado,
            accounted_through,
            external_reserve_bytes: externa,
            essential_reserve_bytes: essencial,
        });
    }

    fn reservar(&mut self, p: &Pedido, class: FrukiClass, agora: u64) -> Result<(), FrukiMemoryError> {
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
            unificada: false,
            epoca: 0,
            medido_em: None,
            ids: HashMap::new(),
        };
        Self { dentro: Mutex::new(dentro), essencial, externa }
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
        let mut r = d.reservar(p, p.classe, agora);
        if r == Err(FrukiMemoryError::BudgetExceeded) && !velha {
            // Pode ter sido solta memória desde a última medida.
            d.medir(agora, self.essencial, self.externa, medir);
            r = d.reservar(p, p.classe, agora);
        }
        let Err(erro) = r else { return Some(Onde::Placa) };
        let cheia = erro == FrukiMemoryError::BudgetExceeded;
        // Adiantar trabalho não vale tirar o lugar de ninguém, em lado nenhum.
        let adiantado = p.classe == FrukiClass::Prefetch;
        if cheia && !d.unificada && !adiantado {
            let pc = d.pc.state(agora);
            if d.transbordo.reservar(p.id, p.bytes, ALINHAMENTO, agora, pc).is_ok() {
                return Some(Onde::Pc);
            }
        }
        // Sem orçamento informado não há o que esperar: um pedido visível
        // adiado ali não chegaria nunca.
        if p.adiavel && (adiantado || cheia && p.classe != FrukiClass::Essential) { None } else { Some(Onde::Placa) }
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
            d.transbordo.criado(p.id, p.bytes);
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
    fn so_deixa_de_contar_apos_a_liberacao_real() {
        let mut t = Transbordo::default();
        let mut agora = 0;
        let mut medir = |t: &mut Transbordo, c: Conta| {
            agora += 250;
            t.medir(agora, &c);
            (agora, t.por_aparecer() / MIB)
        };
        let (em, _) = medir(&mut t, no_pc(0));
        t.reservar(1, 100 * MIB, ALINHAMENTO, em, FrukiHostState::Healthy).unwrap();
        // Reservado e ainda sem recurso: conta, apareça o que aparecer.
        assert_eq!(medir(&mut t, no_pc(100)).1, 100);
        t.criado(1, 100 * MIB);
        // Um buffer de envio, sem reserva, também mexe nos contadores.
        t.criado(9, 50 * MIB);
        // Um contador de cada vez parado, ou o programa do lado soltando memória.
        let certo = no_pc(150);
        let (host, cedo) = (certo.pc.unwrap(), no_pc(0).pc.unwrap());
        for c in [
            Conta { usado_pc: 0, ..certo },
            Conta { pc: Some(FrukiHostMemory { physical_free: cedo.physical_free, ..host }), ..certo },
            Conta { pc: Some(FrukiHostMemory { commit_free: cedo.commit_free, ..host }), ..certo },
            no_pc(149),
        ] {
            assert_eq!(medir(&mut t, c).1, 100, "{c:?}");
        }
        assert_eq!(medir(&mut t, certo).1, 100);
        // Uma medida perdida não dá crédito nem esquece o que já se sabia.
        medir(&mut t, Conta { pc: None, ..certo });
        assert_eq!(t.reservar(2, MIB, ALINHAMENTO, 1750, FrukiHostState::Healthy), Err(fruki_core::fruki_spill::FrukiSpillError::Unknown));
        let (em, falta) = medir(&mut t, certo);
        assert_eq!(falta, 100);
        assert!(t.reservar(2, MIB, ALINHAMENTO, em, FrukiHostState::Unknown).is_err());
        t.liberado(1);
        assert_eq!(t.vivos(), 0);
        assert_eq!(t.por_aparecer(), 0);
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
}

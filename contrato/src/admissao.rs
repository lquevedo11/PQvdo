use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use fruki_core::fruki_memory::{
    FrukiBudget, FrukiClass, FrukiFences, FrukiHostGuard, FrukiHostState, FrukiMemory, FrukiMemoryError, FrukiRequest, FrukiResourceId,
};

use crate::{Conta, Onde, Pedido, Politica};

/// Entre duas medidas. O livro da `fruki-core` já desconta o que nasce no meio.
const MEDIR_A_CADA_MS: u64 = 10;
/// O intervalo que o `FrukiHostGuard` aceita entre duas amostras do PC.
const PC_A_CADA_MS: u64 = 250;
/// O alinhamento padrão de um recurso do D3D12.
const ALINHAMENTO: u64 = 64 << 10;

/// Liga o livro de memória da `fruki-core` às chamadas do runtime: o que não
/// cabe no orçamento da placa nasce na memória do PC, com a mesma imagem.
///
/// O que o programa cria à força (alvos, blocos) entra no livro quando cabe;
/// quando não cabe existe do mesmo jeito, e aparece na próxima medida.
pub struct Admissao {
    dentro: Mutex<Dentro>,
    comeco: Instant,
    essencial: u64,
    externa: u64,
}

#[derive(Default)]
struct Dentro {
    livro: FrukiMemory,
    pc: FrukiHostGuard,
    unificada: bool,
    epoca: u64,
    medido_em: Option<u64>,
    /// Do número do runtime para o do livro.
    ids: HashMap<u64, FrukiResourceId>,
}

impl Dentro {
    fn medir(&mut self, agora: u64, essencial: u64, externa: u64, medir: &dyn Fn() -> Conta) {
        // Antes da medida: o que for confirmado depois não pode contar como visto.
        let accounted_through = self.livro.committed_sequence();
        let c = medir();
        self.epoca += 1;
        self.medido_em = Some(agora);
        self.unificada = c.unificada;
        self.pc.observe(agora, c.pc);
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
        Self { dentro: Mutex::default(), comeco: Instant::now(), essencial, externa }
    }

    /// Quantos recursos o livro conta agora.
    pub fn vivos(&self) -> usize {
        self.dentro().livro.live_count()
    }

    fn dentro(&self) -> std::sync::MutexGuard<'_, Dentro> {
        self.dentro.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn agora(&self) -> u64 {
        self.comeco.elapsed().as_millis() as u64
    }
}

impl Politica for Admissao {
    fn colocar(&self, p: &Pedido, medir: &dyn Fn() -> Conta) -> Option<Onde> {
        let agora = self.agora();
        let d = &mut *self.dentro();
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
        if r.is_err() && p.classe == FrukiClass::Prefetch {
            // Adiantar trabalho não vale tirar o lugar de ninguém: espera.
            return None;
        }
        let falta_no_pc = matches!(d.pc.state(agora), FrukiHostState::Constrained | FrukiHostState::Recovering);
        Some(if r == Err(FrukiMemoryError::BudgetExceeded) && !d.unificada && !falta_no_pc { Onde::Pc } else { Onde::Placa })
    }

    fn pc(&self, medir: &dyn Fn() -> Conta) -> FrukiHostState {
        let agora = self.agora();
        let d = &mut *self.dentro();
        if d.medido_em.is_none_or(|em| agora - em >= PC_A_CADA_MS) {
            d.medir(agora, self.essencial, self.externa, medir);
        }
        d.pc.state(agora)
    }

    fn criado(&self, p: &Pedido, onde: Onde) {
        if onde == Onde::Pc {
            return;
        }
        let d = &mut *self.dentro();
        if !d.ids.contains_key(&p.id) && d.reservar(p, FrukiClass::Essential, self.agora()).is_err() {
            return;
        }
        let certo = d.livro.commit(d.ids[&p.id]);
        debug_assert!(certo.is_ok(), "{certo:?}");
    }

    fn desfeito(&self, id: u64) {
        let d = &mut *self.dentro();
        if let Some(id) = d.ids.remove(&id) {
            let certo = d.livro.cancel(id);
            debug_assert!(certo.is_ok(), "{certo:?}");
        }
    }

    fn liberado(&self, id: u64) {
        let d = &mut *self.dentro();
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
        Conta { orcamento: 5120 * MIB, usado: usado_mib * MIB, pc: Some(pc), ..Default::default() }
    }
    fn textura(id: u64, mib: u64) -> Pedido {
        Pedido { id, bytes: mib * MIB, uso: Uso::Textura, classe: FrukiClass::Visible }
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
        assert_eq!(a.vivos(), 35);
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
        let pobre = FrukiHostMemory { physical_free: 100 * MIB, ..cheio.pc.unwrap() };
        for c in [Conta { unificada: true, ..cheio }, Conta { pc: Some(pobre), ..cheio }, Conta { orcamento: 0, ..cheio }] {
            assert_eq!(Admissao::nova(0, 0).colocar(&textura(1, 100), &|| c), Some(Onde::Placa), "{c:?}");
        }
    }

    #[test]
    fn o_que_nasce_a_forca_entra_na_conta_quando_cabe() {
        let a = Admissao::nova(0, 0);
        let alvo = |id, mib| Pedido { id, bytes: mib * MIB, uso: Uso::Alvo, classe: FrukiClass::Visible };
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
        let antes = |id, mib| Pedido { classe: FrukiClass::Prefetch, ..textura(id, mib) };
        assert_eq!(a.colocar(&antes(1, 100), &medir), None);
        assert_eq!(a.vivos(), 0);
        // O mesmo tamanho, visível, tem para onde ir.
        assert_eq!(a.colocar(&textura(2, 100), &medir), Some(Onde::Pc));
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
}

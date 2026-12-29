use std::collections::HashMap;

use fruki_core::fruki_memory::FrukiHostState;
use fruki_core::fruki_spill::{FrukiSpill, FrukiSpillError, FrukiSpillId, FrukiSpillSample};

use crate::Conta;

/// Liga o `FrukiSpill` às chamadas do runtime: nada nasce na memória do PC sem
/// reserva opcional; o livro conserva cada reserva até a destruição real.
#[derive(Default)]
pub(crate) struct Transbordo {
    livro: FrukiSpill,
    ids: HashMap<u64, FrukiSpillId>,
    // As consultas do Windows são agregadas, não identificam uma alocação.
    // Conservador: a reserva vive até o recurso ser efetivamente destruído.
    medido_em: Option<u64>,
}

impl Transbordo {
    pub fn medir(&mut self, agora: u64, c: &Conta) {
        let Some(host) = c.pc else {
            return self.livro.invalidate();
        };
        // O livro só aceita hora crescente, e a medida deste milissegundo serve.
        if self.medido_em == Some(agora) {
            return;
        }
        self.medido_em = Some(agora);
        // DXGI mede o processo; RAM física e commit medem o sistema inteiro.
        // Nem a queda simultânea dos três contadores prova a atribuição ao id.
        // Descontar o que conhecemos não exclui alocações externas ao wrapper.
        // Só um backend com confirmação específica pode dar avanço ao watermark.
        let s = FrukiSpillSample {
            at_ms: agora,
            host,
            nonlocal_budget: c.orcamento_pc,
            nonlocal_usage: c.usado_pc,
            accounted_through: 0,
        };
        let _ = self.livro.observe(s);
    }

    pub fn reservar(
        &mut self,
        id: u64,
        bytes: u64,
        alinhar: u64,
        agora: u64,
        pc: FrukiHostState,
    ) -> Result<(), FrukiSpillError> {
        let r = self.livro.reserve(bytes, alinhar, agora, pc)?;
        self.ids.insert(id, r);
        Ok(())
    }

    /// O recurso existe na memória do PC. Sem reserva é um buffer de envio ou
    /// de leitura, que o programa pediu lá.
    pub fn criado(&mut self, id: u64, _bytes: u64) {
        let Some(&r) = self.ids.get(&id) else {
            return;
        };
        let certo = self.livro.commit(r);
        debug_assert!(certo.is_ok(), "{certo:?}");
    }

    /// A reserva não virou recurso no PC.
    pub fn desfeito(&mut self, id: u64) {
        if let Some(r) = self.ids.remove(&id) {
            let certo = self.livro.cancel(r);
            debug_assert!(certo.is_ok(), "{certo:?}");
        }
    }

    pub fn liberado(&mut self, id: u64) {
        if let Some(r) = self.ids.remove(&id) {
            let certo = self.livro.confirm_release(r);
            debug_assert!(certo.is_ok(), "{certo:?}");
        }
    }

    pub fn vivos(&self) -> usize {
        self.ids.len()
    }

    #[cfg(test)]
    pub fn por_aparecer(&self) -> u64 {
        self.livro.pending_bytes()
    }
}

#[cfg(test)]
mod revisao_foguetero {
    use super::*;
    use fruki_core::fruki_memory::FrukiHostMemory;
    const MIB: u64 = 1 << 20;
    fn amostra(delta: u64) -> Conta {
        Conta {
            orcamento_pc: 4096 * MIB,
            usado_pc: delta * MIB,
            pc: Some(FrukiHostMemory {
                physical_total: 16 * 1024 * MIB,
                physical_free: (4096 - delta) * MIB,
                commit_limit: 32 * 1024 * MIB,
                commit_free: (8192 - delta) * MIB,
            }),
            ..Default::default()
        }
    }
    #[test]
    fn aumento_agregado_sem_prova_de_atribuicao_nao_confirma_credito() {
        let mut t = Transbordo::default();
        t.medir(1, &amostra(0));
        t.reservar(1, 128 * MIB, 65536, 1, FrukiHostState::Healthy)
            .unwrap();
        t.criado(1, 128 * MIB);
        // Recurso 1 foi criado, mas o efeito de sua alocação ainda não aparece.
        // Uma alocação externa ao wrapper no mesmo processo produz a mesma
        // variação nos três agregados; os contadores não identificam recurso.
        t.medir(251, &amostra(128));
        assert_eq!(
            t.por_aparecer(),
            128 * MIB,
            "a amostra agregada não é um watermark de alocação individual"
        );
    }
}

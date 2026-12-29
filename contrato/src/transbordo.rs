use std::collections::HashMap;

use fruki_core::fruki_memory::FrukiHostState;
use fruki_core::fruki_spill::{FrukiSpill, FrukiSpillError, FrukiSpillId, FrukiSpillSample};

use crate::Conta;

/// Nunca anda: ver [`Transbordo`].
const WATERMARK: u64 = 0;

/// Liga o `FrukiSpill` às chamadas do runtime: nada nasce na memória do PC sem
/// reserva, e a reserva conta até o recurso ser liberado.
///
/// O watermark fica sempre em zero. Os contadores são do processo e do sistema
/// inteiro, e nenhum diz que uma queda foi deste recurso: qualquer prova seria
/// palpite. O que já aparece na medida conta duas vezes, e o erro é só recusar
/// transbordo a mais.
#[derive(Default)]
pub(crate) struct Transbordo {
    livro: FrukiSpill,
    ids: HashMap<u64, FrukiSpillId>,
    medido_em: Option<u64>,
}

impl Transbordo {
    pub fn medir(&mut self, agora: u64, c: &Conta) {
        let Some(host) = c.pc else { return self.livro.invalidate() };
        // O livro só aceita hora crescente, e a medida deste milissegundo serve.
        if self.medido_em == Some(agora) {
            return;
        }
        self.medido_em = Some(agora);
        let s = FrukiSpillSample { at_ms: agora, host, nonlocal_budget: c.orcamento_pc, nonlocal_usage: c.usado_pc, accounted_through: WATERMARK };
        // Uma medida ruim já invalida o livro lá dentro, e o PC fica sem resposta.
        let _ = self.livro.observe(s);
    }

    pub fn reservar(&mut self, id: u64, bytes: u64, alinhar: u64, agora: u64, pc: FrukiHostState) -> Result<(), FrukiSpillError> {
        let r = self.livro.reserve(bytes, alinhar, agora, pc)?;
        self.ids.insert(id, r);
        Ok(())
    }

    /// O recurso existe na memória do PC. Sem reserva é um buffer de envio ou
    /// de leitura, que o programa pediu lá.
    pub fn criado(&mut self, id: u64) {
        if let Some(&r) = self.ids.get(&id) {
            let certo = self.livro.commit(r);
            debug_assert!(certo.is_ok(), "{certo:?}");
        }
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

    pub fn watermark(&self) -> u64 {
        WATERMARK
    }
    /// Quantos recursos já nasceram no PC com reserva, desde o começo.
    pub fn confirmados(&self) -> u64 {
        self.livro.committed_sequence()
    }
    pub fn folga(&self, agora: u64, pc: FrukiHostState) -> Result<u64, FrukiSpillError> {
        self.livro.headroom(agora, pc)
    }
    pub fn reservado(&self) -> u64 {
        self.livro.pending_bytes()
    }
}

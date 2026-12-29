use std::collections::HashMap;

use fruki_core::fruki_memory::{FrukiHostMemory, FrukiHostState};
use fruki_core::fruki_spill::{FrukiSpill, FrukiSpillError, FrukiSpillId, FrukiSpillSample};

use crate::Conta;

/// Liga o `FrukiSpill` às chamadas do runtime: nada nasce na memória do PC sem
/// reserva, e uma reserva só deixa de contar em dobro quando a medida a mostra.
#[derive(Default)]
pub(crate) struct Transbordo {
    livro: FrukiSpill,
    ids: HashMap<u64, FrukiSpillId>,
    /// A última medida sem nada por aparecer. Contra ela se vê se o que nasceu
    /// depois já está nos três contadores.
    base: Option<(FrukiHostMemory, u64)>,
    /// O que nasceu no PC sem reserva desde a base. Também mexe nos contadores,
    /// e sem isto passaria por prova do que ainda não apareceu.
    outros: u64,
    /// Até onde os contadores já mostraram.
    visto: u64,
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
        let falta = self.livro.pending_bytes();
        // O uso é deste processo, mas a RAM e o commit são do sistema todo, e
        // outro programa pode ter soltado memória no meio: na dúvida continua
        // contando em dobro, que só recusa a mais.
        let mostrou = falta == 0
            || self.base.is_some_and(|(b, usado)| {
                let falta = falta.saturating_add(self.outros);
                c.usado_pc >= usado.saturating_add(falta)
                    && host.physical_free.saturating_add(falta) <= b.physical_free
                    && host.commit_free.saturating_add(falta) <= b.commit_free
            });
        let accounted_through = if mostrou { self.livro.committed_sequence() } else { self.visto };
        let s = FrukiSpillSample { at_ms: agora, host, nonlocal_budget: c.orcamento_pc, nonlocal_usage: c.usado_pc, accounted_through };
        // Uma medida ruim já invalida o livro lá dentro.
        if self.livro.observe(s).is_ok() && mostrou {
            self.visto = accounted_through;
            // Uma reserva ainda sem recurso não apareceu: a base não anda.
            if self.livro.pending_bytes() == 0 {
                self.base = Some((host, c.usado_pc));
                self.outros = 0;
            }
        }
    }

    pub fn reservar(&mut self, id: u64, bytes: u64, alinhar: u64, agora: u64, pc: FrukiHostState) -> Result<(), FrukiSpillError> {
        let r = self.livro.reserve(bytes, alinhar, agora, pc)?;
        self.ids.insert(id, r);
        Ok(())
    }

    /// O recurso existe na memória do PC. Sem reserva é um buffer de envio ou
    /// de leitura, que o programa pediu lá.
    pub fn criado(&mut self, id: u64, bytes: u64) {
        let Some(&r) = self.ids.get(&id) else {
            self.outros = self.outros.saturating_add(bytes);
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

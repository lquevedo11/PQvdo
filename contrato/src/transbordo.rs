use std::collections::{HashMap, hash_map::Entry};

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
    // Upload/readback e outros recursos explicitamente pedidos em L0 não
    // passaram por nossa reserva. Não concedem crédito pela amostra antiga.
    nativos: HashMap<u64, Option<u64>>,
    bytes_nativos: u128,
    nativos_sem_tamanho: usize,
    medido_em: Option<u64>,
    amostra_aceita: Option<(u64, Conta)>,
}

impl Transbordo {
    pub fn medir(&mut self, agora: u64, c: &Conta) {
        let Some(host) = c.pc else {
            self.amostra_aceita = None;
            return self.livro.invalidate();
        };
        // O livro exige hora crescente. Uma medida idêntica neste milissegundo
        // serve; se os números do PC mudaram, não reaproveita crédito antigo
        // nem inventa timestamp. Espera nova amostra em hora distinta.
        if self.medido_em == Some(agora) {
            if !self.amostra_aceita.is_some_and(|(_, a)| a.pc == c.pc && a.orcamento_pc == c.orcamento_pc && a.usado_pc == c.usado_pc) {
                self.amostra_aceita = None;
                self.livro.invalidate();
            }
            return;
        }
        self.medido_em = Some(agora);
        let s = FrukiSpillSample { at_ms: agora, host, nonlocal_budget: c.orcamento_pc, nonlocal_usage: c.usado_pc, accounted_through: WATERMARK };
        self.amostra_aceita = self.livro.observe(s).is_ok().then_some((agora, *c));
    }

    pub fn reservar(&mut self, id: u64, bytes: u64, alinhar: u64, agora: u64, pc: FrukiHostState) -> Result<(), FrukiSpillError> {
        if self.ids.contains_key(&id) || self.nativos.contains_key(&id) {
            return Err(FrukiSpillError::WrongState);
        }
        let alinhados = tamanho(bytes, alinhar).ok_or(FrukiSpillError::InvalidRequest)?;
        if alinhados > self.folga(agora, pc)? {
            return Err(FrukiSpillError::Insufficient);
        }
        let r = self.livro.reserve(bytes, alinhar, agora, pc)?;
        self.ids.insert(id, r);
        Ok(())
    }

    /// O recurso existe no domínio solicitado do PC. Sem reserva é nativo;
    /// o tamanho lógico vem do runtime, não de um inventário físico DXGI.
    pub fn criado(&mut self, id: u64, bytes: u64, alinhar: u64) {
        if let Some(&r) = self.ids.get(&id) {
            let certo = self.livro.commit(r);
            debug_assert!(certo.is_ok(), "{certo:?}");
            return;
        }
        let novo = tamanho(bytes, alinhar);
        match self.nativos.entry(id) {
            Entry::Vacant(v) => {
                v.insert(novo);
                if let Some(n) = novo { self.bytes_nativos += u128::from(n); }
                else { self.nativos_sem_tamanho += 1; }
            }
            Entry::Occupied(mut e) => {
                // ID deveria ser único. Uma notificação repetida idêntica não
                // cobra duas vezes; tamanho contraditório congela crédito.
                if let Some(antigo) = *e.get() && Some(antigo) != novo {
                    self.bytes_nativos -= u128::from(antigo);
                    self.nativos_sem_tamanho += 1;
                    e.insert(None);
                }
            }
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
        if let Some(n) = self.nativos.remove(&id) {
            if let Some(bytes) = n { self.bytes_nativos -= u128::from(bytes); }
            else { self.nativos_sem_tamanho -= 1; }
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
        let medida = self.livro.headroom(agora, pc)?;
        if self.nativos_sem_tamanho != 0 {
            return Err(FrukiSpillError::Unknown);
        }
        // Como no watermark zero do spill, não se pode atribuir uma variação
        // do sistema a um recurso específico. O nativo conta até liberar.
        Ok(medida.saturating_sub(self.bytes_nativos()))
    }
    pub fn amostra_aceita(&self) -> Option<(u64, Conta)> { self.amostra_aceita }
    pub fn nativos(&self) -> usize { self.nativos.len() }
    pub fn nativos_sem_tamanho(&self) -> usize { self.nativos_sem_tamanho }
    pub fn bytes_nativos(&self) -> u64 { self.bytes_nativos.min(u128::from(u64::MAX)) as u64 }
    pub fn bytes_nativos_saturados(&self) -> bool { self.bytes_nativos > u128::from(u64::MAX) }
    pub fn reservado(&self) -> u64 {
        self.livro.pending_bytes()
    }
}

/// Zero ou MAX significam que não há tamanho útil. Alinhamento é o mesmo
/// orçamento conservador usado pelo spill; tamanho físico não é inferido.
fn tamanho(bytes: u64, alinhar: u64) -> Option<u64> {
    if bytes == 0 || bytes == u64::MAX || !alinhar.is_power_of_two() { return None; }
    bytes.checked_add(alinhar - 1).map(|n| n & !(alinhar - 1))
}

#[cfg(test)]
mod provas {
    use super::*;
    use fruki_core::fruki_memory::FrukiHostMemory;
    const MIB: u64 = 1 << 20;
    const ALINHAR: u64 = 64 << 10;
    const BOM: FrukiHostState = FrukiHostState::Healthy;
    fn conta(usado: u64) -> Conta {
        let host = FrukiHostMemory { physical_total: 16*1024*MIB, physical_free: 8*1024*MIB, commit_limit: 32*1024*MIB, commit_free: 16*1024*MIB };
        Conta { orcamento_pc: 16*1024*MIB, usado_pc: usado, pc: Some(host), ..Default::default() }
    }
    #[test]
    fn reserva_spill_e_recurso_nativo_nao_se_confundem_nem_se_apagam_na_amostra() {
        let mut t = Transbordo::default();
        t.medir(250, &conta(0));
        let livre = t.folga(250, BOM).unwrap();
        t.criado(1, 1, ALINHAR);
        t.criado(1, 1, ALINHAR); // a mesma notificação não cobra duas vezes
        assert_eq!((t.nativos(), t.bytes_nativos(), t.vivos(), t.reservado()), (1, ALINHAR, 0, 0));
        assert_eq!(t.folga(250, BOM), Ok(livre - ALINHAR));
        assert_eq!(t.reservar(1, MIB, ALINHAR, 250, BOM), Err(FrukiSpillError::WrongState));
        t.reservar(2, MIB, ALINHAR, 250, BOM).unwrap();
        assert_eq!(t.reservar(2, MIB, ALINHAR, 250, BOM), Err(FrukiSpillError::WrongState));
        t.criado(2, MIB, ALINHAR);
        assert_eq!((t.nativos(), t.vivos(), t.reservado(), t.confirmados()), (1, 1, MIB, 1));
        // O contador físico pode incluir um ou ambos: não se dá crédito por palpite.
        t.medir(500, &conta(8*MIB));
        assert_eq!((t.bytes_nativos(), t.reservado(), t.watermark()), (ALINHAR, MIB, 0));
        assert_eq!(t.folga(500, BOM), Ok(livre - ALINHAR - MIB));
        t.desfeito(1); // criado não volta por cancelamento
        assert_eq!(t.bytes_nativos(), ALINHAR);
        t.liberado(1);
        t.liberado(1);
        assert_eq!(t.bytes_nativos(), 0);
        assert_eq!(t.folga(500, BOM), Ok(livre - MIB));
        t.liberado(2);
        assert_eq!((t.nativos(), t.vivos(), t.reservado()), (0, 0, 0));
    }
    #[test]
    fn tamanho_nativo_desconhecido_ou_contraditorio_nao_da_credito() {
        let mut t = Transbordo::default();
        t.medir(250, &conta(0));
        let livre = t.folga(250, BOM).unwrap();
        t.criado(3, u64::MAX, ALINHAR);
        assert_eq!((t.nativos(), t.bytes_nativos(), t.nativos_sem_tamanho()), (1, 0, 1));
        assert_eq!(t.folga(250, BOM), Err(FrukiSpillError::Unknown));
        assert_eq!(t.reservar(4, MIB, ALINHAR, 250, BOM), Err(FrukiSpillError::Unknown));
        t.desfeito(3);
        assert_eq!(t.folga(250, BOM), Err(FrukiSpillError::Unknown));
        t.liberado(3);
        assert_eq!(t.folga(250, BOM), Ok(livre));
        t.criado(5, 1, ALINHAR);
        t.criado(5, MIB, ALINHAR);
        assert_eq!((t.nativos(), t.bytes_nativos(), t.nativos_sem_tamanho()), (1, 0, 1));
        assert_eq!(t.folga(250, BOM), Err(FrukiSpillError::Unknown));
        t.liberado(5);
        assert_eq!(t.folga(250, BOM), Ok(livre));
    }
    #[test]
    fn soma_logica_saturada_nao_vira_credito_ao_liberar_um_recurso() {
        let mut t = Transbordo::default();
        t.medir(250, &conta(0));
        let grande = 1u64 << 63;
        t.criado(1, grande, ALINHAR);
        t.criado(2, grande, ALINHAR);
        assert_eq!(t.bytes_nativos(), u64::MAX);
        assert!(t.bytes_nativos_saturados());
        assert_eq!(t.folga(250, BOM), Ok(0));
        t.liberado(1);
        assert_eq!(t.bytes_nativos(), grande);
        assert!(!t.bytes_nativos_saturados());
        assert_eq!(t.folga(250, BOM), Ok(0));
        t.liberado(2);
        assert_eq!(t.bytes_nativos(), 0);
        assert!(t.folga(250, BOM).unwrap() > 0);
    }
    #[test]
    fn medida_pc_contraditoria_no_mesmo_ms_invalida_sem_credito_artificial() {
        let mut t = Transbordo::default();
        let a = conta(0);
        t.medir(250, &a);
        assert_eq!(t.amostra_aceita(), Some((250, a)));
        t.medir(250, &Conta { usado: 123, ..a }); // só local mudou
        assert!(t.folga(250, BOM).is_ok());
        let b = conta(MIB);
        t.medir(250, &b);
        assert_eq!(t.amostra_aceita(), None);
        assert_eq!(t.folga(250, BOM), Err(FrukiSpillError::Unknown));
        t.medir(250, &b);
        assert_eq!(t.folga(250, BOM), Err(FrukiSpillError::Unknown));
        t.medir(251, &b);
        assert_eq!(t.amostra_aceita(), Some((251, b)));
        assert!(t.folga(251, BOM).is_ok());
        t.medir(252, &Conta { pc: None, ..b });
        assert_eq!(t.amostra_aceita(), None);
        assert_eq!(t.folga(252, BOM), Err(FrukiSpillError::Unknown));
    }
}

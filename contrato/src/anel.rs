use std::collections::VecDeque;

/// Os pedaços de um buffer de envio usado em círculo: cada pedaço só volta
/// quando a placa passa do valor em que foi fechado.
#[derive(Debug)]
pub struct Anel {
    tamanho: u64,
    /// Contam bytes desde o começo; o lugar é o resto da divisão por `tamanho`.
    escrito: u64,
    solto: u64,
    /// Valor da cerca e até onde ele libera.
    fechados: VecDeque<(u64, u64)>,
}

impl Anel {
    pub fn novo(tamanho: u64) -> Self {
        assert!(tamanho > 0);
        Self { tamanho, escrito: 0, solto: 0, fechados: VecDeque::new() }
    }

    /// Quanto cabe até a volta, e quanto cabe depois dela.
    fn lados(&self) -> (u64, u64) {
        let ate_a_volta = self.tamanho - self.escrito % self.tamanho;
        let livre = self.tamanho - (self.escrito - self.solto);
        (livre.min(ate_a_volta), livre.saturating_sub(ate_a_volta))
    }

    /// O maior pedaço inteiro que `pegar` dá agora.
    pub fn maior(&self) -> u64 {
        let (antes, depois) = self.lados();
        antes.max(depois)
    }

    /// O começo de um pedaço inteiro de `bytes`, ou `None` se não cabe agora.
    pub fn pegar(&mut self, bytes: u64) -> Option<u64> {
        let (antes, depois) = self.lados();
        if bytes > antes {
            if bytes > depois {
                return None;
            }
            self.escrito += self.tamanho - self.escrito % self.tamanho;
        }
        let em = self.escrito % self.tamanho;
        self.escrito += bytes;
        Some(em)
    }

    /// Tudo o que foi pego até aqui volta quando a cerca chegar a `valor`.
    pub fn fechar(&mut self, valor: u64) {
        self.fechados.push_back((valor, self.escrito));
    }

    pub fn chegou(&mut self, valor: u64) {
        while let Some(&(_, ate)) = self.fechados.front().filter(|(v, _)| *v <= valor) {
            self.solto = ate;
            self.fechados.pop_front();
        }
        if self.fechados.is_empty() && self.solto == self.escrito {
            // Vazio, e sem marca nenhuma do que passou: recomeça do início, com o buffer inteiro de uma vez.
            (self.solto, self.escrito) = (0, 0);
        }
    }
}

#[cfg(test)]
mod provas {
    use super::*;

    #[test]
    fn nunca_entrega_o_que_a_placa_ainda_le() {
        let mut a = Anel::novo(1000);
        let mut vivos: VecDeque<(u64, Vec<(u64, u64)>)> = VecDeque::new();
        let (mut sorte, mut valor, mut voltas, mut negados) = (7u64, 0, 0, 0);
        for _ in 0..20_000 {
            sorte = sorte.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let bytes = 1 + (sorte >> 33) % 400;
            let maior = a.maior();
            let mut lote = vec![];
            match a.pegar(bytes) {
                Some(em) => {
                    assert!(bytes <= maior && em + bytes <= 1000);
                    for (x, n) in vivos.iter().flat_map(|(_, l)| l) {
                        assert!(em + bytes <= *x || x + n <= em, "pedaço em uso");
                    }
                    voltas += u64::from(em == 0);
                    lote.push((em, bytes));
                }
                None => {
                    assert!(bytes > maior);
                    negados += 1;
                }
            }
            valor += 1;
            a.fechar(valor);
            vivos.push_back((valor, lote));
            while vivos.len() as u64 > (sorte >> 50) % 6 {
                a.chegou(vivos.pop_front().unwrap().0);
            }
        }
        assert!(voltas > 100 && negados > 100, "{voltas} {negados}");
        a.chegou(u64::MAX);
        assert_eq!(a.pegar(1000), Some(0), "vazio, dá o buffer inteiro");
    }
}

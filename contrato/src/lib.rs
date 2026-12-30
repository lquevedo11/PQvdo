//! O contrato entre o runtime D3D12 da Fruki e quem decide a memória dela.
//!
//! O runtime é dono dos objetos, das filas e das cercas. A [`Politica`] só vê
//! dados simples e só responde onde um recurso novo nasce.
#![forbid(unsafe_code)]

mod admissao;
mod anel;
mod transbordo;

pub use admissao::{Admissao, ContabilidadePc, Decisao, Negada, Retrato};
pub use anel::Anel;
pub use fruki_core::fruki_memory::{FrukiClass, FrukiHostState, FrukiMemoryError};
pub use fruki_core::fruki_spill::FrukiSpillError;

use fruki_core::fruki_memory::FrukiHostMemory;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// Muda quando um campo ou método muda de sentido ou some.
///
/// 2: `Pedido::classe`, `colocar` pode adiar, e `pc`.
/// 3: `Pedido::adiavel` no lugar da classe para poder adiar, e `Conta::orcamento_pc`.
pub const VERSAO: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Onde {
    /// Memória própria da placa.
    Placa,
    /// Memória do PC, lida pela placa pelo barramento. Mesma imagem, mais lento.
    Pc,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Uso {
    Buffer,
    Textura,
    /// Alvo de cor ou de profundidade.
    Alvo,
    /// Escrito pela placa fora de um alvo.
    Escrita,
    /// Um bloco inteiro, em que o programa coloca o que quiser.
    Bloco,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pedido {
    /// Único na vida do processo.
    pub id: u64,
    pub bytes: u64,
    pub uso: Uso,
    /// O que o programa cria é sempre `Visible`: ele não diz mais que isso. As
    /// outras classes vêm de quem pede por [`FrukiClass`], como os envios.
    pub classe: FrukiClass,
    /// Quem pede é a própria Fruki e sabe esperar. O que o programa cria nunca
    /// é adiável: negar seria inventar uma falha.
    pub adiavel: bool,
}

/// A memória como o sistema a conta agora, em bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Conta {
    /// Zero quando o sistema não informa.
    pub orcamento: u64,
    pub usado: u64,
    /// O que o sistema deixa este processo usar na memória do PC pela placa.
    /// Zero quando não informa.
    pub orcamento_pc: u64,
    pub usado_pc: u64,
    /// A placa usa a própria memória do PC: mudar de lugar não ganha nada.
    pub unificada: bool,
    pub pc: Option<FrukiHostMemory>,
}

/// Um valor por tipo de fila. Cada um só cresce, mesmo com várias filas do
/// mesmo tipo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Epocas {
    pub graficos: u64,
    pub computacao: u64,
    pub copia: u64,
}

impl Epocas {
    /// Se tudo o que estava enviado em `marca` já terminou, sendo `self` o
    /// concluído.
    pub fn alcancou(&self, marca: &Epocas) -> bool {
        self.graficos >= marca.graficos && self.computacao >= marca.computacao && self.copia >= marca.copia
    }
}

/// Quem decide. As chamadas vêm das threads do programa, às vezes ao mesmo
/// tempo: nada de esperar, abrir arquivo ou chamar o runtime de volta.
///
/// Um recurso passa por `colocar` (se puder mudar de lugar), depois `criado` ou
/// `desfeito`, e por fim `liberado`. É do programa a obrigação de só soltar o
/// que a placa já não usa, como o D3D12 manda.
pub trait Politica: Send + Sync {
    /// Só para o que pode sair da placa sem mudar a imagem nem parar de
    /// funcionar: buffer ou textura que a placa apenas lê.
    ///
    /// `medir` pergunta ao sistema na hora. Fica com quem decide porque a
    /// medida e o que já foi confirmado têm de ser lidos sob a mesma trava.
    ///
    /// `None` é "agora não", e só vale para um pedido `adiavel`: nada foi
    /// reservado, e quem pediu tenta de novo depois. Para o resto conta como a
    /// placa.
    ///
    /// [`Onde::Pc`] é uma reserva: quem responde isso já descontou a memória do
    /// PC, e espera `criado` ou `desfeito`.
    fn colocar(&self, pedido: &Pedido, medir: &dyn Fn() -> Conta) -> Option<Onde>;
    /// Como está a memória do PC. Sem saber, ninguém adianta trabalho.
    fn pc(&self, _medir: &dyn Fn() -> Conta) -> FrukiHostState {
        FrukiHostState::Unknown
    }
    /// Todo recurso com memória própria e todo bloco, com o lugar em que ficou
    /// de fato: se o sistema recusar o PC, a resposta aqui é a placa.
    fn criado(&self, _pedido: &Pedido, _onde: Onde) {}
    /// O sistema recusou criar `id` ali, com este `HRESULT`. Só informa: depois
    /// de uma recusa no PC vem a placa, e o desfecho chega como sempre.
    fn recusado(&self, _id: u64, _onde: Onde, _codigo: i32) {}
    /// O sistema recusou criar o que passou por `colocar`.
    fn desfeito(&self, _id: u64) {}
    /// A memória do recurso `id` já voltou para o sistema.
    fn liberado(&self, _id: u64) {}
    /// Depois de cada envio de listas: até onde foi enviado e concluído.
    fn enviado(&self, _enviado: &Epocas, _concluido: &Epocas) {}
}

/// Tudo na placa: o comportamento do D3D12 sem política.
pub struct NaPlaca;

impl Politica for NaPlaca {
    fn colocar(&self, _: &Pedido, _: &dyn Fn() -> Conta) -> Option<Onde> {
        Some(Onde::Placa)
    }
}

impl<P: Politica + ?Sized> Politica for std::sync::Arc<P> {
    fn colocar(&self, pedido: &Pedido, medir: &dyn Fn() -> Conta) -> Option<Onde> {
        (**self).colocar(pedido, medir)
    }
    fn pc(&self, medir: &dyn Fn() -> Conta) -> FrukiHostState {
        (**self).pc(medir)
    }
    fn criado(&self, pedido: &Pedido, onde: Onde) {
        (**self).criado(pedido, onde);
    }
    fn recusado(&self, id: u64, onde: Onde, codigo: i32) {
        (**self).recusado(id, onde, codigo);
    }
    fn desfeito(&self, id: u64) {
        (**self).desfeito(id);
    }
    fn liberado(&self, id: u64) {
        (**self).liberado(id);
    }
    fn enviado(&self, enviado: &Epocas, concluido: &Epocas) {
        (**self).enviado(enviado, concluido);
    }
}

/// Uma política que, ao entrar em pânico, sai de cena até o fim do processo.
pub struct Protegida {
    dentro: Box<dyn Politica>,
    fora: AtomicBool,
}

impl Protegida {
    pub fn nova(dentro: Box<dyn Politica>) -> Self {
        Self { dentro, fora: AtomicBool::new(false) }
    }

    pub fn desligada(&self) -> bool {
        self.fora.load(Relaxed)
    }

    fn com<R>(&self, padrao: R, f: impl FnOnce(&dyn Politica) -> R) -> R {
        if self.desligada() {
            return padrao;
        }
        catch_unwind(AssertUnwindSafe(|| f(&*self.dentro))).unwrap_or_else(|_| {
            self.fora.store(true, Relaxed);
            padrao
        })
    }
}

impl Politica for Protegida {
    fn colocar(&self, pedido: &Pedido, medir: &dyn Fn() -> Conta) -> Option<Onde> {
        self.com(Some(Onde::Placa), |p| p.colocar(pedido, medir))
    }
    fn pc(&self, medir: &dyn Fn() -> Conta) -> FrukiHostState {
        self.com(FrukiHostState::Unknown, |p| p.pc(medir))
    }
    fn criado(&self, pedido: &Pedido, onde: Onde) {
        self.com((), |p| p.criado(pedido, onde));
    }
    fn liberado(&self, id: u64) {
        self.com((), |p| p.liberado(id));
    }
    fn recusado(&self, id: u64, onde: Onde, codigo: i32) {
        self.com((), |p| p.recusado(id, onde, codigo));
    }
    fn desfeito(&self, id: u64) {
        self.com((), |p| p.desfeito(id));
    }
    fn enviado(&self, enviado: &Epocas, concluido: &Epocas) {
        self.com((), |p| p.enviado(enviado, concluido));
    }
}

/// O relógio de um tipo de fila, que pode ter várias filas.
///
/// Os números são de todas: cada envio pega o próximo, seja de qual fila for.
#[derive(Debug, Default)]
pub struct Relogio {
    enviado: u64,
    concluido: u64,
    /// O último enviado de cada fila e até onde ela chegou.
    filas: Vec<(u64, u64)>,
}

impl Relogio {
    pub fn nova_fila(&mut self) -> usize {
        self.filas.push((0, 0));
        self.filas.len() - 1
    }
    /// O número do próximo envio da `fila`.
    pub fn enviar(&mut self, fila: usize) -> u64 {
        self.enviado += 1;
        self.filas[fila].0 = self.enviado;
        self.enviado
    }
    /// A placa chegou a `valor` na `fila`. `u64::MAX` é a cerca de um dispositivo
    /// perdido: ele não terminou nada, e o relógio fica onde está.
    pub fn chegou(&mut self, fila: usize, valor: u64) {
        if valor == u64::MAX {
            return;
        }
        let f = &mut self.filas[fila];
        f.1 = f.1.max(valor.min(f.0));
        // Uma fila atrasada pode ainda dever qualquer número acima do dela; o
        // que já foi dito concluído continua sendo, porque os números novos
        // são todos maiores.
        let preso = self.filas.iter().filter(|(e, c)| c < e).map(|&(_, c)| c).min();
        self.concluido = self.concluido.max(preso.unwrap_or(self.enviado));
    }
    pub fn enviado(&self) -> u64 {
        self.enviado
    }
    pub fn concluido(&self) -> u64 {
        self.concluido
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn um_panico_desliga_a_politica_e_deixa_tudo_na_placa() {
        struct Ruim;
        impl Politica for Ruim {
            fn colocar(&self, p: &Pedido, _: &dyn Fn() -> Conta) -> Option<Onde> {
                assert!(p.bytes < 10, "de propósito");
                Some(Onde::Pc)
            }
        }
        let p = Protegida::nova(Box::new(Ruim));
        let pedido = |bytes| Pedido { id: 1, bytes, uso: Uso::Buffer, classe: FrukiClass::Visible, adiavel: false };
        assert_eq!(p.colocar(&pedido(1), &Conta::default), Some(Onde::Pc));
        assert_eq!(p.colocar(&pedido(10), &Conta::default), Some(Onde::Placa));
        assert!(p.desligada());
        assert_eq!(p.colocar(&pedido(1), &Conta::default), Some(Onde::Placa));
    }

    #[test]
    fn o_relogio_nao_da_por_feito_o_que_um_dispositivo_perdido_devia() {
        let mut r = Relogio::default();
        let f = r.nova_fila();
        (r.enviar(f), r.enviar(f));
        r.chegou(f, 1);
        r.chegou(f, u64::MAX);
        assert_eq!((r.enviado(), r.concluido()), (2, 1));
    }

    #[test]
    fn o_relogio_nunca_da_por_feito_o_que_uma_fila_ainda_deve() {
        let mut r = Relogio::default();
        let filas = [r.nova_fila(), r.nova_fila(), r.nova_fila()];
        // De cada envio: a fila e o número. A placa conclui em ordem por fila.
        let mut devendo: Vec<(usize, u64)> = Vec::new();
        let mut x = 1u64;
        let mut antes = 0;
        for _ in 0..100_000 {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let fila = filas[(x >> 40) as usize % 3];
            if x >> 63 == 0 {
                let n = r.enviar(fila);
                devendo.push((fila, n));
            } else if let Some(i) = devendo.iter().position(|d| d.0 == fila) {
                let (_, n) = devendo.remove(i);
                r.chegou(fila, n);
            }
            assert!(r.concluido() >= antes, "voltou atrás");
            antes = r.concluido();
            assert!(devendo.iter().all(|&(_, n)| n > r.concluido()), "deu por feito o que falta");
        }
        for (f, n) in devendo {
            r.chegou(f, n);
        }
        assert_eq!(r.concluido(), r.enviado());
    }
}

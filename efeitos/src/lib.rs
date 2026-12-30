//! A FidelityFX API de PC para os programas que a Fruki abre.
//!
//! Quem faz o efeito são as DLLs oficiais da AMD, da pasta que o usuário
//! indicar. Aqui só se confere, antes de lhas passar, que cada descritor é um
//! dos que esta versão define para o Direct3D 12.
//! Os números e a disposição são os do `ffx_api.h` e do `ffx_upscale.h` 2.4.0;
//! `prova/efeitos.cpp` os confere contra os oficiais.
//!
//! Isto confere tipos, não ponteiros: supõe um programa de PC que cumpre o
//! `ffx_api.h`. Um ponteiro inválido derruba o processo, como na DLL sozinha;
//! não é proteção contra um programa desconhecido.

#![cfg_attr(not(windows), allow(dead_code))]

#[cfg(windows)]
mod dll;
#[cfg(windows)]
pub use dll::{abrir, nomes};

use std::fmt;

/// O nome da DLL de PC. A de outra plataforma não é esta.
pub const DLL: &str = "amd_fidelityfx_loader_dx12.dll";

/// `ffxApiHeader`.
#[repr(C)]
pub struct Cabecalho {
    tipo: u64,
    proximo: *const Cabecalho,
}

#[derive(Clone, Copy, Debug)]
enum Chamada {
    Criar,
    Destruir,
    Consultar,
    Despachar,
    Configurar,
}

#[derive(Debug, PartialEq, Eq)]
enum Recusa {
    Nulo,
    Xbox(u64),
    Efeito(u64),
    Desconhecido(u64),
    Repetido(u64),
    Memoria,
}

impl Recusa {
    /// O `ffxReturnCode_t` para quem chamou.
    fn codigo(&self) -> u32 {
        match self {
            // FFX_API_RETURN_ERROR_PARAMETER
            Recusa::Nulo | Recusa::Repetido(_) | Recusa::Memoria => 6,
            // FFX_API_RETURN_ERROR_UNKNOWN_DESCTYPE
            _ => 2,
        }
    }
}

impl fmt::Display for Recusa {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Recusa::Nulo => f.write_str("sem descritor"),
            Recusa::Xbox(t) => write!(f, "o descritor {t:#x} é do Xbox, e só há o de PC"),
            Recusa::Efeito(t) => write!(f, "o descritor {t:#x} é de um efeito ainda não suportado: só o aumento de imagem"),
            Recusa::Desconhecido(t) => write!(f, "o descritor {t:#x} não é conhecido nesta chamada"),
            Recusa::Repetido(t) => write!(f, "o descritor {t:#x} aparece duas vezes"),
            Recusa::Memoria => f.write_str("funções de alocação do programa não são aceitas: só nulo"),
        }
    }
}

const VERSOES: u64 = 4;
const AUMENTO: u64 = 0x1_0000;

/// Os tipos que cada chamada aceita na frente e encadeados.
fn aceitos(c: Chamada) -> (&'static [u64], &'static [u64]) {
    match c {
        // Encadeados: Direct3D 12, versão escolhida e versão dos cabeçalhos.
        Chamada::Criar => (&[AUMENTO], &[0x2, 0x5, 0x1_000b]),
        Chamada::Destruir => (&[], &[]),
        Chamada::Consultar => (&[VERSOES, 0x6, 0x1_0002, 0x1_0003, 0x1_0004, 0x1_0005, 0x1_0008, 0x1_0009, 0x1_000a], &[0x2, 0x5]),
        Chamada::Despachar => (&[0x1_0001, 0x1_0006], &[]),
        Chamada::Configurar => (&[0x7, 0x1_0007], &[]),
    }
}

fn um(tipo: u64, aceitos: &[u64]) -> Result<(), Recusa> {
    match tipo {
        t if aceitos.contains(&t) => Ok(()),
        // FFX_API_BACKEND_MASK e FFX_API_BACKEND_ID_XBOX; depois FFX_API_EFFECT_MASK.
        t if t & 0xff00_0000 == 0x0200_0000 => Err(Recusa::Xbox(t)),
        t if !matches!(t >> 16, 0 | 1) && t >> 24 == 0 => Err(Recusa::Efeito(t)),
        t => Err(Recusa::Desconhecido(t)),
    }
}

/// # Safety
/// `d` é nulo ou o começo de uma corrente de descritores legível, em que cada
/// um tem o tamanho que o tipo dele manda. Quem o garante é o programa: aqui
/// não há como conferir.
unsafe fn conferir(c: Chamada, d: *const Cabecalho) -> Result<(), Recusa> {
    // SAFETY: o contrato da função.
    let frente = unsafe { d.as_ref() }.ok_or(Recusa::Nulo)?;
    let (primeiros, seguintes) = aceitos(c);
    um(frente.tipo, primeiros)?;
    if frente.tipo == VERSOES {
        // SAFETY: `ffxQueryDescGetVersions` traz o tipo procurado logo a seguir.
        um(unsafe { d.add(1).cast::<u64>().read() }, &[AUMENTO])?;
    }
    let mut p = frente.proximo;
    // O contrato da AMD não diz qual vale quando um tipo se repete: nenhum passa.
    // É também o que faz acabar uma corrente em círculo.
    let mut vistos = Vec::with_capacity(seguintes.len());
    // SAFETY: como acima.
    while let Some(e) = unsafe { p.as_ref() } {
        um(e.tipo, seguintes)?;
        if vistos.contains(&e.tipo) {
            return Err(Recusa::Repetido(e.tipo));
        }
        vistos.push(e.tipo);
        p = e.proximo;
    }
    Ok(())
}

/// As funções de alocação do programa: só nulo, que é a memória do sistema.
fn conferir_memoria(m: *const std::ffi::c_void) -> Result<(), Recusa> {
    if m.is_null() { Ok(()) } else { Err(Recusa::Memoria) }
}

#[cfg(test)]
mod provas {
    use super::*;
    use Chamada::*;

    fn ver(c: Chamada, tipos: &[u64]) -> Result<(), Recusa> {
        let mut v: Vec<Cabecalho> = tipos.iter().map(|&tipo| Cabecalho { tipo, proximo: std::ptr::null() }).collect();
        for i in 1..v.len() {
            v[i - 1].proximo = &raw const v[i];
        }
        // SAFETY: a corrente vive até o fim.
        unsafe { conferir(c, v.first().map_or(std::ptr::null(), |p| p)) }
    }

    #[test]
    fn so_passa_o_que_a_chamada_conhece() {
        assert_eq!(ver(Criar, &[AUMENTO, 0x1_000b, 0x2]), Ok(()));
        assert_eq!(ver(Criar, &[AUMENTO, 0x5, 0x1_000b, 0x2]), Ok(()));
        assert_eq!(ver(Despachar, &[0x1_0001]), Ok(()));
        assert_eq!(ver(Configurar, &[0x7]), Ok(()));
        assert_eq!(ver(Consultar, &[0x1_0005]), Ok(()));

        for c in [Criar, Consultar, Despachar, Configurar] {
            assert_eq!(ver(c, &[]), Err(Recusa::Nulo));
            assert_eq!(ver(c, &[0x1_0077]), Err(Recusa::Desconhecido(0x1_0077)));
            assert_eq!(ver(c, &[0x0201_0000]), Err(Recusa::Xbox(0x0201_0000)));
            assert_eq!(ver(c, &[0x0101_0000]), Err(Recusa::Desconhecido(0x0101_0000)));
            assert_eq!(ver(c, &[0x2_0000]), Err(Recusa::Efeito(0x2_0000)));
            // O tipo tem 64 bits: os de cima não se perdem.
            assert_eq!(ver(c, &[1 << 32 | AUMENTO]), Err(Recusa::Desconhecido(1 << 32 | AUMENTO)));
        }
        // Certo numa chamada, errado na outra.
        assert_eq!(ver(Criar, &[0x1_0001]), Err(Recusa::Desconhecido(0x1_0001)));
        assert_eq!(ver(Despachar, &[AUMENTO]), Err(Recusa::Desconhecido(AUMENTO)));
        // O encadeado conta tanto como o da frente.
        assert_eq!(ver(Criar, &[AUMENTO, 0x0200_0002]), Err(Recusa::Xbox(0x0200_0002)));
        assert_eq!(ver(Criar, &[AUMENTO, 0x2, 0x3]), Err(Recusa::Desconhecido(0x3)));
        assert_eq!(ver(Despachar, &[0x1_0001, 0x2]), Err(Recusa::Desconhecido(0x2)));
    }

    #[test]
    fn tipo_repetido_nao_passa() {
        assert_eq!(ver(Criar, &[AUMENTO, 0x2, 0x2]), Err(Recusa::Repetido(0x2)));
        assert_eq!(ver(Criar, &[AUMENTO, 0x5, 0x2, 0x5]), Err(Recusa::Repetido(0x5)));
        assert_eq!(ver(Consultar, &[VERSOES + 2, 0x2, 0x2]), Err(Recusa::Repetido(0x2)));
        assert_eq!(ver(Criar, &[AUMENTO, AUMENTO]), Err(Recusa::Desconhecido(AUMENTO)));
    }

    #[test]
    fn corrente_em_circulo_acaba() {
        let mut a = Cabecalho { tipo: 0x2, proximo: std::ptr::null() };
        a.proximo = &raw const a;
        let c = Cabecalho { tipo: AUMENTO, proximo: &raw const a };
        // SAFETY: os dois vivem até o fim.
        assert_eq!(unsafe { conferir(Criar, &c) }, Err(Recusa::Repetido(0x2)));
    }

    #[test]
    fn versoes_so_do_que_ha() {
        #[repr(C)]
        struct Pede(Cabecalho, u64);
        for (tipo, r) in [(AUMENTO, Ok(())), (0x2_0000, Err(Recusa::Efeito(0x2_0000))), (0x0201_0000, Err(Recusa::Xbox(0x0201_0000)))] {
            let p = Pede(Cabecalho { tipo: VERSOES, proximo: std::ptr::null() }, tipo);
            // SAFETY: a disposição do `ffxQueryDescGetVersions` até ao que se lê.
            assert_eq!(unsafe { conferir(Consultar, (&raw const p).cast()) }, r);
        }
    }

    #[test]
    fn codigos_do_cabecalho_oficial() {
        assert_eq!([Recusa::Nulo, Recusa::Repetido(0), Recusa::Memoria].map(|r| r.codigo()), [6; 3]);
        assert_eq!((Recusa::Xbox(0).codigo(), Recusa::Efeito(0).codigo(), Recusa::Desconhecido(0).codigo()), (2, 2, 2));
    }
}

use std::ffi::c_void;

use windows::Win32::System::Diagnostics::Debug::{
    FlushInstructionCache, IMAGE_RUNTIME_FUNCTION_ENTRY, RtlAddFunctionTable, RtlDeleteFunctionTable,
};
use windows::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_NOACCESS,
    PAGE_PROTECTION_FLAGS, PAGE_READONLY, PAGE_READWRITE, VirtualAlloc, VirtualFree, VirtualProtect,
};
use windows::Win32::System::Threading::GetCurrentProcess;

use crate::pe::{Erro, Imagem, Nome, Secao};
use crate::tls::Vaga;

fn sistema(e: windows::core::Error) -> Erro {
    Erro::Sistema(e.to_string())
}

fn protecao(s: &Secao) -> PAGE_PROTECTION_FLAGS {
    match (s.executa, s.escreve, s.le) {
        (true, true, _) => PAGE_EXECUTE_READWRITE,
        (true, false, true) => PAGE_EXECUTE_READ,
        (true, false, false) => PAGE_EXECUTE,
        (false, true, _) => PAGE_READWRITE,
        (false, false, true) => PAGE_READONLY,
        (false, false, false) => PAGE_NOACCESS,
    }
}

/// Um módulo mapeado, com as importações ligadas e as proteções aplicadas.
pub struct Modulo {
    base: *mut c_void,
    tamanho: usize,
    entrada: u32,
    excecoes: Option<*const IMAGE_RUNTIME_FUNCTION_ENTRY>,
    tls: Option<Vaga>,
}

impl Modulo {
    pub fn carregar(arquivo: &[u8], dono: impl FnMut(&str, Nome) -> Option<u64>) -> Result<Self, Erro> {
        // SAFETY: uma reserva nova, sem endereço pedido.
        Self::com(arquivo, false, dono, |n| unsafe { VirtualAlloc(None, n, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) })
    }

    /// Aceita importação adiada: `dono` tem de responder também por `GetProcAddress`, que é por onde o programa as liga.
    pub fn carregar_com_adiadas(arquivo: &[u8], dono: impl FnMut(&str, Nome) -> Option<u64>) -> Result<Self, Erro> {
        // SAFETY: como acima.
        Self::com(arquivo, true, dono, |n| unsafe { VirtualAlloc(None, n, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) })
    }

    /// `reservar` dá `n` bytes de `VirtualAlloc`, zerados, ou nulo.
    fn com(arquivo: &[u8], adiadas: bool, dono: impl FnMut(&str, Nome) -> Option<u64>, reservar: impl FnOnce(usize) -> *mut c_void) -> Result<Self, Erro> {
        let im = Imagem::ler(arquivo)?;
        if !adiadas && !im.adiadas.is_empty() {
            return Err(Erro::ImportacoesAdiadas(im.adiadas));
        }
        let vaga = im.tls.map(Vaga::pedir).transpose()?;
        let base = reservar(im.tamanho as usize);
        if base.is_null() {
            return Err(sistema(windows::core::Error::from_thread()));
        }
        // Daqui em diante, um erro solta a reserva pelo `Drop`.
        let mut modulo = Self { base, tamanho: im.tamanho as usize, entrada: im.entrada, excecoes: None, tls: vaga };
        // SAFETY: a reserva acima, inteira, zerada e só nossa.
        let m = unsafe { std::slice::from_raw_parts_mut(base.cast::<u8>(), im.tamanho as usize) };
        im.montar(arquivo, m)?;
        im.relocar(m, base as u64)?;
        im.importar(m, dono)?;
        im.conferir_avisos(m, base as u64)?;
        let mut antes = PAGE_PROTECTION_FLAGS::default();
        // SAFETY: `Imagem::ler` conferiu que cada faixa está dentro da reserva.
        unsafe {
            VirtualProtect(base, im.cabecalhos as usize, PAGE_READONLY, &mut antes).map_err(sistema)?;
            for s in im.secoes.iter().filter(|s| s.tamanho != 0) {
                VirtualProtect(base.add(s.rva as usize), s.tamanho as usize, protecao(s), &mut antes).map_err(sistema)?;
            }
            FlushInstructionCache(GetCurrentProcess(), Some(base), im.tamanho as usize).map_err(sistema)?;
            let (rva, tam) = im.excecoes;
            if tam != 0 {
                let tabela = base.add(rva as usize).cast::<IMAGE_RUNTIME_FUNCTION_ENTRY>();
                if !RtlAddFunctionTable(std::slice::from_raw_parts(tabela, tam as usize / 12), base as u64) {
                    return Err(Erro::Sistema("tabela de exceções".to_owned()));
                }
                modulo.excecoes = Some(tabela);
            }
            if let Some(v) = &modulo.tls {
                v.ligar(base)?;
            }
        }
        Ok(modulo)
    }

    /// Os endereços que são do módulo.
    pub fn faixa(&self) -> std::ops::Range<usize> {
        self.base as usize..self.base as usize + self.tamanho
    }

    /// Chama o ponto de entrada, sem argumentos, e espera ele voltar.
    ///
    /// # Safety
    /// Roda código nativo do módulo: ele tem de ser de confiança.
    pub unsafe fn executar(&self) -> u32 {
        // SAFETY: `Imagem::ler` conferiu que a entrada cai em código; o resto é de quem chama.
        unsafe {
            if let Some(v) = &self.tls {
                v.comecar();
            }
            let f: extern "system" fn() -> u32 = std::mem::transmute(self.base.add(self.entrada as usize));
            f()
        }
    }
}

impl Drop for Modulo {
    fn drop(&mut self) {
        if self.tls.as_mut().is_some_and(|v| !v.encerrar()) {
            return; // Uma thread ainda pode estar nele.
        }
        // SAFETY: a tabela e a reserva são deste objeto e saem uma vez só.
        unsafe {
            if let Some(t) = self.excecoes {
                RtlDeleteFunctionTable(t);
            }
            let _ = VirtualFree(self.base, 0, MEM_RELEASE);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::pe::testes::{AD_DIR, arquivo_adiadas};

    #[test]
    fn importacao_adiada_e_recusada_antes_de_haver_memoria() {
        let mut b = arquivo_adiadas();
        let r = Modulo::com(&b, false, |_, _| panic!("procurou uma função"), |_| panic!("reservou memória"));
        assert!(matches!(r.map(drop), Err(Erro::ImportacoesAdiadas(n)) if n == ["fixture.dll!Dia", "fixture.dll!#7"]));
        // O mesmo arquivo sem o diretório chega à reserva: é ele que o segura.
        b[AD_DIR..AD_DIR + 8].fill(0);
        let mut pedido = 0;
        let r = Modulo::com(&b, false, |_, _| None, |n| {
            pedido = n;
            std::ptr::null_mut()
        });
        assert!(matches!(r.map(drop), Err(Erro::Sistema(_))));
        assert_eq!(pedido, 0x3000);
    }
}

//! Sessão exclusiva do consumidor Windows próprio. Só a janela Fruki pode
//! chamar `apresentar`, nativo verifica HWND/PID/thread/foco. Nenhum import PE.
use std::{marker::PhantomData, rc::Rc};
use crate::fruki_base_host;

unsafe extern "C" {
    fn fruki_ui_host_abrir() -> u64;
    fn fruki_ui_host_fechar(geracao: u64);
    fn fruki_ui_host_pendente(geracao: u64) -> bool;
    fn fruki_ui_host_dialogo(geracao: u64, janela: usize) -> u32;
}

pub struct Session<'a> {
    geracao: u64,
    _base: PhantomData<&'a fruki_base_host::Session>,
    _thread: PhantomData<Rc<()>>,
}

impl<'a> Session<'a> {
    pub fn open(_base: &'a fruki_base_host::Session) -> Result<Self, &'static str> {
        // SAFETY: API privada, sem ponteiros. Nativo é dono exclusivo e guarda
        // só cookie de geração, não referência de Rust.
        let g = unsafe { fruki_ui_host_abrir() };
        if g == 0 { return Err("sessão UI ocupada ou indisponível"); }
        Ok(Self { geracao: g, _base: PhantomData, _thread: PhantomData })
    }
    /// Token não é dono; depois de Drop o nativo recusa a geração.
    pub fn consumer(&self) -> Consumer {
        Consumer { geracao: self.geracao, _thread: PhantomData }
    }
}
impl Drop for Session<'_> {
    fn drop(&mut self) {
        // SAFETY: fecha somente nossa geração, cancela pedidos inclusive não
        // despachados, antes da base emprestada poder ser destruída.
        unsafe { fruki_ui_host_fechar(self.geracao) };
    }
}

#[derive(Clone, Copy)]
pub struct Consumer { geracao: u64, _thread: PhantomData<Rc<()>> }
impl Consumer {
    pub fn pendente(self) -> bool {
        // SAFETY: sem ponteiros; geração antiga não é aceita.
        unsafe { fruki_ui_host_pendente(self.geracao) }
    }
    /// Modal de um pedido da janela própria, se existe/está em foco. Nenhuma
    /// seleção simulada: nativo confirma ação ou aborta, mesmo se indisponível.
    pub fn apresentar(self, janela: usize) -> bool {
        // SAFETY: HWND é token de sistema, nativo verifica IsWindow, PID e
        // thread atuais, janela raiz e foco; não se desreferencia esse inteiro.
        unsafe { fruki_ui_host_dialogo(self.geracao, janela) != 0 }
    }
}

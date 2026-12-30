//! `XGameSave` por cima de uma pasta nossa, com as assinaturas publicadas em docs.xbox.com, e, em `local`,
//! a `XPersistentLocalStorage`.
//!
//! As alças são números que nunca se repetem, e não ponteiros: usar uma já fechada dá erro, não memória solta.

mod loja;
pub mod local;

use loja::{Falha, Loja, Mudancas, Resumo};
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

pub type Alca = *mut c_void;

/// Diz de quem é a alça de usuário que o programa entregou. Devolve 0 se não a conhece.
pub type QuemE = extern "C" fn(usuario: Alca, contexto: *mut c_void) -> u64;

#[repr(C)]
pub struct XGameSaveBlobInfo {
    pub name: *const c_char,
    pub size: u32,
}

#[repr(C)]
pub struct XGameSaveBlob {
    pub info: XGameSaveBlobInfo,
    pub data: *mut u8,
}

#[repr(C)]
pub struct XGameSaveContainerInfo {
    pub name: *const c_char,
    pub display_name: *const c_char,
    pub blob_count: u32,
    pub total_size: u64,
    pub last_modified_time: i64,
    pub needs_sync: bool,
}

pub type AoRecipiente = extern "C" fn(*const XGameSaveContainerInfo, *mut c_void) -> bool;
pub type AoDado = extern "C" fn(*const XGameSaveBlobInfo, *mut c_void) -> bool;

type Espaco = Arc<Mutex<Loja>>;

struct Anfitriao {
    raiz: PathBuf,
    quem: QuemE,
    contexto: usize,
}

struct Recipiente {
    provedor: u64,
    nome: Vec<u8>,
}

struct Atualizacao {
    provedor: u64,
    nome: Vec<u8>,
    exibido: Vec<u8>,
    mudancas: Mudancas,
    bytes: usize,
    recusa: Option<Falha>,
}

#[derive(Default)]
struct Estado {
    anfitriao: Option<Anfitriao>,
    ultima: u64,
    // Ficam abertas até o processo acabar: fechar e reabrir com uma gravação em curso não disputa a trava.
    lojas: HashMap<PathBuf, Espaco>,
    provedores: HashMap<u64, Espaco>,
    recipientes: HashMap<u64, Recipiente>,
    // `None` depois de enviada: a alça existe até ser fechada, e não serve mais.
    atualizacoes: HashMap<u64, Option<Atualizacao>>,
}

static ESTADO: LazyLock<Mutex<Estado>> = LazyLock::new(Mutex::default);

fn estado() -> MutexGuard<'static, Estado> {
    ESTADO.lock().unwrap_or_else(PoisonError::into_inner)
}

fn fechado(e: &Espaco) -> MutexGuard<'_, Loja> {
    e.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Estado {
    fn nova(&mut self) -> u64 {
        self.ultima += 1;
        self.ultima
    }

    fn provedor(&self, a: Alca) -> Result<Espaco, Falha> {
        self.provedores.get(&(a as u64)).cloned().ok_or(Falha::ALCA)
    }

    fn recipiente(&self, a: Alca) -> Result<(Espaco, &Recipiente), Falha> {
        let r = self.recipientes.get(&(a as u64)).ok_or(Falha::ALCA)?;
        Ok((self.provedores.get(&r.provedor).cloned().ok_or(Falha::EXPIROU)?, r))
    }

    fn atualizacao(&mut self, a: Alca) -> Result<&mut Atualizacao, Falha> {
        let u = self.atualizacoes.get_mut(&(a as u64)).ok_or(Falha::ALCA)?.as_mut().ok_or(Falha::EXPIROU)?;
        if self.provedores.contains_key(&u.provedor) { Ok(u) } else { Err(Falha::EXPIROU) }
    }
}

/// Os números de `XSystemHandleType`.
const RECIPIENTE: u32 = 2;
const PROVEDOR: u32 = 3;
const ATUALIZACAO: u32 = 4;

pub type AoMudarAlca = extern "C" fn(alca: Alca, tipo: u32, motivo: u32);
pub type AoErrar = extern "C" fn(erro: i32, mensagem: *const c_char);
static OBSERVADOR: Mutex<(Option<AoMudarAlca>, Option<AoErrar>)> = Mutex::new((None, None));

fn observador() -> (Option<AoMudarAlca>, Option<AoErrar>) {
    *OBSERVADOR.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Do anfitrião, antes de o programa rodar: quem quer saber de alças criadas (0) e fechadas (1), e de alça inválida.
/// São chamados sem trava nossa na mão. No `base`: `fruki_base_alca` e `fruki_base_erro`.
#[unsafe(no_mangle)]
pub extern "C" fn fruki_salvos_observar(ao_mudar: Option<AoMudarAlca>, ao_errar: Option<AoErrar>) {
    *OBSERVADOR.lock().unwrap_or_else(PoisonError::into_inner) = (ao_mudar, ao_errar);
}

fn responder(r: Result<(), Falha>) -> i32 {
    let erro = r.err().map_or(0, |f| f.0 as i32);
    if erro == Falha::ALCA.0 as i32
        && let Some(f) = observador().1
    {
        f(erro, c"XGameSave: alça que não existe ou já foi fechada".as_ptr());
    }
    erro
}

/// Fechar nula não é nada; fechar uma que não existe é erro do programa.
fn fechar(alca: Alca, tipo: u32, tirou: bool) {
    if tirou {
        if let Some(f) = observador().0 {
            f(alca, tipo, 1);
        }
    } else if !alca.is_null() {
        responder(Err(Falha::ALCA));
    }
}

unsafe fn texto<'a>(p: *const c_char) -> Result<&'a [u8], Falha> {
    if p.is_null() { Err(Falha::ARGUMENTO) } else { Ok(unsafe { CStr::from_ptr(p) }.to_bytes()) }
}

unsafe fn texto_ou_vazio<'a>(p: *const c_char) -> &'a [u8] {
    unsafe { texto(p) }.unwrap_or(b"")
}

/// A saída fica nula em caso de erro, como as folhas pedem.
unsafe fn entregar(saida: *mut Alca, tipo: u32, r: impl FnOnce() -> Result<u64, Falha>) -> i32 {
    if saida.is_null() {
        return Falha::ARGUMENTO.0 as i32;
    }
    let r = r();
    if let (Ok(n), Some(f)) = (&r, observador().0) {
        f(*n as Alca, tipo, 0);
    }
    unsafe { saida.write(r.as_ref().map_or(0, |n| *n) as Alca) };
    responder(r.map(drop))
}

/// Regra da folha de `XGameSaveCreateContainer`.
fn nome_certo(nome: &[u8]) -> Result<(), Falha> {
    let corte = nome.iter().rposition(|&b| b == b'/').map_or(0, |i| i + 1);
    let (caminho, arquivo) = nome.split_at(corte);
    let letra = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_';
    let certo = nome.len() <= 256
        && caminho.iter().all(|b| letra(b) || *b == b'/')
        && arquivo.iter().all(|b| letra(b) || matches!(b, b'.' | b'-'))
        && !arquivo.is_empty()
        && !arquivo.ends_with(b".")
        && !arquivo.windows(2).any(|d| d == b"..");
    if certo { Ok(()) } else { Err(Falha::NOME) }
}

fn guid(t: &[u8]) -> bool {
    t.len() == 36 && t.iter().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { *b == b'-' } else { b.is_ascii_hexdigit() })
}

/// Do anfitrião, antes de o programa rodar: onde guardar (caminho UTF-8) e quem é cada usuário.
/// Sem isto, abrir o provedor dá `E_GS_NO_ACCESS`.
///
/// # Safety
/// `raiz` termina em zero; `quem` e `contexto` valem até o fim do processo, de qualquer thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fruki_salvos_configurar(raiz: *const c_char, quem: Option<QuemE>, contexto: *mut c_void) -> i32 {
    responder((|| {
        let raiz = PathBuf::from(str::from_utf8(unsafe { texto(raiz) }?).map_err(|_| Falha::ARGUMENTO)?);
        let quem = quem.filter(|_| raiz.is_absolute()).ok_or(Falha::ARGUMENTO)?;
        estado().anfitriao = Some(Anfitriao { raiz, quem, contexto: contexto as usize });
        Ok(())
    })())
}

/// # Safety
/// Como a folha: `scid` termina em zero e `saida` recebe a alça.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn XGameSaveInitializeProvider(usuario: Alca, scid: *const c_char, _sync_on_demand: bool, saida: *mut Alca) -> i32 {
    unsafe {
        entregar(saida, PROVEDOR, || {
            let scid = texto(scid)?;
            if usuario.is_null() || !guid(scid) {
                return Err(Falha::ARGUMENTO);
            }
            let (raiz, quem, contexto) = {
                let e = estado();
                let a = e.anfitriao.as_ref().ok_or(Falha::SEM_ACESSO)?;
                (a.raiz.clone(), a.quem, a.contexto)
            };
            let dono = quem(usuario, contexto as *mut c_void);
            if dono == 0 {
                return Err(Falha::SEM_ACESSO);
            }
            let scid = String::from_utf8_lossy(scid).to_ascii_lowercase();
            let pasta = raiz.join(format!("{dono:016x}_{scid}"));
            let mut e = estado();
            let espaco = match e.lojas.get(&pasta) {
                Some(l) => l.clone(),
                None => {
                    let l = Arc::new(Mutex::new(Loja::abrir(&pasta)?));
                    e.lojas.insert(pasta, l.clone());
                    l
                }
            };
            let n = e.nova();
            e.provedores.insert(n, espaco);
            Ok(n)
        })
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn XGameSaveCloseProvider(provedor: Alca) {
    let tirou = estado().provedores.remove(&(provedor as u64)).is_some();
    fechar(provedor, PROVEDOR, tirou);
}

/// # Safety
/// `restante` recebe o número.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn XGameSaveGetRemainingQuota(provedor: Alca, restante: *mut i64) -> i32 {
    responder((|| {
        if restante.is_null() {
            return Err(Falha::ARGUMENTO);
        }
        let espaco = estado().provedor(provedor)?;
        let n = fechado(&espaco).restante();
        unsafe { restante.write(n as i64) };
        Ok(())
    })())
}

/// # Safety
/// `nome` termina em zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn XGameSaveDeleteContainer(provedor: Alca, nome: *const c_char) -> i32 {
    responder((|| {
        let nome = unsafe { texto(nome) }?;
        nome_certo(nome)?;
        let espaco = estado().provedor(provedor)?;
        fechado(&espaco).apagar(nome)
    })())
}

/// Chama fora de qualquer trava: o programa pode voltar a nós de dentro do retorno.
fn mostrar(resumos: Vec<Resumo>, contexto: *mut c_void, chamar: AoRecipiente) {
    for r in resumos {
        // Nenhum dos dois tem zero no meio: vieram de texto terminado em zero.
        let (nome, exibido) = (CString::new(r.nome).unwrap_or_default(), CString::new(r.exibido).unwrap_or_default());
        let info = XGameSaveContainerInfo {
            name: nome.as_ptr(),
            display_name: exibido.as_ptr(),
            blob_count: r.quantos,
            total_size: r.total,
            last_modified_time: r.modificado,
            needs_sync: false,
        };
        if !chamar(&info, contexto) {
            break;
        }
    }
}

/// # Safety
/// `nome` termina em zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn XGameSaveGetContainerInfo(provedor: Alca, nome: *const c_char, contexto: *mut c_void, chamar: Option<AoRecipiente>) -> i32 {
    responder((|| {
        let (nome, chamar) = (unsafe { texto(nome) }?, chamar.ok_or(Falha::ARGUMENTO)?);
        nome_certo(nome)?;
        let espaco = estado().provedor(provedor)?;
        let r = fechado(&espaco).resumo(nome);
        mostrar(r.into_iter().collect(), contexto, chamar);
        Ok(())
    })())
}

/// # Safety
/// Como a folha.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn XGameSaveEnumerateContainerInfo(provedor: Alca, contexto: *mut c_void, chamar: Option<AoRecipiente>) -> i32 {
    unsafe { XGameSaveEnumerateContainerInfoByName(provedor, std::ptr::null(), contexto, chamar) }
}

/// # Safety
/// `prefixo` é nulo ou termina em zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn XGameSaveEnumerateContainerInfoByName(provedor: Alca, prefixo: *const c_char, contexto: *mut c_void, chamar: Option<AoRecipiente>) -> i32 {
    responder((|| {
        let chamar = chamar.ok_or(Falha::ARGUMENTO)?;
        let espaco = estado().provedor(provedor)?;
        let r = fechado(&espaco).resumos(unsafe { texto_ou_vazio(prefixo) });
        mostrar(r, contexto, chamar);
        Ok(())
    })())
}

/// # Safety
/// `nome` termina em zero e `saida` recebe a alça.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn XGameSaveCreateContainer(provedor: Alca, nome: *const c_char, saida: *mut Alca) -> i32 {
    unsafe {
        entregar(saida, RECIPIENTE, || {
            let nome = texto(nome)?;
            nome_certo(nome)?;
            let mut e = estado();
            e.provedor(provedor)?;
            let n = e.nova();
            e.recipientes.insert(n, Recipiente { provedor: provedor as u64, nome: nome.to_vec() });
            Ok(n)
        })
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn XGameSaveCloseContainer(recipiente: Alca) {
    let tirou = estado().recipientes.remove(&(recipiente as u64)).is_some();
    fechar(recipiente, RECIPIENTE, tirou);
}

/// # Safety
/// Como a folha.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn XGameSaveEnumerateBlobInfo(recipiente: Alca, contexto: *mut c_void, chamar: Option<AoDado>) -> i32 {
    unsafe { XGameSaveEnumerateBlobInfoByName(recipiente, std::ptr::null(), contexto, chamar) }
}

/// # Safety
/// `prefixo` é nulo ou termina em zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn XGameSaveEnumerateBlobInfoByName(recipiente: Alca, prefixo: *const c_char, contexto: *mut c_void, chamar: Option<AoDado>) -> i32 {
    responder((|| {
        let chamar = chamar.ok_or(Falha::ARGUMENTO)?;
        let (espaco, nome) = {
            let e = estado();
            let (espaco, r) = e.recipiente(recipiente)?;
            (espaco, r.nome.clone())
        };
        let dados = fechado(&espaco).dados(&nome, unsafe { texto_ou_vazio(prefixo) });
        for (n, size) in dados {
            let n = CString::new(n).unwrap_or_default();
            if !chamar(&XGameSaveBlobInfo { name: n.as_ptr(), size }, contexto) {
                break;
            }
        }
        Ok(())
    })())
}

/// O que a leitura pede: `sizeof(XGameSaveBlob)`, o nome com o zero e os bytes, por dado. É a conta do exemplo da folha.
///
/// # Safety
/// `nomes` é nulo (todos) ou tem `*quantos` textos; `quantos` e `tamanho` recebem os números.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fruki_salvos_tamanho(recipiente: Alca, nomes: *const *const c_char, quantos: *mut u32, tamanho: *mut usize) -> i32 {
    responder((|| {
        if quantos.is_null() || tamanho.is_null() {
            return Err(Falha::ARGUMENTO);
        }
        let (espaco, nome) = alvo(recipiente)?;
        let pedido = unsafe { pedidos(&fechado(&espaco), &nome, nomes, *quantos) }?;
        unsafe {
            quantos.write(pedido.len() as u32);
            tamanho.write(ocupa(&pedido));
        }
        Ok(())
    })())
}

fn alvo(recipiente: Alca) -> Result<(Espaco, Vec<u8>), Falha> {
    let e = estado();
    let (espaco, r) = e.recipiente(recipiente)?;
    Ok((espaco, r.nome.clone()))
}

fn ocupa(pedido: &[(Vec<u8>, u32)]) -> usize {
    pedido.iter().map(|(n, t)| size_of::<XGameSaveBlob>() + n.len() + 1 + *t as usize).sum()
}

unsafe fn pedidos(loja: &Loja, nome: &[u8], nomes: *const *const c_char, quantos: u32) -> Result<Vec<(Vec<u8>, u32)>, Falha> {
    if nomes.is_null() {
        return Ok(loja.dados(nome, b""));
    }
    (0..quantos as usize)
        .map(|i| {
            let n = unsafe { texto(*nomes.add(i)) }?;
            Ok((n.to_vec(), loja.tamanho(nome, n)?))
        })
        .collect()
}

/// # Safety
/// `nomes` é nulo (todos) ou tem `*quantos` textos; `saida` tem `tamanho` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn XGameSaveReadBlobData(recipiente: Alca, nomes: *const *const c_char, quantos: *mut u32, tamanho: usize, saida: *mut XGameSaveBlob) -> i32 {
    responder((|| {
        if quantos.is_null() || (saida.is_null() && tamanho != 0) || !saida.is_aligned() {
            return Err(Falha::ARGUMENTO);
        }
        let (espaco, nome) = alvo(recipiente)?;
        let loja = fechado(&espaco);
        let pedido = unsafe { pedidos(&loja, &nome, nomes, *quantos) }?;
        if tamanho < ocupa(&pedido) {
            return Err(Falha::BUFFER);
        }
        // Tudo lido e conferido antes de tocar na memória do programa.
        let lidos = pedido.iter().map(|(n, _)| loja.ler(&nome, n)).collect::<Result<Vec<_>, _>>()?;
        let mut p = unsafe { saida.add(pedido.len()) }.cast::<u8>();
        for (i, ((n, size), bytes)) in pedido.iter().zip(&lidos).enumerate() {
            unsafe {
                let name = p.cast::<c_char>();
                p.copy_from_nonoverlapping(n.as_ptr(), n.len());
                p.add(n.len()).write(0);
                let data = p.add(n.len() + 1);
                data.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
                saida.add(i).write(XGameSaveBlob { info: XGameSaveBlobInfo { name, size: *size }, data });
                p = data.add(bytes.len());
            }
        }
        unsafe { quantos.write(pedido.len() as u32) };
        Ok(())
    })())
}

/// # Safety
/// `exibido` termina em zero e `saida` recebe a alça.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn XGameSaveCreateUpdate(recipiente: Alca, exibido: *const c_char, saida: *mut Alca) -> i32 {
    unsafe {
        entregar(saida, ATUALIZACAO, || {
            let exibido = texto(exibido)?.to_vec();
            let mut e = estado();
            let (_, r) = e.recipiente(recipiente)?;
            let u = Atualizacao { provedor: r.provedor, nome: r.nome.clone(), exibido, mudancas: Mudancas::new(), bytes: 0, recusa: None };
            let n = e.nova();
            e.atualizacoes.insert(n, Some(u));
            Ok(n)
        })
    }
}

/// Uma recusa aqui vale também no envio: quem ignorar o erro não grava metade do que pediu.
fn mudar(atualizacao: Alca, nome: Result<&[u8], Falha>, dado: Result<Option<&[u8]>, Falha>) -> i32 {
    responder((|| {
        let mut e = estado();
        let u = e.atualizacao(atualizacao)?;
        let r = (|| {
            let (nome, dado) = (nome?, dado?);
            let bytes = u.bytes.saturating_add(dado.map_or(0, <[u8]>::len));
            if bytes > loja::MAXIMO_POR_ATUALIZACAO {
                return Err(Falha::GRANDE);
            }
            // Uma mudança por dado em cada atualização.
            if nome.is_empty() || u.mudancas.contains_key(nome) {
                return Err(Falha::ARGUMENTO);
            }
            u.bytes = bytes;
            u.mudancas.insert(nome.to_vec(), dado.map(<[u8]>::to_vec));
            Ok(())
        })();
        u.recusa = u.recusa.or(r.err());
        r
    })())
}

/// # Safety
/// `nome` termina em zero; `dado` tem `tamanho` bytes, que são copiados aqui.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn XGameSaveSubmitBlobWrite(atualizacao: Alca, nome: *const c_char, dado: *const u8, tamanho: usize) -> i32 {
    let dado = match (dado.is_null(), tamanho) {
        (_, 0) => Ok(Some(&[][..])),
        (true, _) => Err(Falha::ARGUMENTO),
        (_, n) if n > loja::MAXIMO_POR_ATUALIZACAO => Err(Falha::GRANDE),
        (_, n) => Ok(Some(unsafe { std::slice::from_raw_parts(dado, n) })),
    };
    mudar(atualizacao, unsafe { texto(nome) }, dado)
}

/// # Safety
/// `nome` termina em zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn XGameSaveSubmitBlobDelete(atualizacao: Alca, nome: *const c_char) -> i32 {
    mudar(atualizacao, unsafe { texto(nome) }, Ok(None))
}

#[unsafe(no_mangle)]
pub extern "C" fn XGameSaveSubmitUpdate(atualizacao: Alca) -> i32 {
    responder((|| {
        let (espaco, u) = {
            let mut e = estado();
            let provedor = e.atualizacao(atualizacao)?.provedor;
            let espaco = e.provedores[&provedor].clone();
            (espaco, e.atualizacoes.get_mut(&(atualizacao as u64)).and_then(Option::take).ok_or(Falha::EXPIROU)?)
        };
        match u.recusa {
            Some(f) => Err(f),
            None => fechado(&espaco).aplicar(&u.nome, &u.exibido, &u.mudancas),
        }
    })())
}

#[unsafe(no_mangle)]
pub extern "C" fn XGameSaveCloseUpdate(atualizacao: Alca) {
    let tirou = estado().atualizacoes.remove(&(atualizacao as u64)).is_some();
    fechar(atualizacao, ATUALIZACAO, tirou);
}

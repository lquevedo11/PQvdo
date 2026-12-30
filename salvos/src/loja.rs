//! O espaço de um usuário em disco: recipientes com dados nomeados, trocados por inteiro ou nem um pouco.
//!
//! Cada recipiente é um índice (`<n>.fri`) que aponta para arquivos de dados (`<n>.frd`) nunca reescritos.
//! Uma atualização grava dados novos, grava o índice novo ao lado e troca um pelo outro: a troca é o instante
//! em que ela passa a valer. O que sobrar de uma atualização interrompida sai na abertura seguinte.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Falha(pub u32);

impl Falha {
    pub const ARGUMENTO: Self = Self(0x8007_0057);
    /// `HRESULT_FROM_WIN32(ERROR_SHARING_VIOLATION)`: outro processo está com o espaço.
    pub const EM_USO: Self = Self(0x8007_0020);
    /// `HRESULT_FROM_WIN32(ERROR_FILE_CORRUPT)`
    pub const CORROMPIDO: Self = Self(0x8007_0570);
    pub const ALCA: Self = Self(0x8924_010C);
    pub const NOME: Self = Self(0x8083_0001);
    pub const SEM_ACESSO: Self = Self(0x8083_0002);
    pub const SEM_ESPACO: Self = Self(0x8083_0003);
    pub const GRANDE: Self = Self(0x8083_0005);
    pub const COTA: Self = Self(0x8083_0006);
    pub const BUFFER: Self = Self(0x8083_0007);
    pub const SEM_DADO: Self = Self(0x8083_0008);
    pub const EXPIROU: Self = Self(0x8083_000D);
}

impl From<io::Error> for Falha {
    fn from(e: io::Error) -> Self {
        match (e.kind(), e.raw_os_error()) {
            (io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded, _) => Self::SEM_ESPACO,
            (_, Some(n @ 1..=0xFFFF)) if cfg!(windows) => Self(0x8007_0000 | n as u32),
            _ => Self(0x8000_4005),
        }
    }
}

pub const MAXIMO_POR_ATUALIZACAO: usize = 16 << 20;
pub const COTA: u64 = 256 << 20;
const MARCA: &[u8; 8] = b"FRUKSAV1";

pub type Mudancas = BTreeMap<Vec<u8>, Option<Vec<u8>>>;

#[derive(Clone, Debug)]
struct Dado {
    arquivo: u64,
    tamanho: u32,
    crc: u32,
}

#[derive(Clone, Debug)]
struct Recipiente {
    arquivo: u64,
    exibido: Vec<u8>,
    modificado: i64,
    dados: BTreeMap<Vec<u8>, Dado>,
}

impl Recipiente {
    fn total(&self) -> u64 {
        self.dados.values().map(|d| d.tamanho as u64).sum()
    }
}

pub struct Resumo {
    pub nome: Vec<u8>,
    pub exibido: Vec<u8>,
    pub quantos: u32,
    pub total: u64,
    pub modificado: i64,
}

pub struct Loja {
    pasta: PathBuf,
    proximo: u64,
    recipientes: BTreeMap<Vec<u8>, Recipiente>,
    // Solta sozinha quando o processo acaba, mesmo derrubado.
    _trava: File,
}

impl Loja {
    pub fn abrir(pasta: &Path) -> Result<Self, Falha> {
        fs::create_dir_all(pasta)?;
        // No Windows devolve a forma `\\?\`, que não tem o limite de 260 letras.
        let pasta = fs::canonicalize(pasta)?;
        let trava = File::options().create(true).truncate(false).write(true).open(pasta.join("trava"))?;
        match trava.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(Falha::EM_USO),
            Err(TryLockError::Error(e)) => return Err(e.into()),
        }
        let mut loja = Self { pasta, proximo: 1, recipientes: BTreeMap::new(), _trava: trava };
        let mut soltos = Vec::new();
        for item in fs::read_dir(&loja.pasta)? {
            let caminho = item?.path();
            let Some((numero, tipo)) = nosso(&caminho) else { continue };
            loja.proximo = loja.proximo.max(numero.checked_add(1).ok_or(Falha::CORROMPIDO)?);
            if tipo != "fri" {
                soltos.push((numero, caminho));
                continue;
            }
            let (nome, r) = ler_indice(numero, &fs::read(&caminho)?).ok_or(Falha::CORROMPIDO)?;
            for d in r.dados.values() {
                match fs::metadata(loja.caminho(d.arquivo, "frd")) {
                    Ok(m) if m.len() == d.tamanho as u64 => {}
                    Ok(_) => return Err(Falha::CORROMPIDO),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(Falha::CORROMPIDO),
                    Err(e) => return Err(e.into()),
                }
            }
            if loja.recipientes.insert(nome, r).is_some() {
                return Err(Falha::CORROMPIDO);
            }
        }
        // Só aqui, com todos os índices lidos e certos: com um ilegível, um arquivo solto pode ser dele.
        let em_uso: BTreeSet<u64> = loja.recipientes.values().flat_map(|r| r.dados.values().map(|d| d.arquivo)).collect();
        for (numero, caminho) in soltos {
            if !em_uso.contains(&numero) || caminho.extension().is_some_and(|e| e == "tmp") {
                let _ = fs::remove_file(caminho);
            }
        }
        Ok(loja)
    }

    fn caminho(&self, numero: u64, tipo: &str) -> PathBuf {
        self.pasta.join(format!("{numero:016x}.{tipo}"))
    }

    fn numerar(&mut self) -> u64 {
        self.proximo += 1;
        self.proximo - 1
    }

    pub fn restante(&self) -> u64 {
        COTA.saturating_sub(self.recipientes.values().map(Recipiente::total).sum())
    }

    pub fn resumos(&self, prefixo: &[u8]) -> Vec<Resumo> {
        self.recipientes.iter().filter(|(n, _)| n.starts_with(prefixo)).map(|(n, r)| resumo(n, r)).collect()
    }

    pub fn resumo(&self, nome: &[u8]) -> Option<Resumo> {
        self.recipientes.get(nome).map(|r| resumo(nome, r))
    }

    /// Nome e tamanho de cada dado. Recipiente que ainda não foi gravado não tem nenhum.
    pub fn dados(&self, nome: &[u8], prefixo: &[u8]) -> Vec<(Vec<u8>, u32)> {
        let Some(r) = self.recipientes.get(nome) else { return Vec::new() };
        r.dados.iter().filter(|(n, _)| n.starts_with(prefixo)).map(|(n, d)| (n.clone(), d.tamanho)).collect()
    }

    pub fn tamanho(&self, nome: &[u8], dado: &[u8]) -> Result<u32, Falha> {
        Ok(self.achar(nome, dado)?.tamanho)
    }

    pub fn ler(&self, nome: &[u8], dado: &[u8]) -> Result<Vec<u8>, Falha> {
        let d = self.achar(nome, dado)?;
        let lido = fs::read(self.caminho(d.arquivo, "frd"))?;
        if lido.len() != d.tamanho as usize || crc32(&lido) != d.crc {
            return Err(Falha::CORROMPIDO);
        }
        Ok(lido)
    }

    fn achar(&self, nome: &[u8], dado: &[u8]) -> Result<&Dado, Falha> {
        self.recipientes.get(nome).and_then(|r| r.dados.get(dado)).ok_or(Falha::SEM_DADO)
    }

    /// Tudo ou nada. Com erro, o recipiente fica como estava, em memória e em disco.
    pub fn aplicar(&mut self, nome: &[u8], exibido: &[u8], mudancas: &Mudancas) -> Result<(), Falha> {
        let antigo = self.recipientes.get(nome).cloned();
        let mut novo = antigo.clone().unwrap_or(Recipiente { arquivo: 0, exibido: Vec::new(), modificado: 0, dados: BTreeMap::new() });
        let antes = novo.total();
        for (n, m) in mudancas {
            match m {
                Some(b) => {
                    let tamanho = u32::try_from(b.len()).map_err(|_| Falha::GRANDE)?;
                    novo.dados.insert(n.clone(), Dado { arquivo: 0, tamanho, crc: crc32(b) });
                }
                None => {
                    novo.dados.remove(n);
                }
            }
        }
        if novo.total() > self.restante() + antes {
            return Err(Falha::COTA);
        }
        if novo.arquivo == 0 {
            novo.arquivo = self.numerar();
        }
        novo.exibido = exibido.to_vec();
        novo.modificado = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let mut criados = Vec::new();
        for (n, m) in mudancas {
            if m.is_some() {
                let numero = self.numerar();
                novo.dados.get_mut(n).unwrap().arquivo = numero;
                criados.push(self.caminho(numero, "frd"));
            }
        }
        let provisorio = self.caminho(novo.arquivo, "tmp");
        let gravado = (|| -> io::Result<()> {
            for (caminho, bytes) in criados.iter().zip(mudancas.values().flatten()) {
                gravar(caminho, bytes)?;
            }
            gravar(&provisorio, &escrever_indice(nome, &novo))?;
            assentar(&self.pasta)?;
            trocar(&provisorio, &self.caminho(novo.arquivo, "fri"))
        })();
        if let Err(e) = gravado {
            for c in criados.iter().chain([&provisorio]) {
                let _ = fs::remove_file(c);
            }
            return Err(e.into());
        }
        // Já vale. O que vem agora é limpeza, e a abertura seguinte a repete se faltar.
        let _ = assentar(&self.pasta);
        for (n, d) in antigo.iter().flat_map(|r| &r.dados) {
            if mudancas.contains_key(n) {
                let _ = fs::remove_file(self.caminho(d.arquivo, "frd"));
            }
        }
        self.recipientes.insert(nome.to_vec(), novo);
        Ok(())
    }

    pub fn apagar(&mut self, nome: &[u8]) -> Result<(), Falha> {
        let Some(r) = self.recipientes.get(nome) else { return Ok(()) };
        passo()?;
        fs::remove_file(self.caminho(r.arquivo, "fri"))?;
        let _ = assentar(&self.pasta);
        for d in r.dados.values() {
            let _ = fs::remove_file(self.caminho(d.arquivo, "frd"));
        }
        self.recipientes.remove(nome);
        Ok(())
    }
}

fn resumo(nome: &[u8], r: &Recipiente) -> Resumo {
    Resumo { nome: nome.to_vec(), exibido: r.exibido.clone(), quantos: r.dados.len() as u32, total: r.total(), modificado: r.modificado }
}

/// Só os nomes que nós damos; o resto da pasta não é tocado.
fn nosso(caminho: &Path) -> Option<(u64, &str)> {
    let (numero, tipo) = caminho.file_name()?.to_str()?.split_once('.')?;
    let certo = numero.len() == 16 && matches!(tipo, "fri" | "frd" | "tmp");
    certo.then(|| u64::from_str_radix(numero, 16).ok()).flatten().map(|n| (n, tipo))
}

fn gravar(caminho: &Path, bytes: &[u8]) -> io::Result<()> {
    passo()?;
    let mut a = File::create(caminho)?;
    passo()?;
    a.write_all(bytes)?;
    passo()?;
    a.sync_all()
}

#[cfg(windows)]
fn trocar(de: &Path, para: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(de: *const u16, para: *const u16, modo: u32) -> i32;
    }
    passo()?;
    let largo = |c: &Path| c.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    // MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH
    if unsafe { MoveFileExW(largo(de).as_ptr(), largo(para).as_ptr(), 1 | 8) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(windows))]
fn trocar(de: &Path, para: &Path) -> io::Result<()> {
    passo()?;
    fs::rename(de, para)
}

/// Fora do Windows, a entrada na pasta só fica no disco depois disto.
fn assentar(_pasta: &Path) -> io::Result<()> {
    passo()?;
    #[cfg(not(windows))]
    File::open(_pasta)?.sync_all()?;
    Ok(())
}

fn escrever_indice(nome: &[u8], r: &Recipiente) -> Vec<u8> {
    let mut c = Vec::new();
    let texto = |c: &mut Vec<u8>, t: &[u8]| {
        c.extend((t.len() as u32).to_le_bytes());
        c.extend(t);
    };
    texto(&mut c, nome);
    texto(&mut c, &r.exibido);
    c.extend(r.modificado.to_le_bytes());
    c.extend((r.dados.len() as u32).to_le_bytes());
    for (n, d) in &r.dados {
        texto(&mut c, n);
        c.extend(d.arquivo.to_le_bytes());
        c.extend(d.tamanho.to_le_bytes());
        c.extend(d.crc.to_le_bytes());
    }
    [MARCA.as_slice(), &crc32(&c).to_le_bytes(), &c].concat()
}

fn ler_indice(arquivo: u64, bytes: &[u8]) -> Option<(Vec<u8>, Recipiente)> {
    fn tirar<'a>(b: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
        let (a, resto) = b.split_at_checked(n)?;
        *b = resto;
        Some(a)
    }
    fn u32_(b: &mut &[u8]) -> Option<u32> {
        Some(u32::from_le_bytes(tirar(b, 4)?.try_into().ok()?))
    }
    fn u64_(b: &mut &[u8]) -> Option<u64> {
        Some(u64::from_le_bytes(tirar(b, 8)?.try_into().ok()?))
    }
    fn texto(b: &mut &[u8]) -> Option<Vec<u8>> {
        let n = u32_(b)? as usize;
        Some(tirar(b, n)?.to_vec())
    }
    let b = &mut &*bytes;
    if tirar(b, 8)? != MARCA || u32_(b)? != crc32(b) {
        return None;
    }
    let nome = texto(b)?;
    let exibido = texto(b)?;
    let modificado = u64_(b)? as i64;
    let mut dados = BTreeMap::new();
    for _ in 0..u32_(b)? {
        let n = texto(b)?;
        let d = Dado { arquivo: u64_(b)?, tamanho: u32_(b)?, crc: u32_(b)? };
        if dados.insert(n, d).is_some() {
            return None;
        }
    }
    b.is_empty().then_some((nome, Recipiente { arquivo, exibido, modificado, dados }))
}

/// CRC-32 (IEEE 802.3): acusa arquivo estragado. Não é proteção contra quem o edite.
fn crc32(bytes: &[u8]) -> u32 {
    const T: [u32; 256] = {
        let mut t = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let mut c = i as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
                k += 1;
            }
            t[i] = c;
            i += 1;
        }
        t
    };
    !bytes.iter().fold(!0, |c, b| T[((c ^ *b as u32) & 0xFF) as usize] ^ (c >> 8))
}

#[cfg(not(test))]
#[inline(always)]
fn passo() -> io::Result<()> {
    Ok(())
}

// Nos testes, falha no n-ésimo toque no disco desta thread.
#[cfg(test)]
thread_local!(static FALTAM: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) });
#[cfg(test)]
fn passo() -> io::Result<()> {
    match FALTAM.get() {
        Some(0) => Err(io::ErrorKind::StorageFull.into()),
        n => {
            FALTAM.set(n.map(|n| n - 1));
            Ok(())
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pasta(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("fruki-salvos-{}-{nome}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        p
    }

    fn conteudo(l: &Loja, r: &[u8]) -> Vec<(Vec<u8>, Vec<u8>)> {
        l.dados(r, b"").into_iter().map(|(n, _)| (n.clone(), l.ler(r, &n).unwrap())).collect()
    }

    #[test]
    fn crc_conhecido() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    /// Falha em cada toque no disco, um por vez: o estado é sempre o antigo ou o novo, nunca um meio.
    #[test]
    fn falha_em_cada_passo() {
        let p = pasta("passos");
        let velho = Mudancas::from([(b"a".to_vec(), Some(vec![1; 100])), (b"b".to_vec(), Some(vec![2; 50]))]);
        let muda = Mudancas::from([(b"a".to_vec(), Some(vec![9; 70])), (b"b".to_vec(), None), (b"c".to_vec(), Some(vec![3; 10]))]);
        let mut falhas = 0;
        for n in 0.. {
            let mut l = Loja::abrir(&p).unwrap();
            l.apagar(b"R").unwrap();
            l.aplicar(b"R", b"velho", &velho).unwrap();
            let antes = conteudo(&l, b"R");
            FALTAM.set(Some(n));
            let r = l.aplicar(b"R", b"novo", &muda);
            let acabou = FALTAM.replace(None) != Some(0);
            let depois = conteudo(&l, b"R");
            drop(l);
            let l = Loja::abrir(&p).unwrap();
            assert_eq!(conteudo(&l, b"R"), depois, "memória e disco discordam no passo {n}");
            match r {
                Ok(()) => {
                    assert_eq!(depois, [(b"a".to_vec(), vec![9; 70]), (b"c".to_vec(), vec![3; 10])]);
                    assert_eq!(l.resumo(b"R").unwrap().exibido, b"novo");
                }
                Err(e) => {
                    falhas += 1;
                    assert_eq!((e, &depois), (Falha::SEM_ESPACO, &antes));
                    assert_eq!(l.resumo(b"R").unwrap().exibido, b"velho");
                }
            }
            // índice, dados em uso e a trava; nada solto
            assert_eq!(fs::read_dir(&p).unwrap().count(), 1 + 1 + depois.len());
            if acabou {
                break;
            }
        }
        assert_eq!(falhas, 11, "3 arquivos x 3 toques, a pasta e a troca");
        fs::remove_dir_all(&p).unwrap();
    }

    /// Estrago é erro, e não some com nada.
    #[test]
    fn estragado_nao_apaga() {
        let p = pasta("estrago");
        let mut l = Loja::abrir(&p).unwrap();
        l.aplicar(b"R", b"", &Mudancas::from([(b"a".to_vec(), Some(vec![1; 9]))])).unwrap();
        let indice = l.caminho(l.recipientes[b"R".as_slice()].arquivo, "fri");
        let dado = l.caminho(l.recipientes[b"R".as_slice()].dados[b"a".as_slice()].arquivo, "frd");
        drop(l);
        let certo = fs::read(&indice).unwrap();
        for i in 0..certo.len() {
            let mut b = certo.clone();
            b[i] ^= 0x10;
            fs::write(&indice, &b).unwrap();
            assert_eq!(Loja::abrir(&p).err(), Some(Falha::CORROMPIDO), "byte {i}");
            fs::write(&indice, &certo[..i]).unwrap();
            assert_eq!(Loja::abrir(&p).err(), Some(Falha::CORROMPIDO), "corte {i}");
        }
        assert!(dado.exists());
        fs::write(&indice, &certo).unwrap();
        fs::write(&dado, [7; 9]).unwrap();
        assert_eq!(Loja::abrir(&p).unwrap().ler(b"R", b"a"), Err(Falha::CORROMPIDO));
        fs::write(&dado, [1; 8]).unwrap();
        assert_eq!(Loja::abrir(&p).err(), Some(Falha::CORROMPIDO));
        fs::remove_file(&dado).unwrap();
        assert_eq!(Loja::abrir(&p).err(), Some(Falha::CORROMPIDO));
        fs::remove_dir_all(&p).unwrap();
    }
}

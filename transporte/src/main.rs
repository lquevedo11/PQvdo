//! Roda as três provas do pacote, cada uma com prazo, e separa o que passou do
//! que falhou e do que não ficou provado.
//!
//!     provar.exe [pasta com as DLLs da AMD]
//!
//! Só escreve numa pasta temporária que ele mesmo cria, e a apaga no fim.
//! O servidor HTTP atende só em 127.0.0.1.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{GlobalFree, HGLOBAL};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_NAMED_PROXY, WINHTTP_CURRENT_USER_IE_PROXY_CONFIG, WINHTTP_PROXY_INFO, WinHttpGetDefaultProxyConfiguration,
    WinHttpGetIEProxyConfigForCurrentUser,
};
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};

/// As mesmas de `efeitos/src/dll.rs`.
const AMD: [(&str, &str); 2] = [
    ("amd_fidelityfx_upscaler_dx12.dll", "aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace"),
    ("amd_fidelityfx_loader_dx12.dll", "e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb"),
];
const RAIOS: &str = "raios::testes::os_raios_acertam_o_que_se_montou";

enum Fim {
    Passou,
    Falhou(String),
    NaoProvado(String),
}
use Fim::*;

fn sha256(b: &[u8]) -> String {
    let mut h = [0; 32];
    // SAFETY: os tamanhos vão com as fatias.
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, b, &mut h) }.ok().expect("SHA-256");
    h.iter().map(|x| format!("{x:02x}")).collect()
}

/// O pacote inteiro é o do manifesto, ou nada roda.
pub fn conferir_pacote(aqui: &Path, executaveis: &[&str]) -> Result<(), String> {
    let m = fs::read_to_string(aqui.join("MANIFESTO-SHA256.txt")).map_err(|e| format!("MANIFESTO-SHA256.txt: {e}"))?;
    let mut faltam = executaveis.to_vec();
    for l in m.lines().filter(|l| !l.starts_with('#')) {
        let (certo, nome) = l.split_once("  ").ok_or("MANIFESTO-SHA256.txt: linha estranha")?;
        let b = fs::read(aqui.join(nome)).map_err(|e| format!("{nome}: {e}"))?;
        if sha256(&b) != certo {
            return Err(format!("{nome}: não é o do manifesto"));
        }
        faltam.retain(|f| *f != nome);
    }
    if faltam.is_empty() { Ok(()) } else { Err(format!("fora do manifesto: {faltam:?}")) }
}

pub struct Saida {
    pub texto: String,
    /// `None`: passou do prazo e foi encerrado.
    pub codigo: Option<i32>,
}

impl Saida {
    pub fn tem(&self, l: &str) -> bool {
        self.texto.lines().any(|x| x == l)
    }
    pub fn motivo(&self) -> String {
        self.codigo.map_or("passou do prazo e foi encerrado".into(), |c| format!("código {c:#x}"))
    }
}

/// Roda e espera até o prazo. Nenhuma das provas cria outro processo.
pub fn rodar(exe: &Path, args: &[&str], em: &Path, prazo: u64) -> Result<Saida, String> {
    let mut f = Command::new(exe).args(args).current_dir(em).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let ler = |mut r: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut v = Vec::new();
            let _ = r.read_to_end(&mut v);
            v
        })
    };
    let (o, e) = (ler(Box::new(f.stdout.take().unwrap())), ler(Box::new(f.stderr.take().unwrap())));
    let fim = Instant::now() + Duration::from_secs(prazo);
    let codigo = loop {
        if let Some(s) = f.try_wait().map_err(|e| e.to_string())? {
            break s.code();
        }
        if Instant::now() > fim {
            f.kill().map_err(|e| format!("passou do prazo e não encerrou: {e}"))?;
            f.wait().map_err(|e| e.to_string())?;
            break None;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let mut v = o.join().unwrap();
    v.extend(e.join().unwrap());
    let texto = String::from_utf8_lossy(&v).replace(&*em.to_string_lossy(), "<temporária>").replace("\r\n", "\n");
    for l in texto.lines().filter(|l| !l.is_empty()) {
        println!("    {l}");
    }
    Ok(Saida { texto, codigo })
}

/// O que o servidor viu.
#[derive(Default)]
pub struct Visto {
    pub tentativas: AtomicU32,
    pub destino: AtomicU32,
}

/// O mesmo que o `http/loopback.py` responde, e dois 302: para a rota `/destino`
/// daqui e para a porta `armadilha`.
pub fn atender(mut c: TcpStream, v: &Visto, armadilha: u16) -> std::io::Result<()> {
    c.set_read_timeout(Some(Duration::from_secs(10)))?;
    let porta = c.local_addr()?.port();
    loop {
        let mut cab = Vec::new();
        while !cab.ends_with(b"\r\n\r\n") {
            let mut b = [0];
            if cab.len() > 16384 || c.read(&mut b)? == 0 {
                return Ok(());
            }
            cab.push(b[0]);
        }
        let cab = String::from_utf8_lossy(&cab).into_owned();
        let campo = |n: &str| cab.lines().skip(1).filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case(n)).map(|(_, v)| v.trim());
        let mut corpo = vec![0; campo("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0).min(4096)];
        c.read_exact(&mut corpo)?;
        let nosso = campo("X-Fruki-Prova") == Some("teste");
        let mut linha = cab.split(' ');
        let (status, r, marca): (_, &[u8], _) = match (linha.next(), linha.next()) {
            (Some("GET"), Some("/texto")) if nosso => ("200 OK", b"Fruki local", "texto"),
            (Some("POST"), Some("/echo")) if nosso => ("201 Created", &corpo, "echo"),
            (Some("GET"), Some("/drop")) => return Ok(()),
            (Some("GET"), Some("/slow")) => {
                std::thread::sleep(Duration::from_secs(3));
                ("200 OK", b"atrasado", "slow")
            }
            (Some("GET"), Some("/retry")) if v.tentativas.fetch_add(1, SeqCst) == 0 => ("503 Service Unavailable", b"tente", "retry"),
            (Some("GET"), Some("/retry")) => ("200 OK", b"recuperado", "retry"),
            (Some("GET"), Some("/redir" | "/redir-fora")) => ("302 Found", b"", "redir"),
            (_, Some("/destino")) => {
                v.destino.fetch_add(1, SeqCst);
                ("200 OK", b"seguiu", "destino")
            }
            _ => ("404 Not Found", b"ausente", "404"),
        };
        let mut m = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nX-Fruki-Resposta: {marca}\r\n", r.len()).into_bytes();
        if marca == "redir" {
            let (p, rota) = if cab.contains("/redir-fora ") { (armadilha, "") } else { (porta, "destino") };
            m.extend(format!("Location: http://127.0.0.1:{p}/{rota}\r\n").into_bytes());
        }
        m.extend(b"\r\n");
        m.extend(r);
        c.write_all(&m)?;
    }
}

/// Se este Windows manda o HTTP a um proxy, o pedido a 127.0.0.1 poderia sair do PC.
fn ha_proxy() -> bool {
    let mut u = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
    let mut m = WINHTTP_PROXY_INFO::default();
    // SAFETY: estruturas nossas; os textos que voltam são nossos para soltar.
    unsafe {
        let _ = WinHttpGetIEProxyConfigForCurrentUser(&mut u);
        let _ = WinHttpGetDefaultProxyConfiguration(&mut m);
        let ha = !u.lpszProxy.is_null() || !u.lpszAutoConfigUrl.is_null() || m.dwAccessType == WINHTTP_ACCESS_TYPE_NAMED_PROXY;
        for p in [u.lpszProxy, u.lpszProxyBypass, u.lpszAutoConfigUrl, m.lpszProxy, m.lpszProxyBypass] {
            if !p.is_null() {
                let _ = GlobalFree(Some(HGLOBAL(p.0.cast())));
            }
        }
        ha
    }
}

fn http(aqui: &Path, tmp: &Path, sem_timeout: bool) -> Result<Fim, String> {
    if ha_proxy() {
        return Ok(NaoProvado("este Windows usa proxy; não rodei, para nada sair do PC".into()));
    }
    let s = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let porta = s.local_addr().map_err(|e| e.to_string())?.port().to_string();
    let visto = Arc::new(Visto::default());
    let v = visto.clone();
    std::thread::spawn(move || {
        for c in s.incoming().flatten() {
            let v = v.clone();
            std::thread::spawn(move || atender(c, &v, 0));
        }
    });
    let mut args = vec![porta.as_str()];
    if sem_timeout {
        args.push("sem-timeout");
    }
    let r = rodar(&aqui.join("prova-http.exe"), &args, tmp, 60)?;
    let passaram = r.texto.lines().filter(|l| l.starts_with("PASS ")).count();
    println!("    {passaram} de 9 casos, {} pedidos ao /retry", visto.tentativas.load(SeqCst));
    Ok(match (r.codigo, passaram, visto.tentativas.load(SeqCst)) {
        (Some(0), 9, 2) if r.tem("FRUKI_HTTP_LOOPBACK_OK") => Passou,
        (Some(0), 8, 2) if sem_timeout && r.tem("FRUKI_HTTP_LOOPBACK_INCOMPLETO") => NaoProvado("o tempo limite foi pulado a pedido".into()),
        _ => Falhou(format!("{}, {passaram} de 9 casos", r.motivo())),
    })
}

fn raios(aqui: &Path, tmp: &Path) -> Result<Fim, String> {
    let r = rodar(&aqui.join("prova-dxr.exe"), &[RAIOS, "--exact", "--nocapture"], tmp, 60)?;
    Ok(if r.texto.contains("INCOMPLETO") {
        NaoProvado("esta placa não tem traçado de raios".into())
    } else if r.codigo == Some(0) && r.texto.contains("1 passed; 0 failed") {
        Passou
    } else {
        Falhou(r.motivo())
    })
}

fn fsr(aqui: &Path, tmp: &Path, amd: Option<&Path>) -> Result<Fim, String> {
    let Some(amd) = amd else { return Ok(NaoProvado("faltou a pasta com as DLLs da AMD".into())) };
    for (nome, certo) in AMD {
        let b = match fs::read(amd.join(nome)) {
            Ok(b) => b,
            Err(e) => return Ok(NaoProvado(format!("{nome}: {e}"))),
        };
        if sha256(&b) != certo {
            return Ok(NaoProvado(format!("{nome}: não é a oficial da 2.4.0; não foi carregada")));
        }
        fs::write(tmp.join(nome), b).map_err(|e| e.to_string())?;
    }
    let exe = tmp.join("efeitos.exe");
    fs::copy(aqui.join("efeitos.exe"), &exe).map_err(|e| e.to_string())?;
    let imagens = |s: &Saida| s.texto.lines().filter(|l| l.starts_with("  imagem: ")).map(str::to_owned).collect::<Vec<_>>();

    println!("  sozinho, no Direct3D 12 do Windows (controle):");
    let c = rodar(&exe, &[], tmp, 120)?;
    if c.codigo != Some(0) || !c.tem("CERTO") {
        return Ok(NaoProvado(format!("o controle falhou sem a Fruki: {}", c.motivo())));
    }
    println!("  pela Fruki:");
    let f = rodar(&aqui.join("fruki.exe"), &["programa", &exe.to_string_lossy(), "efeitos", &tmp.to_string_lossy()], tmp, 120)?;
    Ok(if f.codigo != Some(0) || !f.tem("CERTO") {
        Falhou(f.motivo())
    } else if !f.tem("alocador do programa 6, chamado nao; descritor repetido 6") {
        Falhou("a Fruki não recusou o alocador ou o descritor repetido".into())
    } else if !f.texto.contains("vivos: 0, memória retida: 0") {
        Falhou("sobraram objetos ou memória".into())
    } else if imagens(&c).is_empty() || imagens(&c) != imagens(&f) {
        Falhou("a imagem pela Fruki não é a do controle".into())
    } else {
        Passou
    })
}

fn placas() {
    // SAFETY: enumeração do DXGI.
    let Ok(f) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else { return println!("placas: o DXGI não respondeu") };
    for i in 0.. {
        let Ok(d) = (unsafe { f.EnumAdapters1(i).and_then(|a| a.GetDesc1()) }) else { break };
        let nome = String::from_utf16_lossy(&d.Description);
        println!("placa {i}: {}", nome.trim_end_matches('\0'));
    }
}

/// A pasta temporária desta execução. Se já existir, não é nossa e não se usa.
/// O segundo caminho é o resolvido ao criar: só se apaga enquanto ainda for esse.
struct Temporaria(PathBuf, PathBuf);
impl Temporaria {
    fn nova() -> Result<Self, String> {
        Self::em(&std::env::temp_dir(), &format!("fruki-prova-{}", std::process::id())).map_err(|e| format!("pasta temporária: {e}"))
    }
    fn em(raiz: &Path, nome: &str) -> std::io::Result<Self> {
        let (raiz_real, p) = (raiz.canonicalize()?, raiz.join(nome));
        fs::create_dir(&p)?;
        let real = p.canonicalize()?;
        if real != raiz_real.join(nome) {
            return Err(std::io::Error::other("não ficou onde se criou"));
        }
        Ok(Self(p, real))
    }
    /// Os arquivos comuns soltos nela, que só podem ser das provas, e a pasta se
    /// ficou vazia. Subpasta ou atalho não se segue nem se apaga: a pasta fica, e diz-se.
    fn limpar(&self) -> bool {
        // O Windows pode segurar uma DLL por instantes depois de o processo sair.
        for _ in 0..20 {
            if self.0.canonicalize().ok().as_ref() != Some(&self.1) {
                return false;
            }
            for a in fs::read_dir(&self.1).into_iter().flatten().flatten() {
                // O tipo da própria entrada: não segue atalho.
                if a.file_type().is_ok_and(|t| t.is_file()) && a.path().parent() == Some(&self.1) {
                    let _ = fs::remove_file(a.path());
                }
            }
            if fs::remove_dir(&self.1).is_ok() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }
}

fn main() -> ExitCode {
    let (opcoes, pastas): (Vec<_>, Vec<_>) = std::env::args_os().skip(1).partition(|a| a.to_string_lossy().starts_with("--"));
    // Só para o Wine, cujo WinHTTP não cumpre o tempo limite.
    let sem_timeout = opcoes == ["--sem-timeout"];
    if pastas.len() > 1 || !(opcoes.is_empty() || sem_timeout) {
        println!("uso: provar.exe [pasta com as DLLs da AMD]");
        return ExitCode::from(2);
    }
    let aqui = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_owned)).expect("a pasta do pacote");
    if let Err(e) = conferir_pacote(&aqui, &["provar.exe", "prova-http.exe", "prova-dxr.exe", "fruki.exe", "efeitos.exe"]) {
        println!("ERRO: {e}. Nada foi rodado");
        return ExitCode::from(2);
    }
    println!("pacote confere com o manifesto");
    placas();
    let tmp = match Temporaria::nova() {
        Ok(t) => t,
        Err(e) => {
            println!("ERRO: {e}. Nada foi rodado");
            return ExitCode::from(2);
        }
    };
    let mut tudo = Vec::new();
    println!("\nHTTP:");
    tudo.push(("HTTP, 9 casos em 127.0.0.1", http(&aqui, &tmp.0, sem_timeout)));
    println!("\nDXR:");
    tudo.push(("DXR, 64 raios", raios(&aqui, &tmp.0)));
    println!("\nFSR:");
    tudo.push(("FSR, com e sem a Fruki", fsr(&aqui, &tmp.0, pastas.first().map(Path::new))));

    println!("\nRESULTADO");
    let mut codigo = 0;
    for (nome, r) in tudo {
        match r.unwrap_or_else(Falhou) {
            Passou => println!("  PASSOU       {nome}"),
            NaoProvado(m) => {
                println!("  NÃO PROVADO  {nome}: {m}");
                codigo = codigo.max(1);
            }
            Falhou(m) => {
                println!("  FALHOU       {nome}: {m}");
                codigo = 2;
            }
        }
    }
    println!("{}", if tmp.limpar() { "temporários apagados" } else { "AVISO: a pasta temporária fruki-prova-* desta execução não pôde ser apagada" });
    // 0: tudo passou. 1: algo falhou. 3: nada falhou, mas algo ficou por provar.
    ExitCode::from([0, 3, 1][codigo])
}

#[cfg(test)]
mod provas {
    use super::*;

    #[test]
    fn so_limpa_a_propria_pasta() {
        let raiz = std::env::temp_dir().join(format!("fruki-limpeza-{}", std::process::id()));
        fs::create_dir(&raiz).unwrap();
        let vizinho = raiz.join("vizinho.txt");
        fs::write(&vizinho, "fica").unwrap();

        // A que já existe não é nossa.
        let t = Temporaria::em(&raiz, "a").unwrap();
        assert!(Temporaria::em(&raiz, "a").is_err());
        // Subpasta não se percorre, e a pasta fica.
        let dentro = t.0.join("sub");
        fs::create_dir(&dentro).unwrap();
        fs::write(dentro.join("x"), "fica").unwrap();
        fs::write(t.0.join("cache"), "sai").unwrap();
        assert!(!t.limpar());
        assert!(dentro.join("x").exists() && !t.0.join("cache").exists());
        // Outra pasta no caminho dela não se toca.
        let outra = Temporaria(raiz.clone(), t.1.clone());
        assert!(!outra.limpar() && vizinho.exists());

        fs::remove_file(dentro.join("x")).unwrap();
        fs::remove_dir(dentro).unwrap();
        assert!(t.limpar() && !t.0.exists() && vizinho.exists());
        fs::remove_file(vizinho).unwrap();
        fs::remove_dir(raiz).unwrap();
    }
}

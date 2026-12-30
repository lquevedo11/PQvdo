//! TLS de um módulo nosso, `prova/tls.cpp`, carregado pela Fruki. Cada caso é um
//! processo: um módulo que rodou fica até o fim dele.

#[cfg(not(all(windows, target_env = "msvc")))]
fn main() {}

#[cfg(all(windows, target_env = "msvc"))]
fn main() {
    windows_msvc::tudo();
}

#[cfg(all(windows, target_env = "msvc"))]
mod windows_msvc {
    use std::cell::Cell;
    use std::ffi::c_void;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering::SeqCst};

    use fruki_carregador::{Erro, Imagem, Modulo, Nome};
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::core::{PCSTR, w};

    const MODULO: &[u8] = include_bytes!("../../gerado/tls.bin");
    const NASCE: u32 = 1;
    const FIO_NASCE: u32 = 2;
    const FIO_ACABA: u32 = 3;
    const RESERVA: u32 = 64 << 10;

    /// Quem, por quê, o que viu, e em que thread.
    static DIARIO: Mutex<Vec<(i32, u32, i32, usize)>> = Mutex::new(Vec::new());
    static MODO: AtomicI32 = AtomicI32::new(0);
    static SOLTA: AtomicBool = AtomicBool::new(false);
    static NO_FIM: AtomicBool = AtomicBool::new(false);
    static SOLTAS: AtomicUsize = AtomicUsize::new(0);
    static FIOS: AtomicUsize = AtomicUsize::new(1);

    const PADRAO: [u8; 256] = [0xa5; 256];
    /// As variáveis por thread do Rust, no mesmo bloco que o módulo usa.
    struct Nossa(Cell<u32>);
    impl Drop for Nossa {
        fn drop(&mut self) {
            assert_eq!(self.0.get(), 0x600d);
            SOLTAS.fetch_add(1, SeqCst);
        }
    }
    thread_local! {
        static VIZINHA: Cell<[u8; 256]> = const { Cell::new(PADRAO) };
        /// O Windows repete os números de thread, e o Rust ainda não deu o dele no nascimento.
        static NUMERO: Cell<usize> = const { Cell::new(0) };
        static NOSSA: Nossa = const { Nossa(Cell::new(0x600d)) };
    }
    fn eu() -> usize {
        if NUMERO.get() == 0 {
            NUMERO.set(FIOS.fetch_add(1, SeqCst));
        }
        NUMERO.get()
    }
    fn vizinhas_certas() -> bool {
        VIZINHA.get() == PADRAO && NOSSA.with(|n| n.0.get()) == 0x600d
    }

    extern "system" fn anota(quem: i32, motivo: u32, viu: i32) {
        assert!(vizinhas_certas(), "o módulo escreveu nas variáveis do Rust");
        if NO_FIM.load(SeqCst) {
            println!("fim: aviso {quem}, motivo {motivo}, viu {viu}");
        }
        DIARIO.lock().unwrap().push((quem, motivo, viu, eu()));
    }
    extern "system" fn modo(pergunta: i32) -> i32 {
        if pergunta == 2 { i32::from(SOLTA.load(SeqCst)) } else { MODO.load(SeqCst) }
    }
    fn dono(dll: &str, f: Nome) -> Option<u64> {
        match (dll, f) {
            ("prova.dll", Nome::Texto("anota")) => Some(anota as *const c_void as u64),
            ("prova.dll", Nome::Texto("modo")) => Some(modo as *const c_void as u64),
            ("kernel32.dll", Nome::Texto(n)) => {
                let n = format!("{n}\0");
                // SAFETY: o kernel32 está sempre carregado, e o nome acaba em zero.
                unsafe { GetProcAddress(GetModuleHandleW(w!("kernel32.dll")).unwrap(), PCSTR(n.as_ptr())) }.map(|f| f as *const c_void as u64)
            }
            _ => None,
        }
    }
    fn carregar(b: &[u8]) -> Result<Modulo, Erro> {
        Modulo::carregar(b, dono)
    }
    fn diario() -> Vec<(i32, u32, i32, usize)> {
        std::mem::take(&mut *DIARIO.lock().unwrap())
    }
    /// O que uma thread anotou, em ordem.
    fn de(d: &[(i32, u32, i32, usize)], t: usize) -> Vec<(i32, u32, i32)> {
        d.iter().filter(|x| x.3 == t).map(|&(a, b, c, _)| (a, b, c)).collect()
    }
    fn recusa(r: Result<Modulo, Erro>, por: &str) {
        match r.map(drop) {
            Err(Erro::SemSuporte(t)) if t.contains(por) => {}
            r => panic!("esperava a recusa «{por}», veio {r:?}"),
        }
    }
    /// O módulo com uma palavra do diretório de TLS trocada.
    fn com(campo: usize, v: u32) -> Vec<u8> {
        let mut b = MODULO.to_vec();
        let u = |b: &[u8], em: usize| u32::from_le_bytes(b[em..em + 4].try_into().unwrap());
        let rva = u(&b, u(&b, 0x3c) as usize + 24 + 112 + 9 * 8);
        let s = Imagem::ler(&b).unwrap().secoes.into_iter().find(|s| (s.rva..s.rva + s.tamanho).contains(&rva)).unwrap();
        let em = (rva - s.rva + s.arquivo) as usize + campo;
        b[em..em + 4].copy_from_slice(&v.to_le_bytes());
        b
    }

    fn executar(b: &[u8]) -> Modulo {
        let m = carregar(b).unwrap();
        assert!(diario().is_empty(), "carregar não roda nada do módulo");
        // SAFETY: o módulo é o nosso.
        assert_eq!(unsafe { m.executar() }, 0, "a linha de prova/tls.cpp que falhou");
        m
    }

    fn vida_inteira(b: &[u8]) {
        let antes = SOLTAS.load(SeqCst);
        let m = executar(b);
        let d = diario();
        assert_eq!(de(&d, eu()), [(1, NASCE, 1), (2, NASCE, 77)]);
        let mut valores = Vec::new();
        for t in d.iter().filter(|x| x.0 == 0).map(|x| x.3) {
            let f = de(&d, t);
            let n = f[2].2;
            assert_eq!(f, [(1, FIO_NASCE, 1), (2, FIO_NASCE, 77), (0, 0, n), (1, FIO_ACABA, n), (2, FIO_ACABA, 0)]);
            valores.push(n);
        }
        valores.sort_unstable();
        assert_eq!(valores, (100..132).collect::<Vec<_>>());
        assert_eq!(d.len(), 2 + 32 * 5);
        assert_eq!(SOLTAS.load(SeqCst) - antes, 32, "o Rust soltou as dele em cada thread");

        // Uma thread do Rust também é avisada, e as variáveis dela continuam dela.
        let t = std::thread::spawn(|| {
            assert!(vizinhas_certas());
            eu()
        });
        let t = t.join().unwrap();
        assert_eq!(de(&diario(), t), [(1, FIO_NASCE, 1), (2, FIO_NASCE, 77), (1, FIO_ACABA, 77), (2, FIO_ACABA, 0)]);
        drop(m);
        assert!(diario().is_empty(), "o processo não acabou");
        recusa(carregar(MODULO), "dois módulos");
        assert!(vizinhas_certas());
        NO_FIM.store(true, SeqCst);
    }

    /// Tudo o que se recusa ou desfaz sem rodar o módulo; no fim ele ainda carrega.
    fn recusas() {
        let t = Imagem::ler(MODULO).unwrap().tls.unwrap();
        recusa(carregar(&com(32, RESERVA - t.dados + 1)), "64 KiB");
        recusa(carregar(&com(36, 8 << 20)), "64 bytes");

        // Uma falha no meio devolve a reserva.
        assert!(matches!(Modulo::carregar(MODULO, |_, _| None).map(drop), Err(Erro::Faltando(n)) if n.len() > 2));
        let mut b = MODULO.to_vec();
        let im = Imagem::ler(&b).unwrap();
        let s = im.secoes.iter().find(|s| (s.rva..s.rva + s.tamanho).contains(&t.avisos)).unwrap();
        b[(t.avisos - s.rva + s.arquivo) as usize + 2] ^= 0x80;
        assert!(matches!(carregar(&b).map(drop), Err(Erro::Formato("avisos de TLS"))));

        // Dois ao mesmo tempo, não; carregado e nunca executado, é solto.
        let m = carregar(MODULO).unwrap();
        recusa(carregar(MODULO), "dois módulos");
        std::thread::spawn(|| assert!(vizinhas_certas())).join().unwrap();
        drop(m);

        // Só da inicial, e sem outras vivas.
        std::thread::spawn(|| recusa(carregar(MODULO), "outras threads")).join().unwrap();
        let (manda, espera) = std::sync::mpsc::channel::<()>();
        let (nasceu, nascida) = std::sync::mpsc::channel::<()>();
        let t = std::thread::spawn(move || {
            nasceu.send(()).unwrap();
            espera.recv().unwrap();
        });
        // Antes disso ela não conta: ainda vai receber o modelo de quem carregar.
        nascida.recv().unwrap();
        recusa(carregar(MODULO), "outras threads");
        manda.send(()).unwrap();
        t.join().unwrap();

        assert!(diario().is_empty(), "nada do módulo rodou");
        vida_inteira(MODULO);
    }

    /// Solto logo depois de criar uma thread, que talvez nem tenha começado.
    fn solto_com_thread() {
        MODO.store(1, SeqCst);
        drop(executar(MODULO));
        SOLTA.store(true, SeqCst);
        let mut d = diario();
        while !d.iter().any(|x| (x.0, x.1) == (2, FIO_ACABA)) {
            std::thread::sleep(std::time::Duration::from_millis(1));
            d.extend(diario());
        }
        let dela: Vec<_> = d.iter().filter(|x| x.3 != eu()).map(|x| (x.0, x.1, x.2)).collect();
        assert_eq!(dela, [(1, FIO_NASCE, 1), (2, FIO_NASCE, 77), (0, 0, 1000), (1, FIO_ACABA, 1000), (2, FIO_ACABA, 0)]);
        NO_FIM.store(true, SeqCst);
    }

    /// O fim do processo, dado pelo primeiro aviso do nosso executável, como o
    /// Windows faria: o Wine 9 não dá esse a nenhum programa.
    fn fim_do_processo() {
        drop(executar(MODULO));
        diario();
        // SAFETY: o diretório de TLS deste executável, que o Windows já usou, e a
        // assinatura que a especificação dá aos avisos.
        unsafe {
            let base = GetModuleHandleW(None).unwrap().0.cast::<u8>().cast_const();
            let u = |em: usize| base.add(em).cast::<u32>().read_unaligned() as usize;
            let avisos = base.add(u(u(0x3c) + 24 + 112 + 9 * 8) + 24).cast::<*const extern "system" fn(*mut c_void, u32, *mut c_void)>().read_unaligned();
            for _ in 0..2 {
                (*avisos)(std::ptr::null_mut(), 0, std::ptr::null_mut());
            }
        }
        assert_eq!(de(&diario(), eu()), [(1, 0, 77), (2, 0, 0)], "uma vez só");
        NO_FIM.store(true, SeqCst);
    }

    pub fn tudo() {
        assert!(vizinhas_certas());
        let t = Imagem::ler(MODULO).unwrap().tls.unwrap();
        match std::env::args().nth(1).as_deref() {
            Some("inteira") => return vida_inteira(MODULO),
            Some("cheia") => return vida_inteira(&com(32, RESERVA - t.dados)),
            Some("recusas") => return recusas(),
            Some("solto") => return solto_com_thread(),
            Some("fim") => return fim_do_processo(),
            _ => {}
        }
        println!("módulo: {} bytes de modelo, alinhado a {}", t.dados, t.alinhar);
        for caso in ["inteira", "cheia", "recusas", "solto", "fim"] {
            let s = std::process::Command::new(std::env::current_exe().unwrap()).arg(caso).output().unwrap();
            let (texto, erro) = (String::from_utf8_lossy(&s.stdout), String::from_utf8_lossy(&s.stderr));
            assert!(s.status.success(), "{caso}: {} {texto}{erro}", s.status);
            let chegou = match &*texto {
                "" => "não veio do sistema",
                "fim: aviso 1, motivo 0, viu 77\nfim: aviso 2, motivo 0, viu 0\n" if caso != "fim" => "veio do sistema, certo",
                _ => panic!("{caso}: {texto}"),
            };
            println!("{caso}: ok; aviso de fim do processo {chegou}");
        }
        println!("test result: ok. (tls)");
    }
}

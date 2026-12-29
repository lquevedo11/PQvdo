use std::fmt;

#[derive(Debug, PartialEq, Eq)]
pub enum Erro {
    /// O arquivo não segue o formato; o texto diz onde.
    Formato(&'static str),
    /// O formato está certo, mas pede algo que o carregador não faz.
    SemSuporte(&'static str),
    /// Todos os nomes que ninguém ofereceu, `dll!nome`.
    Faltando(Vec<String>),
    /// O sistema recusou.
    Sistema(String),
}

impl fmt::Display for Erro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Formato(o) => write!(f, "módulo malformado: {o}"),
            Self::SemSuporte(o) => write!(f, "módulo pede o que ainda não existe aqui: {o}"),
            Self::Faltando(n) => write!(f, "{} importações sem dono: {}", n.len(), n.join(", ")),
            Self::Sistema(o) => write!(f, "o sistema recusou: {o}"),
        }
    }
}

impl std::error::Error for Erro {}

type Res<T> = Result<T, Erro>;

/// Como um módulo pede uma função.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nome<'a> {
    Texto(&'a str),
    Ordinal(u16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Secao {
    pub rva: u32,
    /// Na memória.
    pub tamanho: u32,
    pub arquivo: u32,
    pub no_arquivo: u32,
    pub le: bool,
    pub escreve: bool,
    pub executa: bool,
}

/// O que os cabeçalhos dizem, já conferido.
#[derive(Clone, Debug)]
pub struct Imagem {
    pub base: u64,
    pub tamanho: u32,
    pub cabecalhos: u32,
    pub entrada: u32,
    pub secoes: Vec<Secao>,
    importacoes: (u32, u32),
    /// Tabela de desempilhamento: RVA e tamanho.
    pub excecoes: (u32, u32),
    relocacoes: (u32, u32),
}

fn bytes<const N: usize>(b: &[u8], em: usize, o: &'static str) -> Res<[u8; N]> {
    em.checked_add(N).and_then(|fim| b.get(em..fim)).and_then(|s| s.try_into().ok()).ok_or(Erro::Formato(o))
}
fn u16_em(b: &[u8], em: usize, o: &'static str) -> Res<u16> {
    bytes(b, em, o).map(u16::from_le_bytes)
}
fn u32_em(b: &[u8], em: usize, o: &'static str) -> Res<u32> {
    bytes(b, em, o).map(u32::from_le_bytes)
}
fn u64_em(b: &[u8], em: usize, o: &'static str) -> Res<u64> {
    bytes(b, em, o).map(u64::from_le_bytes)
}
fn texto_em<'a>(b: &'a [u8], em: usize, o: &'static str) -> Res<&'a str> {
    let resto = b.get(em..).ok_or(Erro::Formato(o))?;
    let fim = resto.iter().take(4096).position(|&c| c == 0).ok_or(Erro::Formato(o))?;
    std::str::from_utf8(&resto[..fim]).map_err(|_| Erro::Formato(o))
}

impl Imagem {
    pub fn ler(b: &[u8]) -> Res<Self> {
        if u16_em(b, 0, "cabeçalho DOS")? != 0x5a4d {
            return Err(Erro::Formato("não começa com MZ"));
        }
        let pe = u32_em(b, 0x3c, "cabeçalho DOS")? as usize;
        if u32_em(b, pe, "assinatura PE")? != 0x4550 {
            return Err(Erro::Formato("assinatura PE"));
        }
        if u16_em(b, pe + 4, "máquina")? != 0x8664 {
            return Err(Erro::SemSuporte("máquina que não é x64"));
        }
        let n_secoes = u16_em(b, pe + 6, "seções")? as usize;
        let tam_opcional = u16_em(b, pe + 20, "cabeçalho opcional")? as usize;
        let op = pe + 24;
        if u16_em(b, op, "cabeçalho opcional")? != 0x20b {
            return Err(Erro::SemSuporte("imagem que não é PE32+"));
        }
        let campo = |d: usize| u32_em(b, op + d, "cabeçalho opcional");
        let n_dirs = campo(108)?;
        let dir = |i: usize| -> Res<(u32, u32)> {
            if i as u32 >= n_dirs { Ok((0, 0)) } else { Ok((campo(112 + 8 * i)?, campo(116 + 8 * i)?)) }
        };
        for (i, o) in [(9, "variáveis por thread (TLS)"), (13, "importação adiada"), (14, "código .NET")] {
            if dir(i)?.0 != 0 {
                return Err(Erro::SemSuporte(o));
            }
        }
        let secoes = (0..n_secoes)
            .map(|i| {
                let s = op + tam_opcional + 40 * i;
                let c = |d: usize| u32_em(b, s + d, "tabela de seções");
                let bits = c(36)?;
                Ok(Secao {
                    tamanho: c(8)?,
                    rva: c(12)?,
                    no_arquivo: c(16)?,
                    arquivo: c(20)?,
                    executa: bits & 0x2000_0000 != 0,
                    le: bits & 0x4000_0000 != 0,
                    escreve: bits & 0x8000_0000 != 0,
                })
            })
            .collect::<Res<Vec<_>>>()?;
        let im = Self {
            entrada: campo(16)?,
            base: u64_em(b, op + 24, "cabeçalho opcional")?,
            tamanho: campo(56)?,
            cabecalhos: campo(60)?,
            secoes,
            importacoes: dir(1)?,
            excecoes: dir(3)?,
            relocacoes: dir(5)?,
        };
        let cabe = |rva: u32, tam: u32| rva.checked_add(tam).is_some_and(|fim| fim <= im.tamanho);
        if im.cabecalhos as usize > b.len() || !cabe(0, im.cabecalhos) {
            return Err(Erro::Formato("tamanho dos cabeçalhos"));
        }
        // Sem sobreposição e em páginas inteiras: a proteção é por página.
        let mut livre = im.cabecalhos;
        for s in &im.secoes {
            if !s.rva.is_multiple_of(4096) || s.rva < livre || !cabe(s.rva, s.tamanho) {
                return Err(Erro::Formato("seção fora do lugar"));
            }
            livre = s.rva + s.tamanho;
        }
        if !im.secoes.iter().any(|s| s.executa && (s.rva..s.rva + s.tamanho).contains(&im.entrada)) {
            return Err(Erro::Formato("ponto de entrada fora do código"));
        }
        if !cabe(im.excecoes.0, im.excecoes.1) || !im.excecoes.1.is_multiple_of(12) {
            return Err(Erro::Formato("tabela de exceções"));
        }
        Ok(im)
    }

    /// Copia o arquivo `b` para `m`, zerado e do tamanho da imagem.
    pub fn montar(&self, b: &[u8], m: &mut [u8]) -> Res<()> {
        if m.len() != self.tamanho as usize {
            return Err(Erro::Formato("destino de outro tamanho"));
        }
        let cab = self.cabecalhos as usize;
        m[..cab].copy_from_slice(&b[..cab]);
        for s in &self.secoes {
            let n = s.no_arquivo.min(s.tamanho) as usize;
            let de = s.arquivo as usize;
            let dados = b.get(de..de + n).ok_or(Erro::Formato("dados de uma seção"))?;
            m[s.rva as usize..][..n].copy_from_slice(dados);
        }
        Ok(())
    }

    /// Corrige os endereços absolutos para uma imagem que vai viver em `base`.
    pub fn relocar(&self, m: &mut [u8], base: u64) -> Res<()> {
        const O: &str = "tabela de relocação";
        let delta = base.wrapping_sub(self.base);
        if delta == 0 {
            return Ok(());
        }
        let (mut em, tam) = (self.relocacoes.0 as usize, self.relocacoes.1 as usize);
        if tam == 0 {
            return Err(Erro::SemSuporte("imagem sem relocação fora do endereço dela"));
        }
        let fim = em + tam;
        while em + 8 <= fim {
            let pagina = u32_em(m, em, O)? as usize;
            let bloco = u32_em(m, em + 4, O)? as usize;
            if bloco < 8 || em + bloco > fim {
                return Err(Erro::Formato(O));
            }
            for i in (em + 8..em + bloco - 1).step_by(2) {
                let e = u16_em(m, i, O)?;
                match e >> 12 {
                    0 => {}
                    10 => {
                        let onde = pagina + usize::from(e & 0xfff);
                        let v = u64_em(m, onde, O)?.wrapping_add(delta);
                        m[onde..onde + 8].copy_from_slice(&v.to_le_bytes());
                    }
                    _ => return Err(Erro::SemSuporte("tipo de relocação")),
                }
            }
            em += bloco;
        }
        Ok(())
    }

    /// Escreve o endereço de cada importação. Sem dono, a lista vem inteira.
    pub fn importar(&self, m: &mut [u8], mut dono: impl FnMut(&str, Nome) -> Option<u64>) -> Res<()> {
        const O: &str = "tabela de importação";
        let mut faltando = Vec::new();
        let mut d = self.importacoes.0 as usize;
        if self.importacoes.1 == 0 {
            return Ok(());
        }
        loop {
            let (nomes, dll, enderecos) = (u32_em(m, d, O)?, u32_em(m, d + 12, O)?, u32_em(m, d + 16, O)?);
            if dll == 0 {
                break;
            }
            d += 20;
            let dll = texto_em(m, dll as usize, O)?.to_ascii_lowercase();
            let nomes = if nomes == 0 { enderecos } else { nomes } as usize;
            for i in 0.. {
                let e = u64_em(m, nomes + 8 * i, O)?;
                if e == 0 {
                    break;
                }
                let nome = if e >> 63 != 0 { Nome::Ordinal(e as u16) } else { Nome::Texto(texto_em(m, (e as u32) as usize + 2, O)?) };
                match dono(&dll, nome) {
                    Some(f) => {
                        let onde = enderecos as usize + 8 * i;
                        m.get_mut(onde..onde + 8).ok_or(Erro::Formato(O))?.copy_from_slice(&f.to_le_bytes());
                    }
                    None => faltando.push(match nome {
                        Nome::Texto(n) => format!("{dll}!{n}"),
                        Nome::Ordinal(n) => format!("{dll}!#{n}"),
                    }),
                }
            }
        }
        if faltando.is_empty() { Ok(()) } else { Err(Erro::Faltando(faltando)) }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// O módulo de prova, feito por `prova/fazer.sh`.
    const MODULO: &[u8] = include_bytes!("../../gerado/prova.bin");

    fn pronta(b: &[u8], base: u64) -> Res<Vec<u8>> {
        let im = Imagem::ler(b)?;
        if im.tamanho > 1 << 24 {
            return Err(Erro::Formato("grande demais para o teste"));
        }
        let mut m = vec![0; im.tamanho as usize];
        im.montar(b, &mut m)?;
        im.relocar(&mut m, base)?;
        im.importar(&mut m, |_, _| Some(7))?;
        Ok(m)
    }

    #[test]
    fn relocar_soma_a_diferenca_e_so_ela() {
        let base = Imagem::ler(MODULO).unwrap().base;
        let (a, b) = (pronta(MODULO, base).unwrap(), pronta(MODULO, base + 0x1_2345_0000).unwrap());
        let mut i = 0;
        let mut mudou = 0;
        while i < a.len() {
            if a[i] == b[i] {
                i += 1;
                continue;
            }
            // O byte 2 da diferença é o primeiro que não é zero.
            let em = |m: &[u8]| u64_em(m, i - 2, "").unwrap();
            assert_eq!(em(&b).wrapping_sub(em(&a)), 0x1_2345_0000);
            mudou += 1;
            i += 6;
        }
        assert!(mudou > 0, "o módulo de prova precisa de endereços absolutos");
    }

    #[test]
    fn o_que_falta_vem_todo_de_uma_vez() {
        let im = Imagem::ler(MODULO).unwrap();
        let mut m = vec![0; im.tamanho as usize];
        im.montar(MODULO, &mut m).unwrap();
        let Err(Erro::Faltando(n)) = im.importar(&mut m, |dll, _| (dll == "kernel32.dll").then_some(1)) else {
            panic!("faltava dono")
        };
        assert!(n.contains(&"d3d12.dll!#101".to_owned()));
        assert!(n.contains(&"fruki.dll!fruki_relato".to_owned()));
        assert!(n.iter().all(|n| !n.starts_with("kernel32")));
    }

    #[test]
    fn arquivo_estragado_da_erro_e_nunca_panico() {
        for n in 0..MODULO.len().min(4096) {
            assert!(pronta(&MODULO[..n], 0x1000_0000).is_err());
        }
        let mut x = 1u64;
        let mut acaso = |n: usize| {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (x >> 33) as usize % n
        };
        for _ in 0..60_000 {
            let mut b = MODULO.to_vec();
            for _ in 0..=acaso(4) {
                // Metade nos cabeçalhos, metade em qualquer lugar.
                let onde = if acaso(2) == 0 { acaso(1024) } else { acaso(b.len()) };
                b[onde] = [0, 0xff, 0x7f, 0x80, acaso(256) as u8][acaso(5)];
            }
            let _ = pronta(&b, 0x1000_0000);
        }
    }
}

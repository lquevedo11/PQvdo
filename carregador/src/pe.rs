use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Erro {
    /// O arquivo não segue o formato; o texto diz onde.
    Formato(&'static str),
    /// O formato está certo, mas pede algo que o carregador não faz.
    SemSuporte(&'static str),
    /// Importações adiadas encontradas por inspeção estática, sem executá-las.
    ImportacoesAdiadas(Vec<String>),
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
            Self::ImportacoesAdiadas(n) => write!(f, "módulo recusado: importação adiada, e quem o carrega não responde por GetProcAddress ({} símbolos no diretório PE): {}", n.len(), n.join(", ")),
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

/// O diretório de TLS, com os endereços já em RVA.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tls {
    pub modelo: u32,
    pub dados: u32,
    pub zeros: u32,
    pub indice: u32,
    /// Zero: o módulo não tem lista de avisos.
    pub avisos: u32,
    pub alinhar: u32,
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
    pub tls: Option<Tls>,
    relocacoes: (u32, u32),
    /// O que o programa só procura quando chama, `dll!nome`.
    pub adiadas: Vec<String>,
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
        // O tamanho declarado é o limite; bytes das seções não podem se
        // passar por campos do cabeçalho opcional.
        let fim_op = op.checked_add(tam_opcional).ok_or(Erro::Formato("cabeçalho opcional"))?;
        if tam_opcional < 112 || fim_op > b.len() || n_secoes == 0 || n_secoes > 96 {
            return Err(Erro::Formato("cabeçalho opcional/seções"));
        }
        if u16_em(b, op, "cabeçalho opcional")? != 0x20b {
            return Err(Erro::SemSuporte("imagem que não é PE32+"));
        }
        let campo = |d: usize| u32_em(b, op + d, "cabeçalho opcional");
        let n_dirs = campo(108)?;
        if n_dirs as usize > (tam_opcional - 112) / 8 {
            return Err(Erro::Formato("diretórios fora do cabeçalho opcional"));
        }
        let dir = |i: usize| -> Res<(u32, u32)> {
            if i as u32 >= n_dirs { Ok((0, 0)) } else { Ok((campo(112 + 8 * i)?, campo(116 + 8 * i)?)) }
        };
        if dir(14)?.0 != 0 {
            return Err(Erro::SemSuporte("código .NET"));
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
        let mut im = Self {
            entrada: campo(16)?,
            base: u64_em(b, op + 24, "cabeçalho opcional")?,
            tamanho: campo(56)?,
            cabecalhos: campo(60)?,
            secoes,
            importacoes: dir(1)?,
            excecoes: dir(3)?,
            adiadas: Vec::new(),
            tls: None,
            relocacoes: dir(5)?,
        };
        let cabe = |rva: u32, tam: u32| rva.checked_add(tam).is_some_and(|fim| fim <= im.tamanho);
        let fim_secoes = fim_op.checked_add(40 * n_secoes).ok_or(Erro::Formato("tabela de seções"))?;
        if im.cabecalhos as usize > b.len() || !cabe(0, im.cabecalhos) || fim_secoes > im.cabecalhos as usize {
            return Err(Erro::Formato("tamanho dos cabeçalhos"));
        }
        // Sem sobreposição e em páginas inteiras: a proteção é por página.
        let mut livre = im.cabecalhos;
        for s in &im.secoes {
            if !s.rva.is_multiple_of(4096) || s.rva < livre || !cabe(s.rva, s.tamanho) {
                return Err(Erro::Formato("seção fora do lugar"));
            }
            if s.executa && s.escreve {
                return Err(Erro::SemSuporte("seção executável e gravável"));
            }
            if s.no_arquivo != 0 && (s.arquivo as usize).checked_add(s.no_arquivo as usize).is_none_or(|fim| fim > b.len()) {
                return Err(Erro::Formato("dados de uma seção"));
            }
            livre = s.rva + s.tamanho;
        }
        for (dir, nome) in [(im.importacoes, "tabela de importação"), (im.relocacoes, "tabela de relocação"), (im.excecoes, "tabela de exceções")] {
            if (dir.0 == 0) != (dir.1 == 0) || !cabe(dir.0, dir.1) {
                return Err(Erro::Formato(nome));
            }
        }
        if !im.secoes.iter().any(|s| s.executa && (s.rva..s.rva + s.tamanho).contains(&im.entrada)) {
            return Err(Erro::Formato("ponto de entrada fora do código"));
        }
        // O PE32+ exige RUNTIME_FUNCTION alinhado a DWORD. Em mapa.rs a
        // tabela vira uma fatia desse tipo antes de RtlAddFunctionTable.
        if !cabe(im.excecoes.0, im.excecoes.1)
            || !im.excecoes.0.is_multiple_of(4)
            || !im.excecoes.1.is_multiple_of(12)
        {
            return Err(Erro::Formato("tabela de exceções"));
        }
        let adiada = dir(13)?;
        if adiada != (0, 0) {
            im.adiadas = im.ler_adiadas(b, adiada)?;
        }
        im.tls = im.ler_tls(b, dir(9)?)?;
        Ok(im)
    }

    /// "The TLS Directory". Os campos são endereços, e não RVAs; os do arquivo
    /// ainda valem para a base preferida.
    fn ler_tls(&self, b: &[u8], dir: (u32, u32)) -> Res<Option<Tls>> {
        const O: &str = "diretório de TLS";
        if dir == (0, 0) {
            return Ok(None);
        }
        if dir.0 == 0 || dir.1 < 40 {
            return Err(Erro::Formato(O));
        }
        let d = self.bytes_de_rva(b, dir.0, O)?;
        let rva = |em: usize| u64_em(d, em, O)?.checked_sub(self.base).and_then(|r| u32::try_from(r).ok()).ok_or(Erro::Formato(O));
        let (zeros, bits) = (u32_em(d, 32, O)?, u32_em(d, 36, O)?);
        if bits & !0x00f0_0000 != 0 || bits >> 20 == 15 {
            return Err(Erro::SemSuporte("TLS com características reservadas"));
        }
        let (modelo, dados) = if u64_em(d, 0, O)? == u64_em(d, 8, O)? {
            (0, 0) // Só os zeros, ou nada.
        } else {
            let (de, ate) = (rva(0)?, rva(8)?);
            (de, ate.checked_sub(de).ok_or(Erro::Formato(O))?)
        };
        let t = Tls {
            modelo,
            dados,
            zeros,
            indice: rva(16)?,
            avisos: if u64_em(d, 24, O)? == 0 { 0 } else { rva(24)? },
            alinhar: 1 << (bits >> 20).saturating_sub(1),
        };
        let em = |rva: u32, tam: u32| self.secoes.iter().find(|s| rva >= s.rva && rva.checked_add(tam).is_some_and(|fim| fim <= s.rva + s.tamanho));
        if (dados != 0 && !em(modelo, dados).is_some_and(|s| s.le))
            || !em(t.indice, 4).is_some_and(|s| s.le && s.escreve && t.indice.is_multiple_of(4))
            || (t.avisos != 0 && !em(t.avisos, 8).is_some_and(|s| s.le && t.avisos.is_multiple_of(8)))
        {
            return Err(Erro::Formato(O));
        }
        Ok(Some(t))
    }

    /// Confere a lista de avisos na imagem já relocada: acaba num nulo, dentro da
    /// seção dela, e cada um cai em código.
    pub fn conferir_avisos(&self, m: &[u8], base: u64) -> Res<()> {
        const O: &str = "avisos de TLS";
        let Some(t) = self.tls.filter(|t| t.avisos != 0) else { return Ok(()) };
        let s = self.secoes.iter().find(|s| (s.rva..s.rva + s.tamanho).contains(&t.avisos)).ok_or(Erro::Formato(O))?;
        for em in (t.avisos..s.rva + s.tamanho).step_by(8) {
            let f = u64_em(m, em as usize, O)?;
            if f == 0 {
                return Ok(());
            }
            let codigo = |s: &Secao| s.executa && (u64::from(s.rva)..u64::from(s.rva) + u64::from(s.tamanho)).contains(&f.wrapping_sub(base));
            if !self.secoes.iter().any(codigo) {
                break;
            }
        }
        Err(Erro::Formato(O))
    }

    /// A parte de uma seção que existe simultaneamente na imagem e no
    /// arquivo. Não materializa SizeOfImage nem lê o preenchimento virtual.
    fn bytes_de_rva<'a>(&self, b: &'a [u8], rva: u32, o: &'static str) -> Res<&'a [u8]> {
        let s = self.secoes.iter().find(|s| {
            (s.rva..s.rva + s.tamanho.min(s.no_arquivo)).contains(&rva)
        }).ok_or(Erro::Formato(o))?;
        let de = s.arquivo as usize + (rva - s.rva) as usize;
        let fim = s.arquivo as usize + s.tamanho.min(s.no_arquivo) as usize;
        b.get(de..fim).ok_or(Erro::Formato(o))
    }

    fn faixa_na_imagem(&self, rva: u32, tamanho: u32) -> bool {
        rva.checked_add(tamanho).is_some_and(|fim| {
            self.secoes.iter().any(|s| rva >= s.rva && fim <= s.rva + s.tamanho)
        })
    }

    /// Os nomes da tabela de importação, em minúsculas, sem repetir. Só lê `b`.
    pub fn dependencias(&self, b: &[u8]) -> Res<Vec<String>> {
        const O: &str = "tabela de importação";
        let (rva, tam) = self.importacoes;
        let mut nomes = Vec::new();
        if tam == 0 {
            return Ok(nomes);
        }
        let tabela = self.bytes_de_rva(b, rva, O)?;
        for d in tabela[..tabela.len().min(tam as usize)].chunks_exact(20) {
            if d == [0; 20] {
                nomes.sort_unstable();
                nomes.dedup();
                return Ok(nomes);
            }
            let nome = texto_em(self.bytes_de_rva(b, u32_em(d, 12, O)?, O)?, 0, O)?;
            // Vai para o terminal: nada de sequências de controle.
            if nome.is_empty() || !nome.bytes().all(|c| (32..=126).contains(&c)) {
                return Err(Erro::Formato(O));
            }
            nomes.push(nome.to_ascii_lowercase());
        }
        Err(Erro::Formato(O))
    }

    /// PE Format da Microsoft, "Delay-Load Directory Table", atributos
    /// RvaBased, e "Import Lookup Table" PE32+. Sem resolver nenhuma função,
    /// sem aceitar VAs legados: quem as resolve é o próprio programa, com `LoadLibrary` e `GetProcAddress`.
    fn ler_adiadas(&self, b: &[u8], dir: (u32, u32)) -> Res<Vec<String>> {
        const O: &str = "tabela de importação adiada";
        const LIMITE: usize = 1024; // Limite explícito do diagnóstico, não do PE.
        const EXCESSO: &str = "importação adiada: inventário acima do limite de diagnóstico";
        // Só lemos nomes imprimíveis, não sequências de controle de terminal.
        let nome = |b: &'_ [u8], em: usize| -> Res<String> {
            let texto = texto_em(b, em, O)?;
            if texto.len() > 256 { return Err(Erro::SemSuporte(EXCESSO)); }
            if texto.is_empty() || !texto.bytes().all(|c| (32..=126).contains(&c)) {
                return Err(Erro::Formato(O));
            }
            Ok(texto.to_owned())
        };
        if dir.0 == 0 || dir.1 == 0 {
            return Err(Erro::Formato(O));
        }
        let tabela = self.bytes_de_rva(b, dir.0, O)?.get(..dir.1 as usize).ok_or(Erro::Formato(O))?;
        let mut nomes = Vec::new();
        for (nd, d) in tabela.chunks_exact(32).enumerate() {
            if d == [0; 32] { return Ok(nomes); }
            if nd >= LIMITE { return Err(Erro::SemSuporte(EXCESSO)); }
            match u32_em(d, 0, O)? {
                1 => {} // RvaBased: campos de endereço são RVAs.
                0 => return Err(Erro::SemSuporte("importação adiada com VAs legados")),
                _ => return Err(Erro::Formato(O)),
            }
            let dll_rva = u32_em(d, 4, O)?;
            let handle = u32_em(d, 8, O)?;
            let iat = u32_em(d, 12, O)?;
            let int = u32_em(d, 16, O)?;
            let bound = u32_em(d, 20, O)?;
            let unload = u32_em(d, 24, O)?;
            if u32_em(d, 28, O)? != 0 {
                // O programa usaria os endereços guardados no arquivo, sem perguntar a ninguém.
                return Err(Erro::SemSuporte("importação adiada já amarrada a uma DLL"));
            }
            if [dll_rva, handle, iat, int].contains(&0) || !self.faixa_na_imagem(handle, 8) {
                return Err(Erro::Formato(O));
            }
            let dll = nome(self.bytes_de_rva(b, dll_rva, O)?, 0)?.to_ascii_lowercase();
            let int = self.bytes_de_rva(b, int, O)?;
            let mut slots = None;
            for (i, t) in int.chunks_exact(8).enumerate() {
                let e = u64_em(t, 0, O)?;
                if e == 0 {
                    slots = Some(((i + 1) * 8) as u32);
                    break;
                }
                if nomes.len() >= LIMITE { return Err(Erro::SemSuporte(EXCESSO)); }
                let simbolo = if e >> 63 != 0 {
                    if e & !0x8000_0000_0000_ffff != 0 { return Err(Erro::Formato(O)); }
                    format!("#{}", e as u16)
                } else {
                    if e > 0x7fff_ffff { return Err(Erro::Formato(O)); }
                    // Hint de dois bytes, seguido pelo nome terminado em zero.
                    nome(self.bytes_de_rva(b, e as u32, O)?, 2)?
                };
                nomes.push(format!("{dll}!{simbolo}"));
            }
            let slots = slots.ok_or(Erro::Formato(O))?;
            for rva in [iat, bound, unload].into_iter().filter(|&x| x != 0) {
                if !self.faixa_na_imagem(rva, slots) { return Err(Erro::Formato(O)); }
            }
        }
        // O descritor nulo de 32 bytes precisa caber no tamanho declarado.
        Err(Erro::Formato(O))
    }

    /// Copia o arquivo `b` para `m`, zerado e do tamanho da imagem.
    pub fn montar(&self, b: &[u8], m: &mut [u8]) -> Res<()> {
        if m.len() != self.tamanho as usize {
            return Err(Erro::Formato("destino de outro tamanho"));
        }
        let cab = self.cabecalhos as usize;
        m[..cab].copy_from_slice(b.get(..cab).ok_or(Erro::Formato("cabeçalhos cortados"))?);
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
        if m.len() != self.tamanho as usize {
            return Err(Erro::Formato(O));
        }
        let delta = base.wrapping_sub(self.base);
        if delta == 0 {
            return Ok(());
        }
        let (mut em, tam) = (self.relocacoes.0 as usize, self.relocacoes.1 as usize);
        if tam == 0 {
            return Err(Erro::SemSuporte("imagem sem relocação fora do endereço dela"));
        }
        let fim = em.checked_add(tam).filter(|&fim| fim <= m.len()).ok_or(Erro::Formato(O))?;
        while em < fim {
            if fim - em < 8 || !em.is_multiple_of(4) { return Err(Erro::Formato(O)); }
            let pagina = u32_em(m, em, O)? as usize;
            let bloco = u32_em(m, em + 4, O)? as usize;
            if bloco < 8 || !bloco.is_multiple_of(4) || !pagina.is_multiple_of(4096) || bloco > fim - em {
                return Err(Erro::Formato(O));
            }
            for i in (em + 8..em + bloco).step_by(2) {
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
        if m.len() != self.tamanho as usize { return Err(Erro::Formato(O)); }
        let mut faltando = Vec::new();
        let mut d = self.importacoes.0 as usize;
        if self.importacoes.1 == 0 {
            return Ok(());
        }
        let fim = d.checked_add(self.importacoes.1 as usize).filter(|&fim| fim <= m.len()).ok_or(Erro::Formato(O))?;
        loop {
            if fim - d < 20 { return Err(Erro::Formato(O)); }
            let descritor = bytes::<20>(m, d, O)?;
            if descritor == [0; 20] { break; }
            let (nomes, dll, enderecos) = (u32_em(m, d, O)?, u32_em(m, d + 12, O)?, u32_em(m, d + 16, O)?);
            if dll == 0 || enderecos == 0 { return Err(Erro::Formato(O)); }
            d += 20;
            let dll = texto_em(m, dll as usize, O)?.to_ascii_lowercase();
            if dll.is_empty() { return Err(Erro::Formato(O)); }
            let nomes = if nomes == 0 { enderecos } else { nomes } as usize;
            for i in 0.. {
                let e = u64_em(m, nomes + 8 * i, O)?;
                if e == 0 {
                    break;
                }
                let nome = if e >> 63 != 0 {
                    if e & !0x8000_0000_0000_ffff != 0 { return Err(Erro::Formato(O)); }
                    Nome::Ordinal(e as u16)
                } else {
                    if e > 0x7fff_ffff { return Err(Erro::Formato(O)); }
                    Nome::Texto(texto_em(m, e as usize + 2, O)?)
                };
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
pub(crate) mod testes {
    use super::*;

    /// O módulo de prova, feito por `prova/fazer.sh`.
    const MODULO: &[u8] = include_bytes!("../../gerado/prova.bin");
    /// O módulo de prova do TLS, que `tests/tls.rs` executa no Windows.
    const COM_TLS: &[u8] = include_bytes!("../../gerado/tls.bin");

    fn pronta(b: &[u8], base: u64) -> Res<Vec<u8>> {
        let im = Imagem::ler(b)?;
        if im.tamanho > 1 << 24 {
            return Err(Erro::Formato("grande demais para o teste"));
        }
        let mut m = vec![0; im.tamanho as usize];
        im.montar(b, &mut m)?;
        im.relocar(&mut m, base)?;
        im.importar(&mut m, |_, _| Some(7))?;
        im.conferir_avisos(&m, base)?;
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
    fn recusa_cabecalho_opcional_cortado_e_secoes_executaveis_gravaveis() {
        let pe = u32_em(MODULO, 0x3c, "").unwrap() as usize;
        let op = pe + 24;
        let mut b = MODULO.to_vec();
        b[pe + 20..pe + 22].copy_from_slice(&112u16.to_le_bytes());
        assert!(Imagem::ler(&b).is_err());
        let mut b = MODULO.to_vec();
        let sec = op + u16_em(&b, pe + 20, "").unwrap() as usize;
        let bits = u32_em(&b, sec + 36, "").unwrap() | 0xa000_0000;
        b[sec + 36..sec + 40].copy_from_slice(&bits.to_le_bytes());
        assert!(Imagem::ler(&b).is_err());
    }

    #[test]
    fn recusa_importacao_e_relocacao_fora_do_limite_declarado() {
        let mut im = Imagem::ler(MODULO).unwrap();
        let mut m = vec![0; im.tamanho as usize];
        im.montar(MODULO, &mut m).unwrap();
        // Tabela de descritores declarada sem espaço para o terminador nulo.
        im.importacoes.1 = 20;
        assert!(im.importar(&mut m, |_, _| Some(7)).is_err());
        let mut im = Imagem::ler(MODULO).unwrap();
        im.montar(MODULO, &mut m).unwrap();
        im.relocacoes.1 -= 1;
        assert!(im.relocar(&mut m, im.base + 0x10000).is_err());
    }

    #[test]
    fn excecoes_desalinhadas_sao_recusadas_na_leitura() {
        let im = Imagem::ler(MODULO).unwrap();
        let (rva, tam) = im.excecoes;
        assert!(rva >= 4 && rva.is_multiple_of(4) && tam != 0);
        assert!(rva + tam <= im.tamanho);
        let pe = u32_em(MODULO, 0x3c, "").unwrap() as usize;
        let dir = pe + 24 + 112 + 3 * 8;
        for d in 1..4 {
            let mut b = MODULO.to_vec();
            trocar(&mut b, &[(dir, rva - d)]);
            assert_eq!(Imagem::ler(&b).map(drop), Err(Erro::Formato("tabela de exceções")));
        }
    }

    #[test]
    fn rejeita_thunk_com_bits_reservados_e_destino_curto() {
        let im = Imagem::ler(MODULO).unwrap();
        let mut m = vec![0; im.tamanho as usize];
        im.montar(MODULO, &mut m).unwrap();
        let rva = u32_em(&m, im.importacoes.0 as usize, "").unwrap() as usize;
        let val = u64_em(&m, rva, "").unwrap() | (1 << 40);
        m[rva..rva+8].copy_from_slice(&val.to_le_bytes());
        assert!(im.importar(&mut m, |_, _| Some(7)).is_err());
        let mut menor = vec![0; 4];
        assert!(im.montar(MODULO, &mut menor).is_err());
    }

    fn trocar(b: &mut [u8], trocas: &[(usize, u32)]) {
        for &(em, v) in trocas {
            b[em..em + 4].copy_from_slice(&v.to_le_bytes());
        }
    }

    #[test]
    fn diagnostico_adiado_tem_limite_explicito_de_inventario() {
        let mut b = arquivo_adiadas();
        // A seção de dados cresceu e o INT ficou depois dos nomes anteriores.
        // 1025 entradas por ordinal, sem tocar na seção PE de código.
        b.resize(0x4000, 0);
        let sec = AD_OP + 240 + 40;
        trocar(&mut b, &[(AD_OP+56, 0x6000), (sec+8, 0x4000), (sec+16, 0x3c00), (AD_DESC+16, 0x2900)]);
        for i in 0..1025 {
            let de = 0xd00 + i * 8;
            b[de..de+8].copy_from_slice(&0x8000_0000_0000_0007u64.to_le_bytes());
        }
        assert!(matches!(Imagem::ler(&b), Err(Erro::SemSuporte("importação adiada: inventário acima do limite de diagnóstico"))));
    }

    #[test]
    fn diagnostico_adiado_aceita_bytes_arbitrarios_como_dados_sem_panico() {
        let original = arquivo_adiadas();
        let mut x = 1u64;
        let mut acaso = |n: usize| {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1);
            (x >> 32) as usize % n
        };
        for _ in 0..4000 {
            let mut b = original.clone();
            for _ in 0..=acaso(3) {
                let onde = acaso(b.len());
                b[onde] = [0, 0xff, 0x7f, 0x80, acaso(256) as u8][acaso(5)];
            }
            let _ = Imagem::ler(&b);
        }
    }

    // Fixture PE inteiramente sintética, sem código executável funcional.
    // Nunca é executada: o teste de `mapa.rs` confere que nem chega a ter memória.
    const AD_OP: usize = 88;
    pub const AD_DIR: usize = AD_OP + 112 + 13 * 8;
    const AD_DESC: usize = 0x400;
    const AD_INT: usize = 0x500;
    const AD_DLL: usize = 0x480;
    const AD_SIMBOLO: usize = 0x600;
    pub fn arquivo_adiadas() -> Vec<u8> {
        let mut b = vec![0; 0x1000];
        trocar(&mut b, &[(0, 0x5a4d), (0x3c, 64), (64, 0x4550), (68, 0x8664 | 2 << 16), (84, 240)]);
        trocar(&mut b, &[(AD_OP, 0x20b), (AD_OP+16, 0x1000), (AD_OP+56, 0x3000), (AD_OP+60, 0x200), (AD_OP+108, 16)]);
        let sec = AD_OP + 240;
        trocar(&mut b, &[(sec+8, 0x1000), (sec+12, 0x1000), (sec+16, 0x200), (sec+20, 0x200), (sec+36, 0x6000_0020)]);
        let sec = sec + 40;
        trocar(&mut b, &[(sec+8, 0x1000), (sec+12, 0x2000), (sec+16, 0xc00), (sec+20, 0x400), (sec+36, 0xc000_0040)]);
        trocar(&mut b, &[(AD_DIR, 0x2000), (AD_DIR+4, 64)]);
        trocar(&mut b, &[(AD_DESC, 1), (AD_DESC+4, 0x2080), (AD_DESC+8, 0x2090), (AD_DESC+12, 0x2180), (AD_DESC+16, 0x2100)]);
        b[AD_DLL..AD_DLL+12].copy_from_slice(b"Fixture.DLL\0");
        b[AD_INT..AD_INT+8].copy_from_slice(&0x2200u64.to_le_bytes());
        b[AD_INT+8..AD_INT+16].copy_from_slice(&0x8000_0000_0000_0007u64.to_le_bytes());
        b[AD_SIMBOLO+2..AD_SIMBOLO+6].copy_from_slice(b"Dia\0");
        b
    }

    #[test]
    fn diagnostico_adiado_lista_nomes_e_ordinal_sem_aceitar_modulo() {
        let mut b = arquivo_adiadas();
        let r = vec!["fixture.dll!Dia".to_owned(), "fixture.dll!#7".to_owned()];
        assert_eq!(Imagem::ler(&b).unwrap().adiadas, r);
        let msg = Erro::ImportacoesAdiadas(r.clone()).to_string();
        assert!(msg.contains("módulo recusado"), "{msg}");
        assert!(r.iter().all(|n| msg.contains(n)));
        // Mesma fixture com segundo descritor legítimo, terminador deslocado.
        let d = b[AD_DESC..AD_DESC+32].to_vec();
        b[AD_DESC+32..AD_DESC+64].copy_from_slice(&d);
        trocar(&mut b, &[(AD_DIR+4, 96), (AD_DESC+32+4, 0x20a0)]);
        b[0x4a0..0x4a0+10].copy_from_slice(b"Outra.DLL\0");
        let mut esperado = r;
        esperado.extend(["outra.dll!Dia".to_owned(), "outra.dll!#7".to_owned()]);
        assert_eq!(Imagem::ler(&b).unwrap().adiadas, esperado);
        // Ausência genuína de diretório é diferente de presença não suportada.
        trocar(&mut b, &[(AD_DIR, 0), (AD_DIR+4, 0)]);
        assert!(Imagem::ler(&b).unwrap().adiadas.is_empty());
    }

    #[test]
    fn diagnostico_adiado_rejeita_metadados_cortados_e_rvas_falsos() {
        const O: &str = "tabela de importação adiada";
        for (descricao, trocas) in [
            ("RVA zero", vec![(AD_DIR, 0)]),
            ("tamanho zero", vec![(AD_DIR+4, 0)]),
            ("tamanho sem o terminador", vec![(AD_DIR+4, 63)]),
            ("tabela fora dos bytes efetivos da seção", vec![(AD_DIR+4, 0xc01)]),
            ("RVA no buraco entre cabeçalhos e seção", vec![(AD_DIR, 0x800)]),
            ("atributos reservados", vec![(AD_DESC, 3)]),
            ("DLL sem endereço", vec![(AD_DESC+4, 0)]),
            ("DLL no preenchimento virtual", vec![(AD_DESC+4, 0x2d00)]),
            ("handle atravessa o fim da imagem", vec![(AD_DESC+8, 0x2fff)]),
            ("IAT curta", vec![(AD_DESC+12, 0x2ff8)]),
            ("INT sem endereço", vec![(AD_DESC+16, 0)]),
            ("BIAT curta", vec![(AD_DESC+20, 0x2ff8)]),
            ("UIAT curta", vec![(AD_DESC+24, 0x2ff8)]),
            ("nome aponta para dado sem bytes", vec![(AD_INT, 0x2d00)]),
            ("nome não cabe com o hint", vec![(AD_INT, 0x2bff)]),
            ("bit reservado do ordinal", vec![(AD_INT+12, 0x8000_0100)]),
        ] {
            let mut b = arquivo_adiadas();
            trocar(&mut b, &trocas);
            assert_eq!(Imagem::ler(&b).map(drop), Err(Erro::Formato(O)), "{descricao}");
        }
        let mut b = arquivo_adiadas();
        trocar(&mut b, &[(AD_DESC, 0)]);
        assert_eq!(Imagem::ler(&b).map(drop), Err(Erro::SemSuporte("importação adiada com VAs legados")));
        trocar(&mut b, &[(AD_DESC, 1), (AD_DESC+28, 1)]);
        assert_eq!(Imagem::ler(&b).map(drop), Err(Erro::SemSuporte("importação adiada já amarrada a uma DLL")));
        let mut b = arquivo_adiadas();
        trocar(&mut b, &[(AD_DESC+16, 0x2bf8)]);
        b[0xff8..].copy_from_slice(&0x8000_0000_0000_0007u64.to_le_bytes());
        assert_eq!(Imagem::ler(&b).map(drop), Err(Erro::Formato(O)), "INT sem terminador no arquivo");
        let mut b = arquivo_adiadas();
        b[AD_SIMBOLO+2] = 27;
        assert_eq!(Imagem::ler(&b).map(drop), Err(Erro::Formato(O)), "nome não imprimível");
    }

    #[test]
    fn diagnostico_adiado_nao_aloca_tamanho_declarado_e_exige_terminador() {
        // 4 GiB – 1 de SizeOfImage não tornam o arquivo maior. Ler o
        // diretório deve continuar a usar só os bytes reais.
        let mut b = arquivo_adiadas();
        trocar(&mut b, &[(AD_OP+56, u32::MAX)]);
        assert_eq!(Imagem::ler(&b).unwrap().adiadas.len(), 2);
        for tam in 0..b.len() {
            assert!(Imagem::ler(&b[..tam]).is_err());
        }
    }

    /// Cada linha troca palavras no módulo de prova. Com erro, só a checagem que
    /// a linha nomeia o recusa; com `Ok`, é o vizinho que ainda vale.
    #[test]
    fn cada_checagem_recusa_o_seu_e_deixa_o_vizinho() {
        let im = Imagem::ler(MODULO).unwrap();
        let u32_de = |em| u32_em(MODULO, em, "").unwrap();
        let pe = u32_de(0x3c) as usize;
        let op = pe + 24;
        let tabela = op + (u32_de(pe + 20) & 0xffff) as usize;
        let n = im.secoes.len();
        let secao = |i: usize, campo: usize| tabela + 40 * i + campo;
        let qual = |rva: u32| im.secoes.iter().position(|s| (s.rva..s.rva + s.tamanho).contains(&rva)).unwrap();
        let arq = |rva: u32| (rva - im.secoes[qual(rva)].rva + im.secoes[qual(rva)].arquivo) as usize;
        let dir = |i: usize| op + 112 + 8 * i;
        let secoes = |n: u32| (pe + 4, 0x8664 | n << 16);
        let opcional = |n: u32| (pe + 20, u32_de(pe + 20) & 0xffff_0000 | n);
        let fim_tabela = (tabela + 40 * n) as u32;

        let (texto, dados) = (qual(im.entrada), im.secoes.iter().position(|s| s.escreve).unwrap());
        let (rel, rel_tam) = im.relocacoes;
        let (r, rs) = (arq(rel), qual(rel));
        assert_eq!((rel_tam, u32_de(r + 4), u32_de(r + 16)), (24, 12, 12), "a prova tinha dois blocos de 12 bytes");
        assert_eq!(im.secoes[rs].arquivo + im.secoes[rs].no_arquivo, MODULO.len() as u32, "a relocação era a última do arquivo");
        // A tabela de relocação andando `d` bytes para a frente.
        let andar = |d: usize| {
            let mut t: Vec<_> = (0..6).map(|i| (r + d + 4 * i, u32_de(r + 4 * i))).collect();
            t.extend([(dir(5), rel + d as u32), (secao(rs, 8), rel_tam + d as u32)]);
            t
        };
        let (imp, imp_tam) = im.importacoes;
        let i = arq(imp);
        let nulo = i + imp_tam as usize - 20;
        let texto_1 = arq(u32_de(i));
        let ordinal = (i..nulo).step_by(20).map(|d| arq(u32_de(d))).find(|t| u32_de(t + 4) == 0x8000_0000).unwrap();
        let ate_o_fim = im.tamanho - imp;

        let f = |o| Err(Erro::Formato(o));
        let (cab, imps, rels, excs) = ("cabeçalho opcional/seções", "tabela de importação", "tabela de relocação", "tabela de exceções");
        let casos: Vec<(&str, Vec<(usize, u32)>, Res<()>)> = vec![
            ("sem troca", vec![], Ok(())),
            ("opcional menor que a parte fixa", vec![opcional(111)], f(cab)),
            ("opcional além do arquivo", vec![opcional(0xfff0)], f(cab)),
            ("nenhuma seção", vec![secoes(0)], f(cab)),
            ("um diretório a mais do que cabe", vec![(op + 108, 17)], f("diretórios fora do cabeçalho opcional")),
            ("diretórios só até a relocação", vec![(op + 108, 6)], Ok(())),
            ("tabela de seções um byte fora", vec![(op + 60, fim_tabela - 1)], f("tamanho dos cabeçalhos")),
            ("tabela de seções justa", vec![(op + 60, fim_tabela)], Ok(())),
            ("código gravável", vec![(secao(texto, 36), 0xe000_0020)], Err(Erro::SemSuporte("seção executável e gravável"))),
            ("dados graváveis e sem código", vec![(secao(rs, 36), 0xc000_0040)], Ok(())),
            ("seção um byte além do arquivo", vec![(secao(rs, 16), im.secoes[rs].no_arquivo + 1)], f("dados de uma seção")),
            ("seção sem nada no arquivo", vec![(secao(dados, 16), 0), (secao(dados, 20), 0)], Ok(())),
            ("importação sem endereço", vec![(dir(1), 0)], f(imps)),
            ("importação sem tamanho", vec![(dir(1) + 4, 0)], f(imps)),
            ("importação até o fim da imagem", vec![(dir(1) + 4, ate_o_fim)], Ok(())),
            ("sem importação", vec![(dir(1), 0), (dir(1) + 4, 0)], Ok(())),
            ("relocação sem endereço", vec![(dir(5), 0)], f(rels)),
            ("relocação sem tamanho", vec![(dir(5) + 4, 0)], f(rels)),
            ("exceções sem endereço", vec![(dir(3), 0)], f(excs)),
            ("exceções sem tamanho", vec![(dir(3) + 4, 0)], f(excs)),
            ("sem exceções", vec![(dir(3), 0), (dir(3) + 4, 0)], Ok(())),
            ("relocação desalinhada", andar(2), f(rels)),
            ("relocação noutro lugar alinhado", andar(4), Ok(())),
            ("sobra menor que um bloco", vec![(dir(5) + 4, rel_tam + 4)], f(rels)),
            ("bloco vazio, em que o laço não andaria", vec![(r + 16, 0)], f(rels)),
            ("bloco além da tabela", vec![(dir(5) + 4, rel_tam - 4)], f(rels)),
            ("bloco de tamanho ímpar de entradas", vec![(r + 16, 14), (dir(5) + 4, rel_tam + 2)], f(rels)),
            ("bloco com mais enchimento", vec![(r + 16, 16), (dir(5) + 4, rel_tam + 4)], Ok(())),
            ("bloco fora do começo da página", vec![(r + 12, u32_de(r + 12) + 4)], f(rels)),
            ("importação sem terminador", vec![(dir(1) + 4, imp_tam - 1)], f(imps)),
            ("terminador não todo nulo", vec![(nulo + 4, 1)], f(imps)),
            ("importação sem onde escrever", vec![(i + 16, 0)], f(imps)),
            ("dll sem endereço do nome", vec![(i + 12, 0)], f(imps)),
            ("dll sem nome", vec![(i + 12, imp + imp_tam - 20)], f(imps)),
            ("ordinal com bit reservado", vec![(ordinal + 4, 0x8000_0100)], f(imps)),
            ("o maior ordinal", vec![(ordinal, 0xffff)], Ok(())),
            ("nome com bit reservado", vec![(texto_1 + 4, 0x100)], f(imps)),
        ];
        for (nome, trocas, quer) in casos {
            let mut b = MODULO.to_vec();
            trocar(&mut b, &trocas);
            assert_eq!(pronta(&b, 0x1000_0000).map(drop), quer, "{nome}");
        }
        // Um byte fora da imagem: cai já na leitura, sem esperar quem use a tabela.
        for (d, nome) in [(1, imps), (3, excs), (5, rels)] {
            let mut b = MODULO.to_vec();
            trocar(&mut b, &[(dir(d) + 4, im.tamanho - u32_de(dir(d)) + 1)]);
            assert_eq!(Imagem::ler(&b).map(drop), f(nome));
        }
    }

    #[test]
    fn noventa_e_seis_secoes_e_nem_uma_a_mais() {
        let feita = |n: u32| {
            let mut b = vec![0; 4096];
            trocar(&mut b, &[(0, 0x5a4d), (0x3c, 64), (64, 0x4550), (68, 0x8664 | n << 16), (84, 112)]);
            trocar(&mut b, &[(88, 0x20b), (104, 0x1000), (144, 0x2000), (148, 4096)]);
            // A primeira tem o código; as outras são vazias, no fim da imagem.
            trocar(&mut b, &[(208, 0x1000), (212, 0x1000), (236, 0x6000_0020)]);
            for i in 1..n as usize {
                trocar(&mut b, &[(212 + 40 * i, 0x2000)]);
            }
            Imagem::ler(&b).map(|im| im.secoes.len())
        };
        assert_eq!(feita(96), Ok(96));
        assert_eq!(feita(97), Err(Erro::Formato("cabeçalho opcional/seções")));
    }

    #[test]
    fn memoria_ou_arquivo_que_nao_sao_os_da_imagem() {
        let im = Imagem::ler(MODULO).unwrap();
        let mut m = vec![0; im.tamanho as usize];
        assert_eq!(im.montar(MODULO, &mut m), Ok(()));
        m.extend([0; 8]);
        assert_eq!(im.montar(MODULO, &mut m), Err(Erro::Formato("destino de outro tamanho")));
        assert_eq!(im.relocar(&mut m, 0x1000_0000), Err(Erro::Formato("tabela de relocação")));
        assert_eq!(im.importar(&mut m, |_, _| Some(7)), Err(Erro::Formato("tabela de importação")));
        m.truncate(im.tamanho as usize);
        assert_eq!(im.montar(&MODULO[..im.cabecalhos as usize - 1], &mut m), Err(Erro::Formato("cabeçalhos cortados")));
    }

    #[test]
    fn dependencias_do_arquivo_sao_as_que_importar_pede() {
        for modulo in [MODULO, COM_TLS] {
            let im = Imagem::ler(modulo).unwrap();
            let mut m = vec![0; im.tamanho as usize];
            im.montar(modulo, &mut m).unwrap();
            let mut pedidas = Vec::new();
            im.importar(&mut m, |dll, _| {
                pedidas.push(dll.to_owned());
                Some(7)
            }).unwrap();
            pedidas.sort_unstable();
            pedidas.dedup();
            assert_eq!(im.dependencias(modulo), Ok(pedidas));

            // Um nome repetido conta uma vez; um com controle de terminal, nenhuma.
            let s = im.secoes.iter().find(|s| (s.rva..s.rva + s.tamanho).contains(&im.importacoes.0)).unwrap();
            let t = (im.importacoes.0 - s.rva + s.arquivo) as usize;
            let nome = |i: usize| u32_em(modulo, t + 20 * i + 12, "").unwrap();
            let mut b = modulo.to_vec();
            trocar(&mut b, &[(t + 12, nome(1))]);
            assert_eq!(im.dependencias(&b).unwrap().len(), im.dependencias(modulo).unwrap().len() - 1);
            let mut b = modulo.to_vec();
            b[(nome(0) - s.rva + s.arquivo) as usize] = 0x1b;
            assert_eq!(im.dependencias(&b), Err(Erro::Formato("tabela de importação")));
            let mut b = modulo.to_vec();
            trocar(&mut b, &[(t + 12, im.tamanho)]);
            assert_eq!(im.dependencias(&b), Err(Erro::Formato("tabela de importação")));
        }
    }

    #[test]
    fn cada_checagem_do_tls_recusa_o_seu_e_deixa_o_vizinho() {
        let im = Imagem::ler(COM_TLS).unwrap();
        let t = im.tls.unwrap();
        assert_eq!((t.zeros, t.alinhar), (0, 16));
        let u32_de = |em| u32_em(COM_TLS, em, "").unwrap();
        let s_de = |rva: u32| im.secoes.iter().find(|s| (s.rva..s.rva + s.tamanho).contains(&rva)).unwrap();
        let arq = |rva: u32| (rva - s_de(rva).rva + s_de(rva).arquivo) as usize;
        let dir = u32_de(0x3c) as usize + 24 + 112 + 9 * 8;
        let d = arq(u32_de(dir));
        let va = |rva: u32| im.base as u32 + rva; // A metade de cima não muda.
        let (modelo, indice, avisos) = (s_de(t.modelo), s_de(t.indice), s_de(t.avisos));
        let codigo = im.secoes.iter().find(|s| s.executa).unwrap();
        // O último lugar em que uma lista vazia ainda cabe.
        let fim = (avisos.rva + avisos.tamanho) & !7;
        let vazio = (avisos.rva..fim).step_by(8).find(|&r| u64_em(COM_TLS, arq(r), "") == Ok(0)).unwrap();

        let f = Err(Erro::Formato("diretório de TLS"));
        let a = Err(Erro::Formato("avisos de TLS"));
        let reservado = Err(Erro::SemSuporte("TLS com características reservadas"));
        let casos: Vec<(&str, Vec<(usize, u32)>, Res<()>)> = vec![
            ("sem troca", vec![], Ok(())),
            ("sem TLS", vec![(dir, 0), (dir + 4, 0)], Ok(())),
            ("diretório sem endereço", vec![(dir, 0)], f.clone()),
            ("diretório curto", vec![(dir + 4, 39)], f.clone()),
            ("diretório fora do arquivo", vec![(dir, im.tamanho)], f.clone()),
            ("modelo ao contrário", vec![(d, va(t.modelo) + t.dados + 1)], f.clone()),
            ("modelo vazio", vec![(d, va(t.modelo) + t.dados)], Ok(())),
            ("modelo até o fim da seção", vec![(d + 8, va(modelo.rva + modelo.tamanho))], Ok(())),
            ("modelo um byte além da seção", vec![(d + 8, va(modelo.rva + modelo.tamanho) + 1)], f.clone()),
            ("modelo antes da imagem", vec![(d + 4, 0)], f.clone()),
            ("índice em código", vec![(d + 16, va(codigo.rva))], f.clone()),
            ("índice em dados só de leitura", vec![(d + 16, va(avisos.rva))], f.clone()),
            ("índice desalinhado", vec![(d + 16, va(t.indice) + 2)], f.clone()),
            ("índice além da seção", vec![(d + 16, va((indice.rva + indice.tamanho).next_multiple_of(4)))], f.clone()),
            ("sem índice", vec![(d + 16, 0), (d + 20, 0)], f.clone()),
            ("sem lista de avisos", vec![(d + 24, 0), (d + 28, 0)], Ok(())),
            ("lista vazia", vec![(d + 24, va(vazio))], Ok(())),
            ("lista desalinhada", vec![(d + 24, va(t.avisos) + 4)], f.clone()),
            ("lista além da seção", vec![(d + 24, va(fim))], f.clone()),
            ("aviso fora do código", vec![(arq(t.avisos), va(t.modelo))], a.clone()),
            ("o segundo aviso fora do código", vec![(arq(t.avisos) + 8, va(im.tamanho))], a),
            ("o maior alinhamento do formato", vec![(d + 36, 14 << 20)], Ok(())),
            ("alinhamento que o formato não tem", vec![(d + 36, 15 << 20)], reservado.clone()),
            ("bit reservado", vec![(d + 36, 5 << 20 | 1)], reservado),
        ];
        for (nome, trocas, quer) in casos {
            let mut b = COM_TLS.to_vec();
            trocar(&mut b, &trocas);
            for base in [im.base, 0x1_2345_0000] {
                assert_eq!(pronta(&b, base).map(drop), quer, "{nome}");
            }
        }
        let alinha = |bits: u32| {
            let mut b = COM_TLS.to_vec();
            trocar(&mut b, &[(d + 36, bits << 20)]);
            Imagem::ler(&b).unwrap().tls.unwrap().alinhar
        };
        assert_eq!([0, 1, 2, 7, 14].map(alinha), [1, 1, 2, 64, 8192]);
    }

    #[test]
    fn arquivo_estragado_da_erro_e_nunca_panico() {
        for modulo in [MODULO, COM_TLS] {
            estragar(modulo);
        }
    }
    fn estragar(modulo: &[u8]) {
        for n in 0..modulo.len().min(4096) {
            assert!(pronta(&modulo[..n], 0x1000_0000).is_err());
        }
        let mut x = 1u64;
        let mut acaso = |n: usize| {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (x >> 33) as usize % n
        };
        for _ in 0..60_000 {
            let mut b = modulo.to_vec();
            for _ in 0..=acaso(4) {
                // Metade nos cabeçalhos, metade em qualquer lugar.
                let onde = if acaso(2) == 0 { acaso(1024) } else { acaso(b.len()) };
                b[onde] = [0, 0xff, 0x7f, 0x80, acaso(256) as u8][acaso(5)];
            }
            let _ = pronta(&b, 0x1000_0000);
            let _ = Imagem::ler(&b).and_then(|im| im.dependencias(&b));
        }
    }
}

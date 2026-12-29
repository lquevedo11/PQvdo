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

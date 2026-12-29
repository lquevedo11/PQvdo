use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

use fruki_core::fruki_menu::{FrukiButton as B, FrukiHotkey};

const CABECA: &str = "fruki-controle 1";
/// O arquivo tem quatro linhas curtas; mais que isto não é nosso.
const MAXIMO: u64 = 4096;

const BOTOES: [(&str, B); 17] = [
    ("sul", B::South), ("leste", B::East), ("oeste", B::West), ("norte", B::North), ("cima", B::DpadUp), ("baixo", B::DpadDown),
    ("esquerda", B::DpadLeft), ("direita", B::DpadRight), ("ombro-e", B::Lb), ("ombro-d", B::Rb), ("gatilho-e", B::Lt), ("gatilho-d", B::Rt),
    ("direcional-e", B::LeftStick), ("direcional-d", B::RightStick), ("menu", B::Menu), ("view", B::View), ("touchpad", B::Touchpad),
];

/// O botão de uma máscara com um só.
pub(crate) fn um_so(mascara: u32) -> Option<B> {
    BOTOES.iter().map(|(_, b)| *b).find(|b| b.mask() == mascara)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Familia {
    Xbox,
    DualSense,
}

/// Os atalhos de cada família de controle: painel rápido e completo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Perfil([[Option<B>; 2]; 2]);

impl Default for Perfil {
    /// O touchpad do DualSense não chega a jogo nenhum pelo XInput: abre o
    /// painel completo sem tirar nada. Num controle de Xbox todo botão que o
    /// Windows mostra é do jogo, então ele começa sem atalho, e é o jogador
    /// quem escolhe do que abrir mão.
    fn default() -> Self {
        Self([[None, None], [None, Some(B::Touchpad)]])
    }
}

const LUGARES: [(&str, Familia, FrukiHotkey); 4] = [
    ("xbox.rapido", Familia::Xbox, FrukiHotkey::F9),
    ("xbox.completo", Familia::Xbox, FrukiHotkey::F10),
    ("dualsense.rapido", Familia::DualSense, FrukiHotkey::F9),
    ("dualsense.completo", Familia::DualSense, FrukiHotkey::F10),
];

fn indice(qual: FrukiHotkey) -> usize {
    match qual {
        FrukiHotkey::F9 => 0,
        FrukiHotkey::F10 => 1,
    }
}

impl Perfil {
    pub fn atalho(&self, f: Familia, qual: FrukiHotkey) -> Option<B> {
        self.0[f as usize][indice(qual)]
    }

    pub(crate) fn por(&mut self, f: Familia, qual: FrukiHotkey, b: Option<B>) {
        self.0[f as usize][indice(qual)] = b;
    }

    fn texto(&self) -> String {
        let mut t = format!("{CABECA}\n");
        for (nome, f, qual) in LUGARES {
            let b = self.atalho(f, qual);
            let b = b.and_then(|b| BOTOES.iter().find(|(_, x)| *x == b)).map_or("nenhum", |(n, _)| n);
            t += &format!("{nome}={b}\n");
        }
        t
    }

    /// Tudo ou nada: um arquivo que não é exatamente o nosso não vale.
    fn de_texto(t: &str) -> Option<Self> {
        let mut linhas = t.lines();
        if linhas.next()? != CABECA {
            return None;
        }
        let mut p = Self([[None; 2]; 2]);
        for (nome, f, qual) in LUGARES {
            let b = linhas.next()?.strip_prefix(nome)?.strip_prefix('=')?;
            let b = if b == "nenhum" { None } else { Some(BOTOES.iter().find(|(n, x)| *n == b && !crate::do_menu(*x))?.1) };
            p.por(f, qual, b);
        }
        let repete = p.0.iter().any(|[a, b]| a.is_some() && a == b);
        (linhas.next().is_none() && !repete).then_some(p)
    }

    /// `Ok(None)` se ainda não há arquivo. Um arquivo estragado é erro, e fica
    /// onde está até a próxima troca de atalho.
    pub fn ler(caminho: &Path) -> io::Result<Option<Self>> {
        let f = match File::open(caminho) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let mut t = String::new();
        f.take(MAXIMO).read_to_string(&mut t)?;
        Self::de_texto(&t).map(Some).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "perfil de controle que não se entende"))
    }

    pub fn guardar(&self, caminho: &Path) -> io::Result<()> {
        gravar(caminho, self.texto().as_bytes())
    }
}

/// Escreve ao lado e troca de uma vez: quem lê vê o antigo ou o novo, nunca
/// um pedaço, mesmo se o PC desligar no meio.
pub fn gravar(caminho: &Path, dados: &[u8]) -> io::Result<()> {
    if let Some(pasta) = caminho.parent() {
        fs::create_dir_all(pasta)?;
    }
    // O número do processo separa dois programas guardando ao mesmo tempo.
    let novo = caminho.with_extension(format!("{}.novo", std::process::id()));
    let escrito = File::create(&novo)
        .and_then(|mut f| f.write_all(dados).and_then(|()| f.sync_all()))
        .and_then(|()| fs::rename(&novo, caminho));
    if escrito.is_err() {
        let _ = fs::remove_file(&novo);
    }
    escrito
}

#[cfg(test)]
mod provas {
    use super::*;

    fn pasta(nome: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("fruki-perfil-{nome}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn vai_e_volta_e_substitui() {
        let dir = pasta("volta");
        let arq = dir.join("nova").join("controle.txt");
        assert_eq!(Perfil::ler(&arq).unwrap(), None);
        let mut p = Perfil::default();
        for (_, b) in BOTOES.into_iter().filter(|(_, b)| !crate::do_menu(*b)) {
            p.por(Familia::Xbox, FrukiHotkey::F9, Some(b));
            p.por(Familia::DualSense, FrukiHotkey::F10, Some(b));
            p.guardar(&arq).unwrap();
            assert_eq!(Perfil::ler(&arq).unwrap(), Some(p));
        }
        assert_eq!(fs::read_dir(arq.parent().unwrap()).unwrap().count(), 1, "sobrou arquivo de passagem");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn falhar_no_meio_guarda_o_antigo() {
        let dir = pasta("falha");
        let arq = dir.join("controle.txt");
        let antigo = Perfil::default();
        antigo.guardar(&arq).unwrap();
        // Um desligamento antes da troca deixa só um pedaço ao lado.
        fs::write(dir.join("controle.1.novo"), "fruki-con").unwrap();
        assert_eq!(Perfil::ler(&arq).unwrap(), Some(antigo));
        // E sem poder trocar, o destino não muda e nada sobra.
        let preso = dir.join("ocupado");
        fs::create_dir_all(preso.join("cheio")).unwrap();
        assert!(antigo.guardar(&preso).is_err());
        assert!(preso.join("cheio").exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn quem_le_no_meio_nunca_ve_um_pedaco() {
        let dir = pasta("corrida");
        let arq = dir.join("controle.txt");
        let mut b = Perfil::default();
        b.por(Familia::Xbox, FrukiHotkey::F10, Some(B::View));
        Perfil::default().guardar(&arq).unwrap();
        std::thread::scope(|s| {
            let escreve = s.spawn(|| (0..100).for_each(|i| if i % 2 == 0 { b } else { Perfil::default() }.guardar(&arq).unwrap()));
            while !escreve.is_finished() {
                let p = Perfil::ler(&arq).unwrap().unwrap();
                assert!(p == b || p == Perfil::default());
            }
        });
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn arquivo_alheio_ou_estragado_nao_vale() {
        let bom = Perfil::default().texto();
        assert_eq!(Perfil::de_texto(&bom), Some(Perfil::default()));
        for i in 0..bom.len() - 1 {
            assert_eq!(Perfil::de_texto(&bom[..i]), None, "cortado em {i}");
        }
        for ruim in [
            bom.replace("controle 1", "controle 2"),
            bom.replace("touchpad", "turbo"),
            bom.replace("touchpad", "sul"),
            bom.replace("dualsense.rapido=nenhum", "dualsense.rapido=touchpad"),
            format!("{bom}senha=1\n"),
        ] {
            assert_eq!(Perfil::de_texto(&ruim), None, "{ruim}");
        }
    }
}

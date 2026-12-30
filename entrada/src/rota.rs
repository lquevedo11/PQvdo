use crate::{Controle, Fonte};

/// Quanto tempo outro controle tem de ser usado sozinho para tomar a vez. Cobre
/// o atraso entre um aparelho e a cópia emulada dele.
const SOZINHO_MS: u64 = 100;
const EIXO_USADO: u16 = 20_000;
const EIXO_PARADO: u16 = 6_000;

/// Qual controle vale: o que está em uso, e só ele.
///
/// Com o Steam Input, ou outro emulador, um DualSense aparece duas vezes: por
/// ele mesmo e como XInput. Não há interface pública que diga que são o mesmo,
/// mas a cópia se mexe junto com o original. Então nunca se somam dois, e outro
/// só toma a vez depois de usado com o atual parado, o que uma cópia não faz.
/// Dois aparelhos de verdade se revezam sem perder nenhum dos dois.
#[derive(Default)]
pub struct Rota {
    atual: Option<Fonte>,
    /// Quando o atual parou; `None` enquanto se mexe.
    parado_desde: Option<u64>,
    /// Quem está se mexendo sozinho, e desde quando.
    sozinho: Option<(Fonte, u64)>,
}

fn maior_eixo(c: &Controle) -> u16 {
    c.eixos.iter().map(|e| e.unsigned_abs()).max().unwrap_or(0)
}
/// Alguém está usando: aperto de verdade, não um direcional gasto.
fn em_uso(c: &Controle) -> bool {
    c.botoes != 0 || c.gatilhos.iter().any(|&g| g > crate::GATILHO_APERTADO) || maior_eixo(c) > EIXO_USADO
}
/// Ninguém está mexendo. Entre isto e `em_uso` fica a dúvida, e na dúvida
/// ninguém troca de lugar.
fn parado(c: &Controle) -> bool {
    c.botoes == 0 && c.gatilhos.iter().all(|&g| g <= crate::GATILHO_SOLTO) && maior_eixo(c) < EIXO_PARADO
}

impl Rota {
    /// A posição do XInput que vale agora; `None` se não há controle ou ele não veio por lá.
    #[cfg(any(windows, test))]
    pub(crate) fn posicao(&self) -> Option<u32> {
        match self.atual {
            Some(Fonte::XInput(i)) => Some(i),
            _ => None,
        }
    }

    /// `ligados` em ordem de preferência para quando ninguém foi usado ainda.
    pub fn escolher(&mut self, ligados: &[(Fonte, Controle)], agora: u64) -> Option<(Fonte, Controle)> {
        let Some(&atual) = ligados.iter().find(|(f, _)| Some(*f) == self.atual) else {
            let novo = ligados.iter().find(|(_, c)| em_uso(c)).or(ligados.first()).copied();
            *self = Self { atual: novo.map(|(f, _)| f), parado_desde: Some(agora), sozinho: None };
            return novo;
        };
        self.parado_desde = parado(&atual.1).then(|| self.parado_desde.unwrap_or(agora));
        let outro = ligados.iter().find(|(f, c)| *f != atual.0 && em_uso(c));
        // O fim de um aperto da cópia, logo depois do original, não é uso novo.
        let calmo = self.parado_desde.is_some_and(|p| agora.saturating_sub(p) >= SOZINHO_MS);
        let Some(&outro) = outro.filter(|_| calmo) else {
            self.sozinho = None;
            return Some(atual);
        };
        let desde = self.sozinho.filter(|(f, _)| *f == outro.0).map_or(agora, |(_, d)| d);
        if agora.saturating_sub(desde) < SOZINHO_MS {
            self.sozinho = Some((outro.0, desde));
            return Some(atual);
        }
        *self = Self { atual: Some(outro.0), parado_desde: None, sozinho: None };
        Some(outro)
    }
}

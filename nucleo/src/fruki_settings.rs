//! Original typed settings contract: defaults come from the Fruki runtime,
//! requests are not reported as applied before actual acknowledgement.
use std::collections::BTreeMap;
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FrukiSettingId {
    GraphicsApi,
    VSync,
    FrameGen,
    Reflex,
    DrawDistance,
    VehicleDensity,
    PedestrianDensity,
    Resolution,
    TextureQuality,
    MemoryProfile,
}
impl FrukiSettingId {
    /// Plain Portuguese guidance, not measured performance claims; actual
    /// availability, ranges, defaults and restart requirement come from runtime.
    pub fn explain(self) -> &'static str {
        match self {
            Self::GraphicsApi => {
                "Seleciona o backend gráfico. Só APIs implementadas e validadas podem ser escolhidas; a troca pode exigir reiniciar o jogo."
            }
            Self::VSync => {
                "Sincroniza a apresentação dos quadros com a atualização da tela, ajudando a evitar cortes na imagem. Pode alterar a latência percebida."
            }
            Self::FrameGen => {
                "Gera quadros intermediários para aumentar a cadência exibida. Não aumenta os FPS renderizados nativamente; pode exigir recursos de GPU e afetar a latência."
            }
            Self::Reflex => {
                "Quando suportado, reduz a latência de resposta coordenando o processamento de quadros entre CPU e GPU. Não é um aumento garantido de FPS."
            }
            Self::DrawDistance => {
                "Controla a distância em que o mundo e os objetos são renderizados. Valores maiores podem mostrar mais detalhes distantes e exigir mais processamento e memória."
            }
            Self::VehicleDensity => {
                "Ajusta a quantidade de veículos gerados no mundo onde o jogo permite. Valores maiores podem aumentar a carga de simulação e renderização."
            }
            Self::PedestrianDensity => {
                "Ajusta a quantidade de pedestres gerados onde o jogo permite. Valores maiores podem aumentar a carga de simulação e renderização."
            }
            Self::Resolution => {
                "Controla a resolução renderizada da imagem. Resoluções maiores podem melhorar a nitidez e aumentar o custo gráfico e de memória."
            }
            Self::TextureQuality => {
                "Controla o nível de detalhe solicitado para texturas. Qualidade maior pode elevar o consumo de VRAM; o perfil adaptativo não deve baixá-la silenciosamente."
            }
            Self::MemoryProfile => {
                "Ajusta a gestão de memória e porções de trabalho em segundo plano de acordo com o hardware e limites reais. A escolha de qualidade de imagem permanece separada."
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrukiValue {
    Toggle(bool),
    Choice(u16),
    Step(i32),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrukiDomain {
    Toggle,
    Choices(Vec<u16>),
    Range { min: i32, max: i32, step: u32 },
}
impl FrukiDomain {
    fn accepts(&self, v: FrukiValue) -> bool {
        match (self, v) {
            (Self::Toggle, FrukiValue::Toggle(_)) => true,
            (Self::Choices(c), FrukiValue::Choice(v)) => c.contains(&v),
            (Self::Range { min, max, step }, FrukiValue::Step(v)) => {
                *step > 0
                    && min <= max
                    && v >= *min
                    && v <= *max
                    && (i64::from(v) - i64::from(*min)) % i64::from(*step) == 0
            }
            _ => false,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrukiApply {
    Immediate,
    Restart,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrukiSettingSpec {
    pub id: FrukiSettingId,
    pub domain: FrukiDomain,
    pub default: FrukiValue,
    pub apply: FrukiApply,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrukiSettingStatus {
    Applied,
    AwaitingConfirmation,
    PendingRestart,
    Failed,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrukiSettingState {
    pub spec: FrukiSettingSpec,
    pub effective: FrukiValue,
    pub previous_effective: Option<FrukiValue>,
    pub requested: FrukiValue,
    pub status: FrukiSettingStatus,
    revision: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrukiSettingIntent {
    pub id: FrukiSettingId,
    pub revision: u64,
    pub value: FrukiValue,
    pub apply: FrukiApply,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrukiSettingError {
    Unsupported,
    Invalid,
    Duplicate,
    Stale,
    RevisionExhausted,
}
#[derive(Debug, Default)]
pub struct FrukiSettings {
    items: BTreeMap<FrukiSettingId, FrukiSettingState>,
}
impl FrukiSettings {
    /// Register only a setting with a proven backend capability. Real default,
    /// range and restart semantics are supplied by that backend, not invented UI.
    pub fn register(
        &mut self,
        spec: FrukiSettingSpec,
        effective: FrukiValue,
    ) -> Result<(), FrukiSettingError> {
        if self.items.contains_key(&spec.id) {
            return Err(FrukiSettingError::Duplicate);
        }
        if !spec.domain.accepts(spec.default) || !spec.domain.accepts(effective) {
            return Err(FrukiSettingError::Invalid);
        }
        self.items.insert(
            spec.id,
            FrukiSettingState {
                spec,
                effective,
                previous_effective: None,
                requested: effective,
                status: FrukiSettingStatus::Applied,
                revision: 0,
            },
        );
        Ok(())
    }
    pub fn get(&self, id: FrukiSettingId) -> Option<&FrukiSettingState> {
        self.items.get(&id)
    }
    pub fn entries(&self) -> impl Iterator<Item = &FrukiSettingState> {
        self.items.values()
    }
    pub fn request(
        &mut self,
        id: FrukiSettingId,
        value: FrukiValue,
    ) -> Result<FrukiSettingIntent, FrukiSettingError> {
        let x = self
            .items
            .get_mut(&id)
            .ok_or(FrukiSettingError::Unsupported)?;
        if !x.spec.domain.accepts(value) {
            return Err(FrukiSettingError::Invalid);
        }
        x.revision = x
            .revision
            .checked_add(1)
            .ok_or(FrukiSettingError::RevisionExhausted)?;
        x.requested = value;
        x.status = if value == x.effective {
            FrukiSettingStatus::Applied
        } else {
            match x.spec.apply {
                FrukiApply::Immediate => FrukiSettingStatus::AwaitingConfirmation,
                FrukiApply::Restart => FrukiSettingStatus::PendingRestart,
            }
        };
        Ok(FrukiSettingIntent {
            id,
            revision: x.revision,
            value,
            apply: x.spec.apply,
        })
    }
    pub fn reset_default(
        &mut self,
        id: FrukiSettingId,
    ) -> Result<FrukiSettingIntent, FrukiSettingError> {
        let v = self
            .get(id)
            .ok_or(FrukiSettingError::Unsupported)?
            .spec
            .default;
        self.request(id, v)
    }
    /// Call only after the runtime has observed its effective value, including
    /// after a real restart when required. A rejected request does not overwrite
    /// the observed value. Never acknowledge an old revision as the new setting.
    pub fn acknowledge(
        &mut self,
        intent: FrukiSettingIntent,
        actual: Option<FrukiValue>,
    ) -> Result<(), FrukiSettingError> {
        let x = self
            .items
            .get_mut(&intent.id)
            .ok_or(FrukiSettingError::Unsupported)?;
        if x.revision != intent.revision
            || x.requested != intent.value
            || x.spec.apply != intent.apply
        {
            return Err(FrukiSettingError::Stale);
        }
        match actual {
            Some(v) if x.spec.domain.accepts(v) => {
                if x.effective != v {
                    x.previous_effective = Some(x.effective);
                    x.effective = v;
                }
                x.status = if x.requested == v {
                    FrukiSettingStatus::Applied
                } else {
                    FrukiSettingStatus::Failed
                };
                Ok(())
            }
            Some(_) => Err(FrukiSettingError::Invalid),
            None => {
                x.status = FrukiSettingStatus::Failed;
                Ok(())
            }
        }
    }
}

/// Own Fruki preferences file: only observed values and explicit restart intent.
/// No game settings, saves, or backend capability/default is serialized.
const CONFIG_HEADER: &str = "fruki-ajustes 1";
const CONFIG_MAX: usize = 4096;

#[derive(Clone, Copy)]
struct ConfigEntry {
    id: FrukiSettingId,
    last: FrukiValue,
    before: Option<FrukiValue>,
    target: FrukiValue,
}

fn config_key(id: FrukiSettingId) -> &'static str {
    match id {
        FrukiSettingId::GraphicsApi => "api",
        FrukiSettingId::VSync => "vsync",
        FrukiSettingId::FrameGen => "framegen",
        FrukiSettingId::Reflex => "reflex",
        FrukiSettingId::DrawDistance => "draw-distance",
        FrukiSettingId::VehicleDensity => "vehicles",
        FrukiSettingId::PedestrianDensity => "pedestrians",
        FrukiSettingId::Resolution => "resolution",
        FrukiSettingId::TextureQuality => "textures",
        FrukiSettingId::MemoryProfile => "memory-profile",
    }
}
fn config_value(v: FrukiValue) -> String {
    match v {
        FrukiValue::Toggle(b) => if b { "t1" } else { "t0" }.to_owned(),
        FrukiValue::Choice(n) => format!("c{n}"),
        FrukiValue::Step(n) => format!("s{n}"),
    }
}
fn parse_value(t: &str) -> Option<FrukiValue> {
    let v = match t {
        "t0" => FrukiValue::Toggle(false),
        "t1" => FrukiValue::Toggle(true),
        _ if t.starts_with('c') => FrukiValue::Choice(t[1..].parse().ok()?),
        _ if t.starts_with('s') => FrukiValue::Step(t[1..].parse().ok()?),
        _ => return None,
    };
    (config_value(v) == t).then_some(v)
}

impl FrukiSettings {
    /// Consume only immediate intents backed by an accepted observation. An
    /// occluded/unsuccessful presentation supplies None and leaves them pending.
    /// Stale revisions cannot overwrite a new request.
    pub fn observe_immediate(
        &mut self,
        pending: &mut Vec<FrukiSettingIntent>,
        observation: Option<(FrukiSettingId, FrukiValue)>,
    ) -> bool {
        let Some((id, actual)) = observation else { return false };
        let mut committed = false;
        pending.retain(|p| {
            if p.id != id || p.apply != FrukiApply::Immediate {
                return true;
            }
            match self.acknowledge(*p, Some(actual)) {
                Ok(()) => { committed = true; false }
                Err(FrukiSettingError::Stale | FrukiSettingError::Unsupported) => false,
                Err(_) => true,
            }
        });
        committed
    }

    /// Last accepted value, previous observation and (only for restart) requested
    /// target. An immediate request not yet observed never becomes a preference.
    pub fn config_text(&self) -> String {
        let mut text = format!("{CONFIG_HEADER}\n");
        for x in self.items.values() {
            let target = if x.status == FrukiSettingStatus::PendingRestart
                && x.spec.apply == FrukiApply::Restart
            {
                x.requested
            } else {
                x.effective
            };
            text += &format!(
                "{}={},{},{}\n",
                config_key(x.spec.id),
                config_value(x.effective),
                x.previous_effective.map(config_value).as_deref().unwrap_or("-"),
                config_value(target)
            );
        }
        text
    }

    fn parse_config(&self, text: &str) -> Result<Vec<ConfigEntry>, FrukiSettingError> {
        if text.len() > CONFIG_MAX || !text.is_ascii() {
            return Err(FrukiSettingError::Invalid);
        }
        let mut lines = text.lines();
        if lines.next() != Some(CONFIG_HEADER) {
            return Err(FrukiSettingError::Invalid);
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut entries = Vec::new();
        for line in lines {
            let (key, values) = line.split_once('=').ok_or(FrukiSettingError::Invalid)?;
            // Only options actually registered in this runtime are accepted.
            let x = self.items.values().find(|x| config_key(x.spec.id) == key)
                .ok_or(FrukiSettingError::Unsupported)?;
            if !seen.insert(x.spec.id) {
                return Err(FrukiSettingError::Duplicate);
            }
            let mut fields = values.split(',');
            let last = fields.next().and_then(parse_value).ok_or(FrukiSettingError::Invalid)?;
            let before = match fields.next() {
                Some("-") => None,
                Some(v) => Some(parse_value(v).ok_or(FrukiSettingError::Invalid)?),
                None => return Err(FrukiSettingError::Invalid),
            };
            let target = fields.next().and_then(parse_value).ok_or(FrukiSettingError::Invalid)?;
            if fields.next().is_some()
                || !x.spec.domain.accepts(last)
                || !x.spec.domain.accepts(target)
                || before.is_some_and(|v| !x.spec.domain.accepts(v) || v == last)
                || (x.spec.apply == FrukiApply::Immediate && target != last)
            {
                return Err(FrukiSettingError::Invalid);
            }
            entries.push(ConfigEntry { id: x.spec.id, last, before, target });
        }
        Ok(entries)
    }

    /// Only before runtime requests. Parse/validate the whole file first.
    /// Registered defaults, capability, restart semantics and observed current
    /// values remain owned by the backend. Return fresh intents, not fake acks.
    pub fn restore_config(&mut self, text: &str) -> Result<Vec<FrukiSettingIntent>, FrukiSettingError> {
        if self.items.values().any(|x| x.revision != 0) {
            return Err(FrukiSettingError::Stale);
        }
        let entries = self.parse_config(text)?;
        let mut intents = Vec::new();
        for e in entries {
            let x = self.items.get_mut(&e.id).expect("validated registered id");
            x.previous_effective = if x.effective == e.last { e.before } else { Some(e.last) };
            // A target equal to the *observed* backend value is already applied.
            if x.effective != e.target {
                intents.push(self.request(e.id, e.target)?);
            }
        }
        Ok(intents)
    }

    /// Bounded read of our own configuration file; missing is not an error.
    fn read_config_text(path: &std::path::Path) -> std::io::Result<Option<String>> {
        use std::io::{Error, ErrorKind, Read};
        let f = match std::fs::File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let mut text = String::new();
        f.take((CONFIG_MAX + 1) as u64).read_to_string(&mut text)?;
        if text.len() > CONFIG_MAX {
            return Err(Error::new(ErrorKind::InvalidData, "arquivo de ajustes grande demais"));
        }
        Ok(Some(text))
    }

    pub fn load_config(&mut self, path: &std::path::Path) -> std::io::Result<Option<Vec<FrukiSettingIntent>>> {
        Self::read_config_text(path)?.map(|t| {
            self.restore_config(&t).map_err(|e|
                std::io::Error::new(std::io::ErrorKind::InvalidData, format!("ajustes Fruki inválidos: {e:?}")))
        }).transpose()
    }

    /// Refuse an unrelated or corrupt file before replacing it. The caller
    /// chooses a trusted directory and performs the existing atomic write.
    pub fn check_config_destination(&self, path: &std::path::Path) -> std::io::Result<()> {
        if let Some(t) = Self::read_config_text(path)? {
            self.parse_config(&t).map_err(|e|
                std::io::Error::new(std::io::ErrorKind::InvalidData, format!("não é um arquivo de ajustes Fruki válido: {e:?}")))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn v(id: FrukiSettingId, apply: FrukiApply) -> FrukiSettingSpec {
        FrukiSettingSpec {
            id,
            domain: FrukiDomain::Toggle,
            default: FrukiValue::Toggle(true),
            apply,
        }
    }
    #[test]
    fn immediate_is_pending_until_observed() {
        let mut s = FrukiSettings::default();
        let id = FrukiSettingId::VSync;
        s.register(v(id, FrukiApply::Immediate), FrukiValue::Toggle(true))
            .unwrap();
        let i = s.request(id, FrukiValue::Toggle(false)).unwrap();
        assert_eq!(s.get(id).unwrap().effective, FrukiValue::Toggle(true));
        assert_eq!(
            s.get(id).unwrap().status,
            FrukiSettingStatus::AwaitingConfirmation
        );
        s.acknowledge(i, Some(FrukiValue::Toggle(false))).unwrap();
        assert_eq!(s.get(id).unwrap().status, FrukiSettingStatus::Applied);
        let reset = s.reset_default(id).unwrap();
        assert_eq!(reset.value, FrukiValue::Toggle(true));
    }
    #[test]
    fn restart_and_failed_ack_do_not_claim_success() {
        let mut s = FrukiSettings::default();
        let id = FrukiSettingId::FrameGen;
        s.register(v(id, FrukiApply::Restart), FrukiValue::Toggle(true))
            .unwrap();
        let i = s.request(id, FrukiValue::Toggle(false)).unwrap();
        assert_eq!(
            s.get(id).unwrap().status,
            FrukiSettingStatus::PendingRestart
        );
        s.acknowledge(i, None).unwrap();
        assert_eq!(s.get(id).unwrap().status, FrukiSettingStatus::Failed);
        assert_eq!(s.get(id).unwrap().effective, FrukiValue::Toggle(true));
    }
    #[test]
    fn unsupported_options_cannot_be_changed_and_ranges_are_backend_defined() {
        let mut s = FrukiSettings::default();
        let id = FrukiSettingId::DrawDistance;
        assert_eq!(
            s.request(id, FrukiValue::Step(5)),
            Err(FrukiSettingError::Unsupported)
        );
        s.register(
            FrukiSettingSpec {
                id,
                domain: FrukiDomain::Range {
                    min: 20,
                    max: 100,
                    step: 10,
                },
                default: FrukiValue::Step(70),
                apply: FrukiApply::Immediate,
            },
            FrukiValue::Step(70),
        )
        .unwrap();
        assert_eq!(
            s.request(id, FrukiValue::Step(55)),
            Err(FrukiSettingError::Invalid)
        );
        assert!(s.request(id, FrukiValue::Step(50)).is_ok());
    }
    #[test]
    fn stale_replies_cannot_overwrite_new_request() {
        let mut s = FrukiSettings::default();
        let id = FrukiSettingId::Reflex;
        s.register(v(id, FrukiApply::Immediate), FrukiValue::Toggle(true))
            .unwrap();
        let a = s.request(id, FrukiValue::Toggle(false)).unwrap();
        let b = s.request(id, FrukiValue::Toggle(true)).unwrap();
        assert_eq!(
            s.acknowledge(a, Some(FrukiValue::Toggle(false))),
            Err(FrukiSettingError::Stale)
        );
        s.acknowledge(b, Some(FrukiValue::Toggle(true))).unwrap();
        assert_eq!(s.get(id).unwrap().effective, FrukiValue::Toggle(true));
    }
    #[test]
    fn contextual_default_previous_and_help_are_preserved() {
        let mut s = FrukiSettings::default();
        let id = FrukiSettingId::VSync;
        s.register(v(id, FrukiApply::Immediate), FrukiValue::Toggle(true))
            .unwrap();
        let i = s.request(id, FrukiValue::Toggle(false)).unwrap();
        s.acknowledge(i, Some(FrukiValue::Toggle(false))).unwrap();
        let state = s.get(id).unwrap();
        assert_eq!(state.previous_effective, Some(FrukiValue::Toggle(true)));
        assert_eq!(state.spec.default, FrukiValue::Toggle(true));
        assert!(id.explain().contains("tela"));
        assert!(FrukiSettingId::FrameGen.explain().contains("nativamente"));
    }
    #[test]
    fn config_ack_only_after_backend_observation() {
        let mut s = FrukiSettings::default();
        let id = FrukiSettingId::VSync;
        s.register(v(id, FrukiApply::Immediate), FrukiValue::Toggle(true)).unwrap();
        let original = s.config_text();
        let mut pending = vec![s.request(id, FrukiValue::Toggle(false)).unwrap()];
        assert!(!s.observe_immediate(&mut pending, None)); // e.g. Present occluded
        assert_eq!(pending.len(), 1);
        assert_eq!(s.config_text(), original);
        assert_eq!(s.get(id).unwrap().effective, FrukiValue::Toggle(true));
        assert_eq!(s.get(id).unwrap().status, FrukiSettingStatus::AwaitingConfirmation);
        assert!(s.observe_immediate(&mut pending, Some((id, FrukiValue::Toggle(false)))));
        assert!(pending.is_empty());
        assert_eq!(s.config_text(), "fruki-ajustes 1\nvsync=t0,t1,t0\n");

        let mut next = FrukiSettings::default();
        next.register(v(id, FrukiApply::Immediate), FrukiValue::Toggle(true)).unwrap();
        let mut restored = next.restore_config(&s.config_text()).unwrap();
        assert_eq!(restored.len(), 1);
        assert_eq!(next.get(id).unwrap().requested, FrukiValue::Toggle(false));
        assert_eq!(next.get(id).unwrap().effective, FrukiValue::Toggle(true));
        assert_eq!(next.get(id).unwrap().spec.default, FrukiValue::Toggle(true));
        assert_eq!(next.get(id).unwrap().status, FrukiSettingStatus::AwaitingConfirmation);
        assert!(!next.observe_immediate(&mut restored, None));
        assert!(next.observe_immediate(&mut restored, Some((id, FrukiValue::Toggle(false)))));
        assert_eq!(next.config_text(), s.config_text());
        assert_eq!(next.get(id).unwrap().previous_effective, Some(FrukiValue::Toggle(true)));
    }
    #[test]
    fn restart_preference_survives_but_is_not_confirmed_without_backend() {
        // A restart-capable backend spec is synthetic here; the current app's
        // single DX12 option cannot actually be changed.
        let mut a = FrukiSettings::default();
        let id = FrukiSettingId::FrameGen;
        a.register(v(id, FrukiApply::Restart), FrukiValue::Toggle(true)).unwrap();
        a.request(id, FrukiValue::Toggle(false)).unwrap();
        let snapshot = a.config_text();
        assert_eq!(snapshot, "fruki-ajustes 1\nframegen=t1,-,t0\n");
        let mut next = FrukiSettings::default();
        next.register(v(id, FrukiApply::Restart), FrukiValue::Toggle(true)).unwrap();
        let mut intents = next.restore_config(&snapshot).unwrap();
        assert_eq!(intents.len(), 1);
        assert_eq!(next.get(id).unwrap().effective, FrukiValue::Toggle(true));
        assert_eq!(next.get(id).unwrap().status, FrukiSettingStatus::PendingRestart);
        assert!(!next.observe_immediate(&mut intents, Some((id, FrukiValue::Toggle(false)))));
        assert_eq!(intents.len(), 1);
        assert_eq!(next.config_text(), snapshot);
        // A fresh backend running after restart really observes the new value.
        let mut observed = FrukiSettings::default();
        observed.register(v(id, FrukiApply::Restart), FrukiValue::Toggle(false)).unwrap();
        assert!(observed.restore_config(&snapshot).unwrap().is_empty());
        let state = observed.get(id).unwrap();
        assert_eq!(state.status, FrukiSettingStatus::Applied);
        assert_eq!(state.effective, FrukiValue::Toggle(false));
        assert_eq!(state.spec.default, FrukiValue::Toggle(true));
        assert_eq!(state.previous_effective, Some(FrukiValue::Toggle(true)));
    }

    #[test]
    fn config_rejects_unknown_version_domain_and_duplicate_atomically() {
        let mut s = FrukiSettings::default();
        s.register(v(FrukiSettingId::VSync, FrukiApply::Immediate), FrukiValue::Toggle(true)).unwrap();
        s.register(FrukiSettingSpec {
            id: FrukiSettingId::GraphicsApi,
            domain: FrukiDomain::Choices(vec![12]),
            default: FrukiValue::Choice(12),
            apply: FrukiApply::Restart,
        }, FrukiValue::Choice(12)).unwrap();
        let original = s.config_text();
        for text in [
            "fruki-ajustes 2\nvsync=t0,t1,t0\n",
            "fruki-ajustes 1\nvsync=t0,t1,t0\nframegen=t1,-,t0\n",
            "fruki-ajustes 1\nvsync=t0,t1,t0\nvsync=t1,-,t1\n",
            "fruki-ajustes 1\napi=c12,-,c13\n",
            "fruki-ajustes 1\nvsync=t1,-,t0\n",
            "fruki-ajustes 1\nvsync=t1,t1,t1\n",
            "fruki-ajustes 1\nvsync=t1,-,c1\n",
        ] {
            assert!(s.restore_config(text).is_err(), "accepted {text:?}");
            assert_eq!(s.config_text(), original);
        }
        assert!(s.restore_config(&"a".repeat(CONFIG_MAX + 1)).is_err());
        assert_eq!(s.get(FrukiSettingId::GraphicsApi).unwrap().effective, FrukiValue::Choice(12));
    }

    #[test]
    fn config_file_read_is_bounded_and_foreign_destination_refused() {
        use std::io::ErrorKind;
        let p = std::env::temp_dir().join(format!("fruki-settings-test-{}", std::process::id()));
        // create_dir, not remove_dir_all on arbitrary pre-existing paths.
        std::fs::create_dir(&p).unwrap();
        let f = p.join("ajustes-fruki.txt");
        let mut s = FrukiSettings::default();
        s.register(v(FrukiSettingId::VSync, FrukiApply::Immediate), FrukiValue::Toggle(true)).unwrap();
        assert_eq!(s.load_config(&f).unwrap(), None);
        assert!(s.check_config_destination(&f).is_ok());
        std::fs::write(&f, "other-file").unwrap();
        assert_eq!(s.load_config(&f).unwrap_err().kind(), ErrorKind::InvalidData);
        assert!(s.check_config_destination(&f).is_err());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "other-file");
        std::fs::write(&f, "a".repeat(CONFIG_MAX + 1)).unwrap();
        assert_eq!(s.load_config(&f).unwrap_err().kind(), ErrorKind::InvalidData);
        let saved = "fruki-ajustes 1\nvsync=t0,t1,t0\n";
        std::fs::write(&f, saved).unwrap();
        assert!(s.check_config_destination(&f).is_ok());
        let intents = s.load_config(&f).unwrap().unwrap();
        assert_eq!(intents.len(), 1);
        assert_eq!(s.get(FrukiSettingId::VSync).unwrap().effective, FrukiValue::Toggle(true));
        assert!(s.load_config(&f).is_err()); // runtime revision already exists
        std::fs::remove_file(&f).unwrap(); std::fs::remove_dir(&p).unwrap();
    }

}

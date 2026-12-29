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
}

//! Model for authorized, installed packages discovered by the actual runtime.
//! It does not grant entitlement, unpack content or claim the game loaded it.
use std::collections::BTreeMap;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrukiDiscoveredPack {
    pub id: String,
    pub label: String,
    pub installed: bool,
    pub entitled: bool,
    pub is_ultimate: bool,
    pub active: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrukiPackState {
    pub pack: FrukiDiscoveredPack,
    pub requested: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrukiPackError {
    Unknown,
    Unavailable,
    DuplicateId,
}
#[derive(Default, Debug)]
pub struct FrukiContent {
    packs: BTreeMap<String, FrukiPackState>,
}
impl FrukiContent {
    pub fn refresh(
        &mut self,
        discovered: Vec<FrukiDiscoveredPack>,
        prefer_ultimate: bool,
    ) -> Result<(), FrukiPackError> {
        let mut next = BTreeMap::new();
        for pack in discovered {
            if next.contains_key(&pack.id) {
                return Err(FrukiPackError::DuplicateId);
            }
            let allowed = pack.installed && pack.entitled;
            let requested = allowed
                && self
                    .packs
                    .get(&pack.id)
                    .map_or(pack.active || (prefer_ultimate && pack.is_ultimate), |x| {
                        x.requested
                    });
            next.insert(pack.id.clone(), FrukiPackState { pack, requested });
        }
        self.packs = next;
        Ok(())
    }
    pub fn entries(&self) -> impl Iterator<Item = &FrukiPackState> {
        self.packs.values()
    }
    /// Intent only: the executor must acknowledge the observed game's active state.
    pub fn request(&mut self, id: &str, enabled: bool) -> Result<(), FrukiPackError> {
        let p = self.packs.get_mut(id).ok_or(FrukiPackError::Unknown)?;
        if enabled && !(p.pack.installed && p.pack.entitled) {
            return Err(FrukiPackError::Unavailable);
        }
        p.requested = enabled;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn p(id: &str, allowed: bool, ultimate: bool) -> FrukiDiscoveredPack {
        FrukiDiscoveredPack {
            id: id.to_owned(),
            label: id.to_owned(),
            installed: true,
            entitled: allowed,
            is_ultimate: ultimate,
            active: false,
        }
    }
    #[test]
    fn ultimate_default_only_authorized_and_preference_persists() {
        let mut c = FrukiContent::default();
        c.refresh(vec![p("u", true, true), p("x", false, false)], true)
            .unwrap();
        assert!(c.entries().find(|p| p.pack.id == "u").unwrap().requested);
        assert_eq!(c.request("x", true), Err(FrukiPackError::Unavailable));
        c.request("u", false).unwrap();
        c.refresh(vec![p("u", true, true)], true).unwrap();
        assert!(!c.entries().next().unwrap().requested);
    }
    #[test]
    fn entitlement_revoked_disables_request() {
        let mut c = FrukiContent::default();
        c.refresh(vec![p("u", true, true)], true).unwrap();
        c.refresh(vec![p("u", false, true)], true).unwrap();
        assert!(!c.entries().next().unwrap().requested);
    }
}

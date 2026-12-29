use std::collections::{BTreeMap, BTreeSet};

const MIB: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FrukiResourceId(u64);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FrukiFences {
    pub graphics: u64,
    pub compute: u64,
    pub copy: u64,
}
impl FrukiFences {
    fn joined(self, other: Self) -> Self {
        Self {
            graphics: self.graphics.max(other.graphics),
            compute: self.compute.max(other.compute),
            copy: self.copy.max(other.copy),
        }
    }
    fn covered_by(self, finished: Self) -> bool {
        self.graphics <= finished.graphics
            && self.compute <= finished.compute
            && self.copy <= finished.copy
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrukiClass {
    Essential,
    Visible,
    Prefetch,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrukiRequest {
    pub bytes: u64,
    pub alignment: u64,
    pub class: FrukiClass,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrukiBudget {
    pub epoch: u64,
    pub limit_bytes: u64,
    pub usage_bytes: u64,
    /// Sequence watermark explicitly acknowledged by the executor: all
    /// successful allocations through this number were visible before query.
    pub accounted_through: u64,
    /// Budget reserved for other agreed workloads such as Frame Generation.
    pub external_reserve_bytes: u64,
    pub essential_reserve_bytes: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrukiHostMemory {
    pub physical_total: u64,
    pub physical_free: u64,
    pub commit_limit: u64,
    pub commit_free: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrukiHostState {
    Unknown,
    Healthy,
    Constrained,
    Recovering,
}
#[derive(Debug, Default)]
pub struct FrukiHostGuard {
    last_attempt: Option<u64>,
    last_valid: Option<u64>,
    throttled: bool,
    recovered_samples: u8,
}
impl FrukiHostGuard {
    pub fn observe(&mut self, at_ms: u64, sample: Option<FrukiHostMemory>) -> FrukiHostState {
        if self
            .last_attempt
            .is_some_and(|at| at_ms >= at && at_ms - at < 250)
        {
            return self.state(at_ms);
        }
        if self.state(at_ms) == FrukiHostState::Unknown {
            self.throttled = false;
            self.recovered_samples = 0;
        }
        self.last_attempt = Some(at_ms);
        let Some(s) = sample.filter(|s| {
            s.physical_total > 0
                && s.physical_free <= s.physical_total
                && s.commit_limit > 0
                && s.commit_free <= s.commit_limit
        }) else {
            self.recovered_samples = 0;
            return self.state(at_ms);
        };
        self.last_valid = Some(at_ms);
        let phys_floor = (s.physical_total / 32).clamp(768 * MIB, 2048 * MIB);
        let commit_floor = (s.commit_limit / 64).clamp(512 * MIB, 1024 * MIB);
        if s.physical_free < phys_floor || s.commit_free < commit_floor {
            self.throttled = true;
            self.recovered_samples = 0;
        } else if self.throttled {
            if s.physical_free >= phys_floor.saturating_add(512 * MIB)
                && s.commit_free >= commit_floor.saturating_add(256 * MIB)
            {
                self.recovered_samples = self.recovered_samples.saturating_add(1);
                if self.recovered_samples >= 4 {
                    self.throttled = false;
                    self.recovered_samples = 0;
                }
            } else {
                self.recovered_samples = 0;
            }
        }
        self.state(at_ms)
    }
    pub fn state(&self, at_ms: u64) -> FrukiHostState {
        if !self
            .last_valid
            .is_some_and(|at| at_ms >= at && at_ms - at <= 1250)
        {
            FrukiHostState::Unknown
        } else if !self.throttled {
            FrukiHostState::Healthy
        } else if self.recovered_samples == 0 {
            FrukiHostState::Constrained
        } else {
            FrukiHostState::Recovering
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrukiMemoryError {
    InvalidRequest,
    BudgetUnknown,
    StaleBudget,
    InvalidWatermark,
    HostPressure,
    BudgetExceeded,
    ResourceUnknown,
    WrongState,
    IdExhausted,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FrukiAllocation {
    bytes: u64,
    allocation_sequence: Option<u64>,
    retiring: bool,
    release_ready: bool,
    last_use: FrukiFences,
}
#[derive(Debug, Default)]
pub struct FrukiMemory {
    budget: Option<FrukiBudget>,
    resources: BTreeMap<FrukiResourceId, FrukiAllocation>,
    // Only allocations awaiting the measured watermark, ordered by commit.
    unaccounted_commits: BTreeMap<u64, u64>,
    // Only retirements awaiting a fence, not every live GPU resource.
    awaiting_release: BTreeSet<FrukiResourceId>,
    reserved_unaccounted: u64,
    next_id: u64,
    committed_sequence: u64,
    completed: FrukiFences,
}
impl FrukiMemory {
    pub fn update_budget(&mut self, snapshot: FrukiBudget) -> Result<(), FrukiMemoryError> {
        if snapshot.limit_bytes == 0 {
            return Err(FrukiMemoryError::BudgetUnknown);
        }
        if snapshot.accounted_through > self.committed_sequence {
            return Err(FrukiMemoryError::InvalidWatermark);
        }
        if self.budget.is_some_and(|old| {
            snapshot.epoch <= old.epoch || snapshot.accounted_through < old.accounted_through
        }) {
            return Err(FrukiMemoryError::StaleBudget);
        }
        // Reservations are charged on admission. Only newly observed commits
        // change that charge; never scan all live resources at a budget poll.
        while self
            .unaccounted_commits
            .first_key_value()
            .is_some_and(|(&seq, _)| seq <= snapshot.accounted_through)
        {
            let (_, bytes) = self.unaccounted_commits.pop_first().unwrap();
            self.reserved_unaccounted = self.reserved_unaccounted.saturating_sub(bytes);
        }
        self.budget = Some(snapshot);
        Ok(())
    }
    pub fn committed_sequence(&self) -> u64 {
        self.committed_sequence
    }
    pub fn pending_bytes(&self) -> u64 {
        self.reserved_unaccounted
    }
    pub fn live_count(&self) -> usize {
        self.resources.len()
    }
    pub fn headroom(&self, class: FrukiClass) -> Option<u64> {
        let b = self.budget?;
        let reserve = (b.limit_bytes / 16).max(128 * MIB).min(b.limit_bytes);
        let protect = if class == FrukiClass::Essential {
            0
        } else {
            b.essential_reserve_bytes
        };
        Some(
            b.limit_bytes
                .saturating_sub(reserve)
                .saturating_sub(b.external_reserve_bytes)
                .saturating_sub(protect)
                .saturating_sub(b.usage_bytes)
                .saturating_sub(self.reserved_unaccounted),
        )
    }
    /// A reservation is not residency. The executor commits only after a real
    /// successful allocation and supplies the resulting sequence in a fresh
    /// measured budget. Otherwise the reservation is counted conservatively.
    pub fn reserve(
        &mut self,
        req: FrukiRequest,
        host: FrukiHostState,
    ) -> Result<FrukiResourceId, FrukiMemoryError> {
        if req.bytes == 0 || !req.alignment.is_power_of_two() {
            return Err(FrukiMemoryError::InvalidRequest);
        }
        let bytes = req
            .bytes
            .checked_add(req.alignment - 1)
            .map(|x| x & !(req.alignment - 1))
            .ok_or(FrukiMemoryError::InvalidRequest)?;
        if req.class == FrukiClass::Prefetch && host != FrukiHostState::Healthy {
            return Err(FrukiMemoryError::HostPressure);
        }
        let room = self
            .headroom(req.class)
            .ok_or(FrukiMemoryError::BudgetUnknown)?;
        if bytes > room {
            return Err(FrukiMemoryError::BudgetExceeded);
        }
        let id = FrukiResourceId(
            self.next_id
                .checked_add(1)
                .ok_or(FrukiMemoryError::IdExhausted)?,
        );
        self.next_id = id.0;
        self.reserved_unaccounted = self
            .reserved_unaccounted
            .checked_add(bytes)
            .ok_or(FrukiMemoryError::BudgetExceeded)?;
        self.resources.insert(
            id,
            FrukiAllocation {
                bytes,
                allocation_sequence: None,
                retiring: false,
                release_ready: false,
                last_use: FrukiFences::default(),
            },
        );
        Ok(id)
    }
    pub fn commit(&mut self, id: FrukiResourceId) -> Result<u64, FrukiMemoryError> {
        let r = self
            .resources
            .get_mut(&id)
            .ok_or(FrukiMemoryError::ResourceUnknown)?;
        if r.allocation_sequence.is_some() || r.retiring {
            return Err(FrukiMemoryError::WrongState);
        }
        let seq = self
            .committed_sequence
            .checked_add(1)
            .ok_or(FrukiMemoryError::IdExhausted)?;
        r.allocation_sequence = Some(seq);
        self.committed_sequence = seq;
        self.unaccounted_commits.insert(seq, r.bytes);
        Ok(seq)
    }
    pub fn cancel(&mut self, id: FrukiResourceId) -> Result<(), FrukiMemoryError> {
        let r = *self
            .resources
            .get(&id)
            .ok_or(FrukiMemoryError::ResourceUnknown)?;
        if r.allocation_sequence.is_some() || r.retiring {
            return Err(FrukiMemoryError::WrongState);
        }
        self.resources.remove(&id);
        self.reserved_unaccounted = self.reserved_unaccounted.saturating_sub(r.bytes);
        Ok(())
    }
    /// Record all queues that reference this allocation, after a successful
    /// submission. Call per batch/resource, not per draw.
    pub fn note_use(
        &mut self,
        id: FrukiResourceId,
        required: FrukiFences,
    ) -> Result<(), FrukiMemoryError> {
        let r = self
            .resources
            .get_mut(&id)
            .ok_or(FrukiMemoryError::ResourceUnknown)?;
        if r.allocation_sequence.is_none() || r.retiring {
            return Err(FrukiMemoryError::WrongState);
        }
        r.last_use = r.last_use.joined(required);
        Ok(())
    }
    pub fn retire(&mut self, id: FrukiResourceId) -> Result<(), FrukiMemoryError> {
        let r = self
            .resources
            .get_mut(&id)
            .ok_or(FrukiMemoryError::ResourceUnknown)?;
        if r.allocation_sequence.is_none() || r.retiring {
            return Err(FrukiMemoryError::WrongState);
        }
        r.retiring = true;
        self.awaiting_release.insert(id);
        Ok(())
    }
    /// Returns newly safe release requests. The ledger remains charged until
    /// the executor confirms it has actually disposed of each GPU resource.
    pub fn collect_releasable(&mut self, finished: FrukiFences) -> Vec<FrukiResourceId> {
        self.completed = self.completed.joined(finished);
        let done: Vec<_> = self
            .awaiting_release
            .iter()
            .copied()
            .filter(|id| {
                self.resources
                    .get(id)
                    .is_some_and(|r| r.last_use.covered_by(self.completed))
            })
            .collect();
        for id in &done {
            self.awaiting_release.remove(id);
            self.resources.get_mut(id).unwrap().release_ready = true;
        }
        done
    }
    /// Makes a ready release retryable if the backend could not dispose of it.
    pub fn retry_release(&mut self, id: FrukiResourceId) -> Result<(), FrukiMemoryError> {
        let r = self
            .resources
            .get_mut(&id)
            .ok_or(FrukiMemoryError::ResourceUnknown)?;
        if !r.retiring || !r.release_ready {
            return Err(FrukiMemoryError::WrongState);
        }
        r.release_ready = false;
        self.awaiting_release.insert(id);
        Ok(())
    }
    pub fn confirm_release(&mut self, id: FrukiResourceId) -> Result<(), FrukiMemoryError> {
        let r = *self
            .resources
            .get(&id)
            .ok_or(FrukiMemoryError::ResourceUnknown)?;
        if !r.retiring || !r.release_ready || !r.last_use.covered_by(self.completed) {
            return Err(FrukiMemoryError::WrongState);
        }
        self.resources.remove(&id);
        if let Some(bytes) = r
            .allocation_sequence
            .and_then(|seq| self.unaccounted_commits.remove(&seq))
        {
            self.reserved_unaccounted = self.reserved_unaccounted.saturating_sub(bytes);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn snap(epoch: u64, used: u64, watermark: u64) -> FrukiBudget {
        FrukiBudget {
            epoch,
            limit_bytes: 5000 * MIB,
            usage_bytes: used * MIB,
            accounted_through: watermark,
            external_reserve_bytes: 384 * MIB,
            essential_reserve_bytes: 256 * MIB,
        }
    }
    fn req(mib: u64, class: FrukiClass) -> FrukiRequest {
        FrukiRequest {
            bytes: mib * MIB,
            alignment: 64 * 1024,
            class,
        }
    }
    #[test]
    fn absent_and_invalid_budget_do_not_allocate() {
        let mut m = FrukiMemory::default();
        assert_eq!(
            m.reserve(req(1, FrukiClass::Essential), FrukiHostState::Healthy),
            Err(FrukiMemoryError::BudgetUnknown)
        );
    }
    #[test]
    fn snapshot_watermark_prevents_double_counting() {
        let mut m = FrukiMemory::default();
        m.update_budget(snap(1, 3500, 0)).unwrap();
        let id = m
            .reserve(req(100, FrukiClass::Visible), FrukiHostState::Healthy)
            .unwrap();
        assert_eq!(m.pending_bytes(), 100 * MIB);
        let sequence = m.commit(id).unwrap();
        m.update_budget(snap(2, 3600, 0)).unwrap();
        assert_eq!(m.pending_bytes(), 100 * MIB);
        m.update_budget(snap(3, 3600, sequence)).unwrap();
        assert_eq!(m.pending_bytes(), 0);
    }
    #[test]
    fn heap_reserve_and_essential_protection() {
        let mut m = FrukiMemory::default();
        m.update_budget(snap(1, 3950, 0)).unwrap();
        assert!(
            m.headroom(FrukiClass::Essential).unwrap() > m.headroom(FrukiClass::Visible).unwrap()
        );
        assert_eq!(
            m.reserve(req(200, FrukiClass::Visible), FrukiHostState::Healthy),
            Err(FrukiMemoryError::BudgetExceeded)
        );
        assert!(
            m.reserve(req(200, FrukiClass::Essential), FrukiHostState::Healthy)
                .is_ok()
        );
    }
    #[test]
    fn over_budget_is_reported_even_for_essential() {
        let mut m = FrukiMemory::default();
        m.update_budget(snap(1, 5200, 0)).unwrap();
        assert_eq!(
            m.reserve(req(1, FrukiClass::Essential), FrukiHostState::Healthy),
            Err(FrukiMemoryError::BudgetExceeded)
        );
    }
    #[test]
    fn cancellation_and_pending_count() {
        let mut m = FrukiMemory::default();
        m.update_budget(snap(1, 3500, 0)).unwrap();
        let id = m
            .reserve(req(100, FrukiClass::Visible), FrukiHostState::Healthy)
            .unwrap();
        m.cancel(id).unwrap();
        assert_eq!(m.pending_bytes(), 0);
        assert_eq!(m.live_count(), 0);
    }
    #[test]
    fn retirement_requires_all_three_fences() {
        let mut m = FrukiMemory::default();
        m.update_budget(snap(1, 3500, 0)).unwrap();
        let id = m
            .reserve(req(100, FrukiClass::Visible), FrukiHostState::Healthy)
            .unwrap();
        m.commit(id).unwrap();
        m.note_use(
            id,
            FrukiFences {
                graphics: 4,
                compute: 2,
                copy: 6,
            },
        )
        .unwrap();
        m.note_use(
            id,
            FrukiFences {
                graphics: 2,
                compute: 3,
                copy: 5,
            },
        )
        .unwrap();
        m.retire(id).unwrap();
        assert_eq!(
            m.note_use(id, FrukiFences::default()),
            Err(FrukiMemoryError::WrongState)
        );
        assert!(
            m.collect_releasable(FrukiFences {
                graphics: 4,
                compute: 2,
                copy: 6
            })
            .is_empty()
        );
        assert_eq!(m.confirm_release(id), Err(FrukiMemoryError::WrongState));
        assert_eq!(
            m.collect_releasable(FrukiFences {
                graphics: 3,
                compute: 3,
                copy: 4
            }),
            vec![id]
        );
        assert_eq!(m.pending_bytes(), 100 * MIB);
        assert!(m.collect_releasable(FrukiFences::default()).is_empty());
        m.retry_release(id).unwrap();
        assert_eq!(m.collect_releasable(FrukiFences::default()), vec![id]);
        m.confirm_release(id).unwrap();
        assert_eq!(m.pending_bytes(), 0);
    }
    #[test]
    fn stale_budget_and_forged_ack_are_rejected() {
        let mut m = FrukiMemory::default();
        m.update_budget(snap(2, 3500, 0)).unwrap();
        assert_eq!(
            m.update_budget(snap(2, 3500, 0)),
            Err(FrukiMemoryError::StaleBudget)
        );
        assert_eq!(
            m.update_budget(snap(3, 3500, 1)),
            Err(FrukiMemoryError::InvalidWatermark)
        );
    }
    #[test]
    fn prefetch_defers_without_degrading_visible() {
        let mut m = FrukiMemory::default();
        m.update_budget(snap(1, 3500, 0)).unwrap();
        assert_eq!(
            m.reserve(req(1, FrukiClass::Prefetch), FrukiHostState::Constrained),
            Err(FrukiMemoryError::HostPressure)
        );
        assert!(
            m.reserve(req(1, FrukiClass::Visible), FrukiHostState::Constrained)
                .is_ok()
        );
    }
    #[test]
    fn hysteresis_requires_distinct_healthy_samples() {
        let mut g = FrukiHostGuard::default();
        let low = FrukiHostMemory {
            physical_total: 16 * 1024 * MIB,
            physical_free: 600 * MIB,
            commit_limit: 32 * 1024 * MIB,
            commit_free: 3000 * MIB,
        };
        let high = FrukiHostMemory {
            physical_free: 3000 * MIB,
            ..low
        };
        assert_eq!(g.observe(0, Some(low)), FrukiHostState::Constrained);
        for _ in 0..100 {
            assert_eq!(g.observe(250, Some(high)), FrukiHostState::Recovering);
        }
        for n in [500, 750] {
            assert_eq!(g.observe(n, Some(high)), FrukiHostState::Recovering);
        }
        assert_eq!(g.observe(1000, Some(high)), FrukiHostState::Healthy);
        assert_eq!(g.observe(2500, None), FrukiHostState::Unknown);
    }
}

#[cfg(test)]
mod perf_equivalence_tests {
    use super::*;
    #[test]
    fn indexes_match_full_scan_across_randomized_lifecycle() {
        let mut m = FrukiMemory::default();
        let budget = |epoch, ack| FrukiBudget {
            epoch,
            limit_bytes: 8 * 1024 * MIB,
            usage_bytes: 1024 * MIB,
            accounted_through: ack,
            external_reserve_bytes: 0,
            essential_reserve_bytes: 0,
        };
        let request = FrukiRequest {
            bytes: 65536,
            alignment: 65536,
            class: FrukiClass::Visible,
        };
        let mut epoch = 1;
        let mut rng = 0xabcde_u64;
        let mut now = 0u64;
        m.update_budget(budget(epoch, 0)).unwrap();
        for _ in 0..20_000 {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
            let op = (rng >> 32) % 9;
            let id = m
                .resources
                .keys()
                .nth((rng as usize) % m.resources.len().max(1))
                .copied();
            match (op, id) {
                (0 | 1, _) => {
                    let _ = m.reserve(request, FrukiHostState::Healthy);
                }
                (2, Some(k)) => {
                    let _ = m.commit(k);
                }
                (3, Some(k)) => {
                    let _ = m.cancel(k);
                }
                (4, Some(k)) => {
                    let _ = m.note_use(
                        k,
                        FrukiFences {
                            graphics: now + 1,
                            compute: now + 3,
                            copy: now + 2,
                        },
                    );
                    let _ = m.retire(k);
                }
                (5, _) => {
                    now += 1;
                    let f = FrukiFences {
                        graphics: now,
                        compute: now,
                        copy: now,
                    };
                    let expected = m
                        .resources
                        .iter()
                        .filter(|(_, r)| {
                            r.retiring
                                && !r.release_ready
                                && r.last_use.covered_by(m.completed.joined(f))
                        })
                        .map(|(id, _)| *id)
                        .collect::<Vec<_>>();
                    let actual = m.collect_releasable(f);
                    assert_eq!(actual, expected);
                }
                (6, Some(k)) => {
                    let _ = m.retry_release(k);
                }
                (7, Some(k)) => {
                    let _ = m.confirm_release(k);
                }
                (8, _) => {
                    let prev = m.budget.unwrap().accounted_through;
                    let ack = prev + (m.committed_sequence() - prev) / 2;
                    epoch += 1;
                    m.update_budget(budget(epoch, ack)).unwrap();
                    assert_eq!(
                        m.update_budget(budget(epoch, ack)),
                        Err(FrukiMemoryError::StaleBudget)
                    );
                }
                _ => {}
            }
            let w = m.budget.unwrap().accounted_through;
            let expected_total = m
                .resources
                .values()
                .filter(|r| r.allocation_sequence.is_none_or(|seq| seq > w))
                .map(|r| r.bytes)
                .sum::<u64>();
            assert_eq!(m.pending_bytes(), expected_total);
            let expected_commits = m
                .resources
                .values()
                .filter_map(|r| {
                    r.allocation_sequence
                        .filter(|seq| *seq > w)
                        .map(|seq| (seq, r.bytes))
                })
                .collect::<BTreeMap<_, _>>();
            assert_eq!(m.unaccounted_commits, expected_commits);
            let expected_wait = m
                .resources
                .iter()
                .filter(|(_, r)| r.retiring && !r.release_ready)
                .map(|(id, _)| *id)
                .collect::<BTreeSet<_>>();
            assert_eq!(m.awaiting_release, expected_wait);
        }
    }
}

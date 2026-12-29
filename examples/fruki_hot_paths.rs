use fruki_core::fruki_memory::*;
use fruki_core::fruki_spill::*;
use std::{hint::black_box, time::Instant};

const KIB: u64 = 1024;
const MIB: u64 = KIB * KIB;
const REQ: FrukiRequest = FrukiRequest {
    bytes: 64 * KIB,
    alignment: 64 * KIB,
    class: FrukiClass::Visible,
};
const HEALTHY: FrukiHostState = FrukiHostState::Healthy;
fn snap(epoch: u64, watermark: u64) -> FrukiBudget {
    FrukiBudget {
        epoch,
        limit_bytes: 8 * 1024 * MIB,
        usage_bytes: 1024 * MIB,
        accounted_through: watermark,
        external_reserve_bytes: 384 * MIB,
        essential_reserve_bytes: 256 * MIB,
    }
}
fn spill(at_ms: u64) -> FrukiSpillSample {
    FrukiSpillSample {
        at_ms,
        host: FrukiHostMemory {
            physical_total: 32 * 1024 * MIB,
            physical_free: 16 * 1024 * MIB,
            commit_limit: 64 * 1024 * MIB,
            commit_free: 32 * 1024 * MIB,
        },
        nonlocal_budget: 16 * 1024 * MIB,
        nonlocal_usage: 1024 * MIB,
        accounted_through: 0,
    }
}
fn mix(mut a: u64, b: u64) -> u64 {
    a ^= b;
    a.wrapping_mul(1099511628211)
}
fn main() {
    let n = std::env::args().nth(1).unwrap().parse::<usize>().unwrap();
    let rounds = 1024usize;
    let mut book = FrukiMemory::default();
    book.update_budget(snap(1, 0)).unwrap();
    let mut ids = Vec::with_capacity(n);
    for _ in 0..n {
        let id = book.reserve(REQ, HEALTHY).unwrap();
        book.commit(id).unwrap();
        ids.push(id);
    }
    let mut water = book.committed_sequence();
    book.update_budget(snap(2, water)).unwrap();
    let mut digest = 1469598103934665603;
    let start = Instant::now();
    for i in 0..rounds {
        let k = i % n;
        let old = ids[k];
        let f = FrukiFences {
            graphics: i as u64 + 1,
            compute: 0,
            copy: i as u64 + 2,
        };
        book.note_use(old, f).unwrap();
        book.retire(old).unwrap();
        let early = book.collect_releasable(FrukiFences {
            graphics: f.graphics,
            compute: 0,
            copy: f.copy - 1,
        });
        assert!(early.is_empty());
        let final_ids = book.collect_releasable(f);
        assert_eq!(final_ids.as_slice(), [old]);
        book.confirm_release(old).unwrap();
        let id = book.reserve(REQ, HEALTHY).unwrap();
        let seq = book.commit(id).unwrap();
        ids[k] = id;
        if i % 8 == 0 {
            water = seq;
        }
        book.update_budget(snap(i as u64 + 3, water)).unwrap();
        digest = mix(digest, book.pending_bytes());
        digest = mix(digest, book.live_count() as u64);
        digest = mix(digest, book.headroom(FrukiClass::Visible).unwrap());
        black_box(&book);
    }
    let elapsed = start.elapsed().as_nanos();
    let mut l = FrukiSpill::default();
    l.observe(spill(1)).unwrap();
    for _ in 0..n {
        let id = l.reserve(64 * KIB, 64 * KIB, 1, HEALTHY).unwrap();
        l.commit(id).unwrap();
    }
    let start = Instant::now();
    for i in 0..rounds {
        l.observe(spill(10 + i as u64)).unwrap();
        digest = mix(digest, l.headroom(10 + i as u64, HEALTHY).unwrap());
        black_box(&l);
    }
    let elapsed2 = start.elapsed().as_nanos();
    println!("{n},{elapsed},{elapsed2},{digest}");
}

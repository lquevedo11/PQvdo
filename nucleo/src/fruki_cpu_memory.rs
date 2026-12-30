//! Owned, aligned CPU byte blocks for callers of the native Fruki host.
//! Independent of graphics resources, virtual-address reservations and any
//! guest ABI. A logical budget is not an OS commitment or VRAM measurement.

use std::alloc::{Layout, alloc_zeroed, dealloc};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn next_id() -> Result<u64, CpuMemoryError> {
    let mut id = NEXT_ID.load(Relaxed);
    loop {
        let next = id.checked_add(1).ok_or(CpuMemoryError::IdExhausted)?;
        match NEXT_ID.compare_exchange_weak(id, next, Relaxed, Relaxed) {
            Ok(_) => return Ok(id),
            Err(actual) => id = actual,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuAllocation {
    address: usize,
    generation: u64,
}

impl CpuAllocation {
    /// Informational address; it remains valid only while this allocation
    /// lives. Safe byte access is by the arena, not by dereferencing this value.
    pub fn address(self) -> usize { self.address }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuRange {
    pub allocation: CpuAllocation,
    pub offset: usize,
    pub length: usize,
    pub allocation_length: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CpuMemoryError {
    InvalidLayout,
    BudgetExceeded,
    AllocationFailed,
    IdExhausted,
    InvalidAllocation,
    InvalidRange,
}

struct Block {
    token: CpuAllocation,
    ptr: NonNull<u8>,
    layout: Layout,
    #[cfg(test)]
    released: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl Drop for Block {
    fn drop(&mut self) {
        // SAFETY: the arena owns this exact allocator pointer/Layout pair;
        // every removal consumes the Block and cannot happen twice.
        unsafe { dealloc(self.ptr.as_ptr(), self.layout) };
        #[cfg(test)]
        self.released.fetch_add(1, Relaxed);
    }
}

/// A single owner of ordinary, non-executable, zero-initialized CPU storage.
/// All mutating operations require an exclusive borrow. The budget limits
/// requested live bytes, not allocator overhead or OS working set. Dropping
/// the owner frees every remaining block. Never pass these tokens to another
/// allocator; an address reused by the system has a different generation.
pub struct FrukiCpuMemory {
    max_live_bytes: usize,
    live_bytes: usize,
    // Sorted by address. A single allocation reserves metadata before actual
    // storage; binary search handles exact-base tokens and containing ranges.
    blocks: Vec<Block>,
    #[cfg(test)]
    released: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl FrukiCpuMemory {
    pub fn new(max_live_bytes: usize) -> Self {
        Self {
            max_live_bytes, live_bytes: 0, blocks: Vec::new(),
            #[cfg(test)]
            released: Default::default(),
        }
    }

    pub fn live_bytes(&self) -> usize { self.live_bytes }
    pub fn live_blocks(&self) -> usize { self.blocks.len() }
    pub fn max_live_bytes(&self) -> usize { self.max_live_bytes }

    pub fn allocate(&mut self, size: usize, alignment: usize) -> Result<CpuAllocation, CpuMemoryError> {
        // SAFETY: allocate_with calls this for a checked, nonzero Layout.
        unsafe { self.allocate_with(size, alignment, |layout| NonNull::new(alloc_zeroed(layout))) }
    }

    // Private for fault injection. A successful callback must return an owned
    // global-allocator block conforming to the exact zeroed Layout.
    unsafe fn allocate_with(
        &mut self, size: usize, alignment: usize, allocate: impl FnOnce(Layout) -> Option<NonNull<u8>>,
    ) -> Result<CpuAllocation, CpuMemoryError> {
        // Rust's allocator requires a non-zero Layout size. Layout also
        // validates power-of-two alignment and isize::MAX rounded size.
        if size == 0 { return Err(CpuMemoryError::InvalidLayout); }
        let layout = Layout::from_size_align(size, alignment).map_err(|_| CpuMemoryError::InvalidLayout)?;
        let next = self.live_bytes.checked_add(size)
            .filter(|&n| n <= self.max_live_bytes).ok_or(CpuMemoryError::BudgetExceeded)?;
        // No metadata allocation after the storage is obtained.
        self.blocks.try_reserve(1).map_err(|_| CpuMemoryError::AllocationFailed)?;
        let generation = next_id()?;
        let ptr = allocate(layout).ok_or(CpuMemoryError::AllocationFailed)?;
        let token = CpuAllocation { address: ptr.as_ptr() as usize, generation };
        let index = self.blocks.partition_point(|b| b.token.address < token.address);
        self.blocks.insert(index, Block {
            token, ptr, layout,
            #[cfg(test)]
            released: self.released.clone(),
        });
        self.live_bytes = next;
        Ok(token)
    }

    fn index(&self, token: CpuAllocation) -> Result<usize, CpuMemoryError> {
        self.blocks.binary_search_by_key(&token.address, |b| b.token.address)
            .ok().filter(|&i| self.blocks[i].token == token).ok_or(CpuMemoryError::InvalidAllocation)
    }

    pub fn release(&mut self, token: CpuAllocation) -> Result<(), CpuMemoryError> {
        let index = self.index(token)?;
        let block = self.blocks.remove(index);
        self.live_bytes -= block.layout.size();
        drop(block);
        Ok(())
    }

    pub fn bytes(&self, token: CpuAllocation) -> Result<&[u8], CpuMemoryError> {
        let b = &self.blocks[self.index(token)?];
        // SAFETY: initialized bytes owned for the lifetime of this borrow.
        // The arena cannot release or mutably access them during the borrow.
        Ok(unsafe { std::slice::from_raw_parts(b.ptr.as_ptr(), b.layout.size()) })
    }

    pub fn bytes_mut(&mut self, token: CpuAllocation) -> Result<&mut [u8], CpuMemoryError> {
        let index = self.index(token)?;
        let b = &mut self.blocks[index];
        // SAFETY: same ownership, exclusive borrow.
        Ok(unsafe { std::slice::from_raw_parts_mut(b.ptr.as_ptr(), b.layout.size()) })
    }

    /// Inspect a non-empty range entirely inside one live allocation.
    /// This never reads the supplied address; it is arithmetic against owned
    /// ranges. Zero-length, one-past-end and overflow ranges are rejected.
    pub fn range(&self, address: usize, length: usize) -> Result<CpuRange, CpuMemoryError> {
        if length == 0 || address.checked_add(length).is_none() {
            return Err(CpuMemoryError::InvalidRange);
        }
        let index = self.blocks.partition_point(|b| b.token.address <= address)
            .checked_sub(1).ok_or(CpuMemoryError::InvalidRange)?;
        let b = &self.blocks[index];
        let offset = address - b.token.address;
        offset.checked_add(length).filter(|&end| end <= b.layout.size()).ok_or(CpuMemoryError::InvalidRange)?;
        Ok(CpuRange { allocation: b.token, offset, length, allocation_length: b.layout.size() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligned_zeroed_owned_ranges_do_not_overlap() {
        let mut cpu = FrukiCpuMemory::new(1024 * 1024);
        let mut tokens = Vec::new();
        for alignment in [1, 2, 8, 64, 4096, 65536] {
            let a = cpu.allocate(1027, alignment).unwrap();
            assert_eq!(a.address() % alignment, 0);
            assert_eq!(cpu.bytes(a).unwrap(), &[0; 1027]);
            cpu.bytes_mut(a).unwrap().fill(alignment.trailing_zeros() as u8 + 1);
            assert_eq!(cpu.range(a.address() + 13, 1014).unwrap(),
                CpuRange { allocation: a, offset: 13, length: 1014, allocation_length: 1027 });
            assert_eq!(cpu.range(a.address(), 1028), Err(CpuMemoryError::InvalidRange));
            assert_eq!(cpu.range(a.address() + 1027, 0), Err(CpuMemoryError::InvalidRange));
            for other in &tokens {
                let other: &CpuAllocation = other;
                assert!(a.address() + 1027 <= other.address() || other.address() + 1027 <= a.address());
            }
            tokens.push(a);
        }
        assert_eq!(cpu.live_blocks(), 6);
        assert_eq!(cpu.live_bytes(), 6162);
        for (a, alignment) in tokens.into_iter().zip([1usize,2,8,64,4096,65536]) {
            assert!(cpu.bytes(a).unwrap().iter().all(|&v| v == alignment.trailing_zeros() as u8 + 1));
            cpu.release(a).unwrap();
            assert_eq!(cpu.bytes(a), Err(CpuMemoryError::InvalidAllocation));
        }
        assert_eq!(cpu.live_bytes(), 0);
        assert_eq!(cpu.live_blocks(), 0);
    }

    #[test]
    fn rejects_invalid_layout_budget_ranges_and_stale_owners() {
        let mut a = FrukiCpuMemory::new(64);
        let mut b = FrukiCpuMemory::new(64);
        for (size, alignment) in [(0,8), (1,0), (1,3), (usize::MAX,16), (isize::MAX as usize,2)] {
            assert_eq!(a.allocate(size, alignment), Err(CpuMemoryError::InvalidLayout));
        }
        assert_eq!(a.allocate(65, 8), Err(CpuMemoryError::BudgetExceeded));
        let t = a.allocate(64, 64).unwrap();
        let u = b.allocate(32, 16).unwrap();
        assert_eq!(a.allocate(1,1), Err(CpuMemoryError::BudgetExceeded));
        assert_eq!(a.release(u), Err(CpuMemoryError::InvalidAllocation));
        assert_eq!(b.release(t), Err(CpuMemoryError::InvalidAllocation));
        // Same base as an owned block, wrong generation: never a valid free.
        let stale = CpuAllocation { address: t.address, generation: u.generation };
        assert_eq!(a.release(stale), Err(CpuMemoryError::InvalidAllocation));
        for (address, len) in [(0,1), (t.address(),0), (t.address(),65), (t.address()+63,2), (usize::MAX,2)] {
            assert_eq!(a.range(address, len), Err(CpuMemoryError::InvalidRange));
        }
        assert_eq!(a.live_bytes(), 64);
        a.release(t).unwrap();
        assert_eq!(a.release(t), Err(CpuMemoryError::InvalidAllocation));
        let k = a.allocate(64, 64).unwrap();
        assert_ne!(k, t);
        assert_eq!(a.release(t), Err(CpuMemoryError::InvalidAllocation));
        assert_eq!(a.bytes(k).unwrap(), &[0;64]);
        assert_eq!(a.live_bytes(), 64);
    }

    #[test]
    fn allocator_failure_has_no_live_storage_or_credit() {
        let mut cpu = FrukiCpuMemory::new(128);
        let a = cpu.allocate(64, 8).unwrap();
        cpu.bytes_mut(a).unwrap().fill(19);
        // SAFETY: the injected allocator fails without returning a pointer.
        let r = unsafe { cpu.allocate_with(32, 64, |layout| {
            assert_eq!((layout.size(), layout.align()), (32,64));
            None
        }) };
        assert_eq!(r, Err(CpuMemoryError::AllocationFailed));
        assert_eq!(cpu.live_blocks(), 1);
        assert_eq!(cpu.live_bytes(), 64);
        assert_eq!(cpu.bytes(a).unwrap(), &[19;64]);
        assert_eq!(cpu.released.load(Relaxed), 0);
        let b = cpu.allocate(64, 64).unwrap();
        assert_eq!(cpu.bytes(b).unwrap(), &[0;64]);
        assert_eq!(cpu.live_bytes(), 128);
    }

    #[test]
    fn release_and_owner_drop_release_each_storage_once() {
        let mut cpu = FrukiCpuMemory::new(4096);
        let released = cpu.released.clone();
        let a = cpu.allocate(64, 16).unwrap();
        cpu.allocate(128, 4096).unwrap();
        cpu.allocate(256, 64).unwrap();
        cpu.release(a).unwrap();
        assert_eq!(released.load(Relaxed), 1);
        assert_eq!(cpu.release(a), Err(CpuMemoryError::InvalidAllocation));
        assert_eq!(released.load(Relaxed), 1);
        drop(cpu);
        assert_eq!(released.load(Relaxed), 3);
    }
}

use super::{TITLE, call, read, same};
use crate::engine::fast_sim::Plan;
use fruki_game::hooks::InstanceList;
use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
use std::cell::RefCell;
use std::sync::OnceLock;

static LIST: OnceLock<InstanceList> = OnceLock::new();
const NEW_END: usize = 0x76b_8fa8;
const STARTS: usize = 0x957_f178;
const LAST: usize = 0x957_f180;
const KINDS: usize = 28;
const AHEAD: usize = 24;

#[derive(Clone, Copy)]
#[repr(C)]
pub(super) struct Seen {
    entity: *const u8,
    pub(super) distance: f32,
    flags: u32,
    fade: u64,
    views: u64,
}

const _: () = assert!(size_of::<Seen>() == 32);

impl Seen {
    pub(super) fn entity(&self) -> Option<*const u8> {
        (self.flags & 1 != 0 && !self.entity.is_null()).then_some(self.entity)
    }

    pub(super) fn shown(&self, views: u64) -> bool {
        self.fade >> 8 & views != 0
    }

    pub(super) fn asked(&self) -> bool {
        self.views >> 48 & 1 != 0
    }

    unsafe fn kind(&self) -> usize {
        let sorted = |entity: &*const u8| unsafe {
            !read::<*const u8>(*entity, 0x28).is_null() && read::<u8>(*entity, 0x95) & 1 != 0
        };
        match self.entity().filter(sorted) {
            Some(_) => usize::from((self.flags >> 18) as u8),
            None => KINDS,
        }
    }
}

type Sort = unsafe extern "win64" fn();

static SORT: OnceLock<Sort> = OnceLock::new();

thread_local! {
    static PLACES: RefCell<Vec<u16>> = const { RefCell::new(Vec::new()) };
}

fn length(list: &InstanceList, first: usize, end: usize) -> Option<usize> {
    let bytes = end.checked_sub(first)?;
    let count = bytes / size_of::<Seen>();
    (bytes.is_multiple_of(size_of::<Seen>()) && (2..=list.most_records()).contains(&count))
        .then_some(count)
}

// The scan finishes before the sort. Native guards both producers (instance_list)
// and keeps the original fixed array, even if a different end pointer is supplied.
unsafe fn listed<'a>(base: usize) -> Option<&'a mut [Seen]> {
    let list = LIST.get()?;
    unsafe {
        let mut end = ((base + NEW_END) as *const usize).read();
        if end == 0 {
            end = ((base + list.next) as *const usize).read();
        }
        let first = base + list.records;
        let count = length(list, first, end)?;
        Some(std::slice::from_raw_parts_mut(first as *mut Seen, count))
    }
}

fn settle(seen: &mut [Seen], places: &mut [u16]) {
    for i in 0..seen.len() {
        let mut to = usize::from(std::mem::replace(&mut places[i], i as u16));
        if to == i {
            continue;
        }
        let mut held = seen[i];
        while to != i {
            std::mem::swap(&mut held, &mut seen[to]);
            to = usize::from(std::mem::replace(&mut places[to], to as u16));
        }
        seen[i] = held;
    }
}

unsafe fn arrange(base: usize, places: &mut Vec<u16>) -> bool {
    let global = |at: usize| (base + at) as *mut usize;
    unsafe {
        let Some(seen) = listed(base) else {
            return false;
        };
        places.clear();
        let mut sizes = [0u32; KINDS + 1];
        for (i, at) in seen.iter().enumerate() {
            if let Some(entity) = seen.get(i + AHEAD).and_then(Seen::entity) {
                _mm_prefetch::<_MM_HINT_T0>(entity.wrapping_add(0x28).cast());
                _mm_prefetch::<_MM_HINT_T0>(entity.wrapping_add(0x95).cast());
            }
            let kind = at.kind();
            let Some(size) = sizes.get_mut(kind) else {
                return false;
            };
            *size += 1;
            places.push(kind as u16);
        }
        let mut starts = [0u32; KINDS + 1];
        let mut next = 0;
        for (start, size) in starts.iter_mut().zip(sizes) {
            *start = next;
            next += size;
        }
        let mut next = starts;
        for place in &mut *places {
            let next = &mut next[usize::from(*place)];
            *place = *next as u16;
            *next += 1;
        }
        let kept = starts[KINDS] as usize;
        let table = global(STARTS).read() as *mut u32;
        // Fall back before reordering anything if the title has no index yet.
        if kept != 0 && (table.is_null() || !table.is_aligned()) {
            return false;
        }
        settle(seen, places);
        global(LIST.get().unwrap().next).write(seen.as_ptr().add(kept).addr());
        if kept != 0 {
            let lowest = sizes.iter().position(|size| *size != 0).unwrap_or(0);
            for (kind, start) in starts.iter().enumerate().take(KINDS).skip(lowest + 1) {
                table.add(kind).write(*start);
            }
            let last = table.add(KINDS - 1).read() as usize;
            global(LAST).write(seen.as_ptr().add(last).addr());
        }
        true
    }
}

unsafe extern "win64" fn sort() {
    let title = TITLE.get().unwrap();
    unsafe {
        if !PLACES.with_borrow_mut(|places| arrange(title.base, places)) {
            SORT.get().unwrap()();
        }
    }
}

pub(super) unsafe fn prepare(base: usize, plan: &mut Plan) -> Result<(), String> {
    const TARGET: usize = 0x547_be70;
    let same = |start, end, expected| unsafe { same(base, start, end, expected) };
    let known = same(
        TARGET,
        0x547_c10a,
        "5df9fdf55e6aa02e506b5e1f7fa8201b06f56ecacda8435a9da51cbcdb1f8772",
    ) && same(
        0x547_c110,
        0x547_cb65,
        "52ae5aa949b969c8007b7c516274b335050d937db4d8d2244ed5493179fc942e",
    ) && same(
        0xb5_f960,
        0xb5_f985,
        "b13151034884843b848c96c5b876130ae852b3e02cbd08cd9ed0dd03526e713b",
    );
    if !known {
        return Err("seen entities: code differs".into());
    }
    let list = crate::engine::places()?
        .instance_list
        .ok_or("missing instance list")?;
    if list.most_records() > 1 << 16 || list.next != 0x957_f170 || list.records != 0x940_bff0 {
        return Err("unexpected instance list layout".into());
    }
    LIST.set(list).map_err(|_| "instance list already set")?;
    let title = unsafe { std::mem::transmute::<usize, Sort>(base + TARGET) };
    if SORT.set(title).is_err() {
        return Err("fast simulation already prepared".into());
    }
    let with = sort as *const () as usize;
    plan.calls
        .push(call(base, "seen_entities", 0xb5_f964, TARGET, with));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorting_respects_the_native_list_guard() {
        let list = crate::engine::places().unwrap().instance_list.unwrap();
        let start = list.records;
        assert_eq!(length(&list, start, list.next), Some(47_500));
        assert_eq!(length(&list, start, start + 64), Some(2));
        for end in [start - 32, start, start + 32, start + 65, list.next + 32] {
            assert_eq!(length(&list, start, end), None);
        }
    }
}

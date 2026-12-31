//! Whether the card reads what the processor wrote, where Direct3D 12 is somebody else's (Wine).
//!
//! Much of what a frame needs the processor writes into memory the card reads where it lies: the frames' data, and the title's own memory
//! ([`super::space`]). Windows refuses what it cannot share. Under Wine a call can succeed and the card have other memory all the same: what it
//! draws then is made of whatever lies there, and in the end it reads an address nobody has. (A player's card did the first work of a scene for
//! 689213 x 689213 groups, a number the engine had written as 16 x 1.) Nothing else in the log says so.
//!
//! So a few times in a run the card copies some bytes of each kind of memory, and they are compared with what the processor sees there. What
//! the processor changed in the meantime does not count.
//!
//! And once, as the first frame is over ([`trial`]): memory of each kind that nobody else has, seen through a window's tiles and as a buffer of its
//! own. All of the engine's addresses lead through windows, which under Wine are another way through the driver than buffers are. A game that ends in
//! its first seconds has said that much by then, and every page of a tile is looked at, for a driver can have the first right and the others not.
use std::sync::{Mutex, PoisonError};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::cvv;
use super::space::{GRANULE, STEP, Space, buffer_desc};
use crate::d3d::err;

type Word = [u64; 2];
const EACH: u64 = size_of::<Word>() as u64;
/// Frames from the start on until the first look, and from one to the next; and how many there are.
const FIRST: u32 = 20;
const NEXT: u32 = 240;
const LOOKS: u32 = 24;

/// A stretch of 64 KiB that both see.
pub(super) struct Both {
    pub(super) what: &'static str,
    /// Where the card has it, and where the processor.
    pub(super) resource: ID3D12Resource,
    pub(super) at: u64,
    pub(super) cpu: usize,
    /// What keeps the processor's view of it there.
    pub(super) _holds: Option<ID3D12Resource>,
}

impl Both {
    fn word(&self, offset: usize) -> Word {
        // SAFETY: memory of 64 KiB that somebody keeps; others may write it meanwhile, a word at a time.
        unsafe { ((self.cpu + offset) as *const Word).read_volatile() }
    }

    /// Some place in it with something in it, for nought is what the card reads where there is nothing, too. The page looked at first is the caller's
    /// choice: not always the same one of the 16.
    fn written(&self, first: usize) -> Option<(usize, Word)> {
        (0..16).map(|n| (first + n) % 16 * (4096 + 272)).map(|at| (at, self.word(at))).find(|(_, word)| *word != [0; 2])
    }
}

/// The card is asked.
struct Look {
    places: Vec<(Both, usize, Word)>,
    back: ID3D12Resource,
    fence: ID3D12Fence,
    /// (Kept until it is through.)
    _gear: (ID3D12CommandQueue, ID3D12CommandAllocator, ID3D12GraphicsCommandList),
}
// SAFETY: objects of Direct3D's, which any thread may use, and addresses that are only read.
unsafe impl Send for Look {}

impl Look {
    fn new(space: &Space, all: Vec<Both>) -> Result<Look, String> {
        let device = space.device();
        let places: Vec<_> = all.into_iter().enumerate().filter_map(|(n, b)| b.written(n * 7).map(|(at, word)| (b, at, word))).collect();
        let desc = buffer_desc((places.len() as u64 * EACH).max(EACH), D3D12_RESOURCE_FLAG_NONE);
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        let mut back: Option<ID3D12Resource> = None;
        // SAFETY: plain creations, and copies inside buffers that live until the card is through ([`Look`]).
        unsafe {
            device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut back).map_err(err("a buffer to read back"))?;
            let back = back.ok_or("no buffer to read back")?;
            let kind = D3D12_COMMAND_LIST_TYPE_COPY;
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: kind, ..Default::default() }).map_err(err("a queue"))?;
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind).map_err(err("an allocator"))?;
            let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, kind, &allocator, None).map_err(err("a list"))?;
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).map_err(err("a fence"))?;
            for (n, (both, at, _)) in places.iter().enumerate() {
                list.CopyBufferRegion(&back, n as u64 * EACH, &both.resource, both.at + *at as u64, EACH);
            }
            list.Close().map_err(err("a list"))?;
            // (What was put behind an address a moment ago is there for the card once its queue says so.)
            space.mapper().before(&queue)?;
            queue.ExecuteCommandLists(&[Some(list.cast().map_err(err("a list"))?)]);
            queue.Signal(&fence, 1).map_err(err("a signal"))?;
            Ok(Look { places, back, fence, _gear: (queue, allocator, list) })
        }
    }

    /// What it found, once the card is through: a line, and how many places the card has otherwise. (Nothing to say of a device that is gone.)
    fn found(&self) -> Option<Result<(String, usize), String>> {
        // SAFETY: a plain query.
        match unsafe { self.fence.GetCompletedValue() } {
            0 => return None,
            1 => {}
            _ => return Some(Err("the device is gone".into())),
        }
        let mut at = std::ptr::null_mut();
        // SAFETY: a buffer of our own, which the card is through with.
        if let Err(e) = unsafe { self.back.Map(0, None, Some(&mut at)) } {
            return Some(Err(e.to_string()));
        }
        // By kind: places that stayed as they were, those the card has alike, and those it has nothing in.
        let mut kinds: Vec<(&str, [usize; 3])> = Vec::new();
        for (n, (both, offset, word)) in self.places.iter().enumerate() {
            if both.word(*offset) != *word {
                continue;
            }
            // SAFETY: inside the buffer.
            let card = unsafe { at.cast::<Word>().add(n).read_unaligned() };
            let k = kinds.iter().position(|(what, _)| *what == both.what).unwrap_or_else(|| {
                kinds.push((both.what, [0; 3]));
                kinds.len() - 1
            });
            let [still, alike, nought] = &mut kinds[k].1;
            *still += 1;
            *alike += usize::from(card == *word);
            *nought += usize::from(card == [0; 2]);
        }
        // SAFETY: mapped above.
        unsafe { self.back.Unmap(0, None) };
        let says = |(what, [still, alike, nought]): &(&str, [usize; 3])| match nought {
            0 => format!("{what}: {alike} of {still}"),
            n => format!("{what}: {alike} of {still} ({n} read as nothing)"),
        };
        let other = kinds.iter().map(|(_, [still, alike, _])| still - alike).sum();
        Some(Ok((kinds.iter().map(says).collect::<Vec<_>>().join("; "), other)))
    }
}

/// What the card read of memory that the processor wrote just before: how many pages were looked at, how many were right through the window and in
/// the buffer of its own, and how many were wrong through the window of each of a tile's 16 pages. Then what stood in the buffer of its own where that
/// was wrong, and how many were wrong in both.
#[derive(Debug, PartialEq, Default)]
struct Tried {
    pages: usize,
    window: usize,
    whole: usize,
    wrong: [usize; 16],
    nothing: usize,
    elsewhere: usize,
    both: usize,
    /// The first few wrong pages.
    first: Vec<u64>,
}

/// What stands in a page of the trial's, and where.
fn mark(page: u64) -> (u64, Word) {
    (page * PAGE + page % 16 * 272, [page ^ 0x5555_aaaa_0000, !page])
}

const PAGE: u64 = 4096;
/// How much of each kind is tried.
const BYTES: u64 = 64 << 20;

impl Tried {
    fn of(pages: &[u64], window: &[Word], whole: &[Word]) -> Tried {
        let mut all = Tried { pages: pages.len(), ..Default::default() };
        for ((&page, through), own) in pages.iter().zip(window).zip(whole) {
            let word = mark(page).1;
            all.window += usize::from(*through == word);
            all.whole += usize::from(*own == word);
            all.wrong[page as usize % 16] += usize::from(*through != word);
            if *own != word {
                all.nothing += usize::from(*own == [0; 2]);
                // (Another page's mark: the card has that page's memory here.)
                all.elsewhere += usize::from(!own[1] < 1 << 32 && mark(!own[1]).1 == *own);
                all.both += usize::from(through == own);
                if all.first.len() < 8 {
                    all.first.push(page);
                }
            }
        }
        all
    }

    fn says(&self, what: &str) -> String {
        let Tried { pages, window, whole, wrong, nothing, elsewhere, both, first } = self;
        let which = if window == pages { String::new() } else { format!(" (wrong by the page of a tile: {wrong:?})") };
        let own = if whole == pages {
            String::new()
        } else {
            format!(" (of those wrong {nothing} read as nothing, {elsewhere} as another page, {both} alike through the window; the first: {first:?})")
        };
        format!("{what}: of {pages} pages {window} through a window{which}, {whole} in a buffer of its own{own}")
    }
}

/// Whether the card reads ordinary memory otherwise than the processor wrote it. (An NVIDIA card under Wine had 19 of 4096 pages as they were before,
/// others at every start. Dispatches took their sizes from such memory, and it hung.) Only asked under Wine.
///
/// An NVIDIA card is not even asked there: one had 188, 2304, 17, 0, 124 and 76 pages wrong in six starts, so that none in a try says nothing.
pub(super) fn ordinary_is_wrong(device: &ID3D12Device) -> bool {
    if !crate::panels::on_wine() {
        return false;
    }
    if never_sure(super::figures::card_ids().map(|(maker, ..)| maker)) {
        tracing::info!("PC renderer: the frames' data does not go to ordinary memory: under Wine an NVIDIA card does not always read that right");
        return true;
    }
    match tried(device, cvv::ORDINARY, BYTES) {
        Ok((first, _)) if first.whole < first.pages => {
            tracing::warn!("PC renderer: the frames' data does not go to ordinary memory, for the card reads that wrong: {}", first.says("ordinary memory"));
            true
        }
        Ok(_) => false,
        Err(why) => {
            tracing::warn!("PC renderer: whether the card reads ordinary memory right is not known: {why}");
            false
        }
    }
}

/// Whether one try that went well says nothing about a card of this maker's under Wine.
fn never_sure(maker: Option<u32>) -> bool {
    maker == Some(super::driver_profile::NVIDIA)
}

/// Makes `bytes` of one kind of memory, writes there, and lets the card copy it from both.
fn tried(device: &ID3D12Device, properties: D3D12_HEAP_PROPERTIES, bytes: u64) -> Result<(Tried, Option<Tried>), String> {
    /// Where in the window it lies, in tiles.
    const TO: u64 = 0x2aa1;
    /// One of so many tiles is looked at, with all its pages.
    const ONE_OF: u64 = 4;
    const LATER: std::time::Duration = std::time::Duration::from_millis(500);
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: bytes,
        Properties: properties,
        Alignment: D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT as u64,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    let pages: Vec<u64> = (0..bytes / PAGE).filter(|p| p / (GRANULE / PAGE) % ONE_OF == 0).collect();
    let (mut whole, mut window, mut back) = (None::<ID3D12Resource>, None::<ID3D12Resource>, None::<ID3D12Resource>);
    let flags = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
    let common = D3D12_RESOURCE_STATE_COMMON;
    let reads = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
    // SAFETY: plain creations; writes and copies inside what was made here, which lives until the card is through with it. (If it never is, the
    // device is gone or this returns with everything leaked.)
    unsafe {
        let heap = cvv::heap(device, &desc)?;
        device.CreatePlacedResource(&heap, 0, &buffer_desc(bytes, flags), common, None, &mut whole).map_err(err("a buffer of its own"))?;
        device.CreateReservedResource(&buffer_desc(2 * STEP, flags), common, None, &mut window).map_err(err("a window"))?;
        let room = buffer_desc(2 * pages.len() as u64 * EACH, D3D12_RESOURCE_FLAG_NONE);
        device.CreateCommittedResource(&reads, D3D12_HEAP_FLAG_NONE, &room, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut back).map_err(err("a buffer to read back"))?;
        let (whole, window, back) = (whole.ok_or("no buffer")?, window.ok_or("no window")?, back.ok_or("no buffer to read back")?);
        let mut cpu = std::ptr::null_mut();
        whole.Map(0, None, Some(&mut cpu)).map_err(err("a mapping"))?;
        for &page in &pages {
            let (at, word) = mark(page);
            cpu.byte_add(at as usize).cast::<Word>().write_volatile(word);
        }
        let kind = D3D12_COMMAND_LIST_TYPE_COPY;
        let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: kind, ..Default::default() }).map_err(err("a queue"))?;
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind).map_err(err("an allocator"))?;
        let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, kind, &allocator, None).map_err(err("a list"))?;
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).map_err(err("a fence"))?;
        let to = D3D12_TILED_RESOURCE_COORDINATE { X: TO as u32, ..Default::default() };
        let tiles = (bytes / GRANULE) as u32;
        let size = D3D12_TILE_REGION_SIZE { NumTiles: tiles, ..Default::default() };
        queue.UpdateTileMappings(&window, 1, Some(&to), Some(&size), &heap, 1, None, Some(&0), Some(&tiles), D3D12_TILE_MAPPING_FLAG_NONE);
        for (n, &page) in pages.iter().enumerate() {
            let (n, at) = (n as u64, mark(page).0);
            list.CopyBufferRegion(&back, n * EACH, &window, TO * GRANULE + at, EACH);
            list.CopyBufferRegion(&back, (pages.len() as u64 + n) * EACH, &whole, at, EACH);
        }
        list.Close().map_err(err("a list"))?;
        let list: ID3D12CommandList = list.cast().map_err(err("a list"))?;
        let mut found = Vec::new();
        // Once more a little later, if something was wrong: whether it only came late.
        for turn in 1..=2 {
            queue.ExecuteCommandLists(&[Some(list.clone())]);
            queue.Signal(&fence, turn).map_err(err("a signal"))?;
            let since = std::time::Instant::now();
            while fence.GetCompletedValue() < turn {
                if since.elapsed().as_secs() > 20 {
                    std::mem::forget((heap, whole, window, back, queue, allocator, list, fence));
                    return Err("the card did not get to it in 20 seconds".into());
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            if fence.GetCompletedValue() != turn {
                return Err("the device is gone".into());
            }
            let mut at = std::ptr::null_mut();
            back.Map(0, None, Some(&mut at)).map_err(err("what was read back"))?;
            let (through, own) = std::slice::from_raw_parts(at.cast::<Word>(), 2 * pages.len()).split_at(pages.len());
            let all = Tried::of(&pages, through, own);
            back.Unmap(0, None);
            let right = all.window == all.pages && all.whole == all.pages;
            found.push(all);
            if right {
                break;
            }
            std::thread::sleep(LATER);
        }
        let mut found = found.into_iter();
        Ok((found.next().ok_or("nothing was read")?, found.next()))
    }
}

/// Each kind of memory is tried by itself, and the log says what came of it.
fn trial(device: &ID3D12Device, kinds: &[(&str, D3D12_HEAP_PROPERTIES)]) {
    for (what, properties) in kinds {
        match tried(device, *properties, BYTES) {
            Ok((t, None)) => tracing::info!("PC renderer: at the start the card reads what was written: {}", t.says(what)),
            Ok((t, Some(later))) => {
                tracing::warn!("PC renderer: at the start the card does NOT read what was written: {}", t.says(what));
                tracing::warn!("PC renderer: the same half a second later: {}", later.says(what));
            }
            Err(why) => tracing::info!("PC renderer: {what} could not be tried at the start: {why}"),
        }
    }
}

/// How far the checks of this run are.
struct Checks {
    wait: u32,
    looks: u32,
    going: Option<Look>,
}

/// A frame is over.
pub(super) fn frame(space: &Space) {
    static ALL: Mutex<Checks> = Mutex::new(Checks { wait: FIRST, looks: 0, going: None });
    if !crate::panels::on_wine() {
        return;
    }
    static TRIAL: std::sync::Once = std::sync::Once::new();
    TRIAL.call_once(|| {
        let (device, kinds) = (space.device().clone(), space.kinds());
        let _ = std::thread::Builder::new().name("memory trial".into()).spawn(move || trial(&device, &kinds));
    });
    let mut all = ALL.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(found) = all.going.as_ref().and_then(Look::found) {
        all.going = None;
        match found {
            Ok((says, 0)) if all.looks == 1 => tracing::info!("PC renderer: the card reads what the processor wrote: {says}"),
            Ok((_, 0)) => {}
            Ok((says, n)) => tracing::warn!("PC renderer: the card does not read what the processor wrote in {n} places: {says}"),
            Err(why) => tracing::info!("PC renderer: whether the card reads what the processor wrote is not known: {why}"),
        }
    }
    if all.going.is_some() || all.looks == LOOKS {
        return;
    }
    all.wait -= 1;
    if all.wait == 0 {
        (all.wait, all.looks) = (NEXT, all.looks + 1);
        match Look::new(space, space.both()) {
            Ok(look) => all.going = Some(look),
            Err(why) => {
                tracing::info!("PC renderer: whether the card reads what the processor wrote is not looked at: {why}");
                all.looks = LOOKS;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::testgpu::Gpu;
    use super::*;

    fn answer(look: &Look) -> (String, usize) {
        loop {
            match look.found() {
                Some(found) => return found.unwrap(),
                None => std::thread::yield_now(),
            }
        }
    }

    #[test]
    fn a_try_that_went_well_is_not_enough_for_an_nvidia_card() {
        assert!(never_sure(Some(0x10de)));
        assert!(!never_sure(Some(0x1002)) && !never_sure(Some(0x8086)) && !never_sure(None));
    }

    #[test]
    fn a_window_and_a_buffer_show_the_same_memory_at_the_start() {
        let Some(gpu) = Gpu::get() else { return };
        let space = Space::new(&gpu.device).expect("the space");
        let kinds = space.kinds();
        assert_eq!(kinds.last().map(|k| k.0), Some("ordinary memory"));
        for (what, properties) in kinds {
            let (t, later) = tried(&gpu.device, properties, 8 << 20).expect(what);
            assert_eq!(later, None, "{what}: right at once, so not looked at again");
            println!("{}", t.says(what));
            assert_eq!(t, Tried { pages: 512, window: 512, whole: 512, ..Default::default() }, "{what}");
        }
    }

    #[test]
    fn a_tile_with_its_first_page_right_alone_is_told_of() {
        let pages: Vec<u64> = (0..32).collect();
        let right: Vec<Word> = pages.iter().map(|&p| mark(p).1).collect();
        let first: Vec<Word> = pages.iter().map(|&p| if p % 16 == 0 { mark(p).1 } else { [7; 2] }).collect();
        let t = Tried::of(&pages, &first, &right);
        assert_eq!((t.window, t.whole, t.wrong[0], t.wrong[1], t.wrong[15]), (2, 32, 0, 2, 2));
        assert!(t.says("it").starts_with("it: of 32 pages 2 through a window (wrong by the page of a tile: [0, 2, 2,"), "{}", t.says("it"));
        assert_eq!(Tried::of(&pages, &right, &right).says("it"), "it: of 32 pages 32 through a window, 32 in a buffer of its own");
        // What stands there instead: nothing, another page's mark, something else.
        let mut own = right.clone();
        (own[2], own[5], own[9]) = ([0; 2], right[6], [7; 2]);
        let t = Tried::of(&pages, &own, &own);
        assert_eq!((t.window, t.whole, t.nothing, t.elsewhere, t.both, &t.first[..]), (29, 29, 1, 1, 3, &[pages[2], pages[5], pages[9]][..]));
        assert!(t.says("it").contains("29 in a buffer of its own (of those wrong 1 read as nothing, 1 as another page, 3 alike through the window"), "{}", t.says("it"));
        // Every mark stays in its page, and in what is looked at later too.
        assert!((0..32).all(|p| mark(p).0 / PAGE == p && (mark(p).0 + EACH - 1) / PAGE == p));
    }

    #[test]
    fn the_card_is_asked_for_each_kind_of_memory() {
        let Some(gpu) = Gpu::get() else { return };
        let space = Space::new(&gpu.device).expect("the space");
        let (frames, len, read) = (3u64 << 34, 300 * GRANULE, 200 * GRANULE);
        let cpu = space.arena(frames, len, GRANULE, read).expect("the arena");
        let fill = |from: u64, to: u64| {
            for at in (from..to).step_by(4096) {
                // SAFETY: inside the block, which is mapped for good.
                unsafe {
                    for more in [0, 8] {
                        ((cpu + (at + 272 * (at % GRANULE / 4096) % 4096) as usize + more) as *mut u64).write_volatile(at ^ 0x55);
                    }
                    space.written_back(cpu + at as usize, 4096);
                }
            }
        };
        fill(0, len);
        let look = Look::new(&space, space.both()).expect("a look");
        let (says, other) = answer(&look);
        println!("{says}");
        assert_eq!(other, 0, "{says}");
        assert!(says.contains("the frames' data: ") && says.contains("its copy on the card: "), "{says}");
        // The card has other memory than the processor thinks: all of it is told of.
        let both = |at: u64, seen: u64| {
            let (resource, at) = space.place(frames + at).map(|(r, at)| (r.clone(), at)).expect("a window");
            Both { what: "other memory", resource, at, cpu: cpu + seen as usize, _holds: None }
        };
        let look = Look::new(&space, vec![both(0, 0), both(3 * GRANULE, 5 * GRANULE), both(7 * GRANULE, 8 * GRANULE)]).expect("a look");
        assert_eq!(answer(&look), ("other memory: 1 of 3".into(), 2));
        // What the processor wrote meanwhile does not count.
        // SAFETY: as above.
        unsafe { (cpu as *mut u64).write_volatile(1) };
        assert_eq!(answer(&look), ("other memory: 0 of 2".into(), 2));
    }
}

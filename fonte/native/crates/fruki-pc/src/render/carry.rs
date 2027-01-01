//! What the processor writes for the card where it cannot write the card's memory in place (`docs/PC_RENDER.md`, "Without Resizable BAR").
//!
//! Then the memory behind the engine's buffers is the card's alone. The bytes go into ordinary memory the card can read, and from there a queue of
//! our own copies them to where they belong. Whoever submits lists lets their queue wait for what was written until then ([`Carrier::before`]), so a
//! list finds what the engine wrote before it was submitted, as where the processor writes in place.
//!
//! Some 70 writes with 10 MiB make up a frame. They are gathered for a moment and copied by a thread that does nothing else ([`Carrier::work`]), or at
//! the latest when lists are submitted. On the cards of [`tried`] that thread does it then too, and the queue waits for a value of the fence that nobody has asked for yet,
//! as with [`super::mapper`] ([`PROMISED`]). (Not for a word of the processor's: who says one still sends what is there himself, [`Carrier::say`].)
//!
//! The frames' data the engine is done with goes along ([`super::mirror`]). That, [`Carrier::settle`] and [`Carrier::end`]: after Mandy (MoonEyes, 15a5bd8a
//! and 04179921; OreoFR, 2748aa75), GPL-3.0-or-later.
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY};
use windows::core::Interface;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, SetWaitableTimer, TIMER_ALL_ACCESS, WaitForSingleObject,
};

use super::mapper::Works;
use super::mirror::Mirror;
use crate::d3d::err;
use crate::engine::order::{above_the_rest, raise};

/// The bytes wait for their copy in pieces of memory of this size.
const CHUNK: u64 = 8 << 20;
/// Who writes so much sends it himself, without waiting for others.
const FULL: u64 = 32 << 20;
/// The most that is on its way at once: who writes more waits for the card.
const MOST: u64 = 256 << 20;
/// So many pieces of memory stay when nothing is in them.
const KEPT: usize = 8;
/// So long others may come with the first.
const GATHER: Duration = Duration::from_micros(300);

/// Whether batches share their pieces of memory where `FRUKI_MOTOR_COPY_ROOM_SHARED` says nothing, on the cards of [`tried`]. (Measured with the others there,
/// not alone.)
const SHARED: bool = true;
/// Whether queues are promised their copies ([`Carrier::promised`]) where `FRUKI_MOTOR_COPIES_PROMISED` says nothing, on the cards of [`tried`]. (Measured
/// with the others there, not alone.)
const PROMISED: bool = true;
/// Whether a copy is noted when its bytes are there, and not before ([`Carrier::room`]), where `FRUKI_MOTOR_COPY_BYTES_FIRST` says nothing: on trial,
/// not measured.
const BYTES_FIRST: bool = false;

/// Whether whoever sends copies goes before the engine's threads while he does ([`Carrier::first`]), where `FRUKI_MOTOR_COPIES_RANK` does not say it,
/// on the cards of [`tried`]. (Measured with the others there, not alone.)
const RANK: bool = true;

/// Whether what is marked goes to the card before anybody hands lists over ([`Carrier::something`]), where `FRUKI_MOTOR_MARKS_AHEAD` does not say it,
/// on the cards of [`tried`]. (Measured with the others there, not alone.)
const AHEAD: bool = true;
/// So often it is looked then how much is marked.
const LOOK: Duration = Duration::from_millis(1);
/// Marks in so many pieces of 4 KiB go. (Fewer wait for more, or for whoever hands lists over: each list of copies takes its time too.)
const MANY: u32 = 256;

/// What a switch says, or `by_itself` where it is not set.
pub(crate) fn switched(name: &str, by_itself: bool) -> bool {
    if std::env::var_os(name).is_some() { fruki_core::switch::on(name) } else { by_itself }
}

/// The fewest processors with which [`tried`] says yes. Whoever sends stands above the engine's threads and looks on until those who still write are done: with
/// fewer he could have the processor one of them needs, while the card waits for both. Up to 8 threads record, too, and those that stay up behind a job
/// (`engine/order.rs`) could hold nearly all of 4 or 8.
const ENOUGH: usize = 12;

/// Whether [`SHARED`], [`PROMISED`], [`RANK`] and [`AHEAD`] count for a card of this maker: only for NVIDIA's under Windows, with [`ENOUGH`] processors. They were
/// measured on one of those (an RTX 3070, 12 threads) and nowhere else. Under Wine NVIDIA's do badly by copies as it is ([`super::crawl`]). Their variables
/// count on any PC.
fn tried(maker: Option<u32>, wine: bool, processors: usize) -> bool {
    maker == Some(super::driver_profile::NVIDIA) && !wine && processors >= ENOUGH
}

/// The same of the card that draws and this PC. (While there is no card: no.)
pub(super) fn measured() -> bool {
    let processors = std::thread::available_parallelism().map_or(1, |n| n.get());
    tried(super::figures::card_ids().map(|(maker, ..)| maker), crate::panels::on_wine(), processors)
}

/// The time others may come in ([`GATHER`]), which somebody can end sooner. (A timer like the one the standard library sleeps with: a wait for a condition
/// variable is a whole millisecond at least, and more copies would be left for when the card waits than without [`PROMISED`].)
struct Moment(HANDLE);

// SAFETY: a handle of a timer, which every thread may use.
unsafe impl Send for Moment {}
// SAFETY: as above.
unsafe impl Sync for Moment {}

impl Moment {
    /// `None`: this Windows has no such timer.
    fn new() -> Option<Moment> {
        // SAFETY: a plain creation.
        let timer = unsafe { CreateWaitableTimerExW(std::ptr::null(), std::ptr::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS) };
        (!timer.is_null()).then(|| Moment(timer))
    }

    /// It is over so long from now on, whatever was said before. `false`: Windows does not take that.
    fn ends_in(&self, time: Duration) -> bool {
        // (In steps of 100 ns. Below nought: from now on, and not a time of day.)
        let due = -((time.as_nanos() / 100) as i64).max(1);
        // SAFETY: our timer, and a number that lives for the call.
        unsafe { SetWaitableTimer(self.0, &due, 0, None, std::ptr::null(), 0) != 0 }
    }

    /// Until it is over. `false`: it was not after 5 ms. (Nobody is to stand here for good: a queue may wait for him.)
    fn wait(&self) -> bool {
        // SAFETY: our timer.
        unsafe { WaitForSingleObject(self.0, 5) == WAIT_OBJECT_0 }
    }
}

impl Drop for Moment {
    fn drop(&mut self) {
        // SAFETY: ours, and nobody has it any more.
        unsafe { CloseHandle(self.0) };
    }
}

struct Chunk {
    buffer: ID3D12Resource,
    cpu: usize,
}

/// One copy: where to, and where its bytes wait.
struct Piece {
    to: ID3D12Resource,
    at: u64,
    chunk: usize,
    from: u64,
    len: u64,
    /// It lies over one before it, which has to be over first.
    behind: bool,
}

/// What goes with the next list.
#[derive(Default)]
struct Batch {
    chunks: Vec<Arc<Chunk>>,
    /// Of the last one.
    used: u64,
    pieces: Vec<Piece>,
    /// Where the pieces go since the last one that lay over another, by title address. None of them lies over another.
    places: BTreeMap<u64, u64>,
    bytes: u64,
    /// Who still puts his bytes into a chunk. (Each batch has its own count: [`Room`] knows it again by that.)
    writers: Arc<AtomicU32>,
}

/// Room in a chunk for bytes no batch has a copy of yet ([`Carrier::room`]). As long as this is there nobody else gets the chunk ([`Carrier::land`]).
struct Room {
    chunk: Arc<Chunk>,
    cpu: usize,
    from: u64,
    len: u64,
    /// The count of the batch that was gathered then.
    writers: Arc<AtomicU32>,
}

/// Somebody puts his bytes into a room.
struct Open {
    /// Which one.
    cpu: usize,
    /// Where they belong, by title address.
    address: u64,
    len: u64,
    /// Another's copy to the same place was noted since: his may be older.
    late: bool,
}

impl Batch {
    /// Its next piece needs another chunk.
    fn is_full(&self) -> bool {
        self.chunks.is_empty() || self.used >= CHUNK
    }

    /// Notes where a piece goes, and says whether it lies over one that was noted.
    fn lies_over(&mut self, address: u64, len: u64) -> bool {
        // (The last that begins before our end: as none lies over another, none ends later.)
        let over = self.places.range(..address + len).next_back().is_some_and(|(&at, &n)| at + n > address);
        if over {
            self.places.clear();
        }
        self.places.insert(address, len);
        over
    }

    /// The number of a chunk some of its bytes lie in, which it may not have: another batch went with it since.
    fn number(&mut self, chunk: Arc<Chunk>) -> usize {
        if let Some(n) = self.chunks.iter().rposition(|c| Arc::ptr_eq(c, &chunk)) {
            return n;
        }
        if self.chunks.is_empty() {
            // (That one is full: else this batch had gone on in it, [`Books::take`]. The next bytes get another.)
            self.used = CHUNK;
        }
        // (In front, for the last one is where the next bytes go.)
        self.chunks.insert(0, chunk);
        self.pieces.iter_mut().for_each(|p| p.chunk += 1);
        0
    }
}

#[derive(Default)]
struct Books {
    batch: Batch,
    free: Vec<Chunk>,
    /// The thread that sends sleeps until somebody wakes it.
    asleep: bool,
    /// The fence is given this behind the batch.
    value: u64,
    /// Since when a queue waits for that already ([`Carrier::promised`]).
    wanted: Option<Instant>,
    open: Vec<Open>,
}

/// A value for the fence, and since when a queue waits for it, if one does.
type Next = (u64, Option<Instant>);

impl Books {
    /// The fence's next value is the caller's, who gives it that whatever happens: a queue may wait for it.
    fn next(&mut self) -> Next {
        self.value += 1;
        (self.value - 1, self.wanted.take())
    }

    /// A copy to there is noted.
    fn outdates(&mut self, address: u64, len: u64) {
        self.open.iter_mut().for_each(|o| o.late |= o.address < address + len && address < o.address + o.len);
    }

    /// Takes what was gathered. `shares`: the next batch goes on in the chunk this one ends in. (There are some ten a frame, of 1.4 MiB each. With a chunk
    /// for each, more than [`KEPT`] are soon on their way, and the next is made while everybody stands behind the books. 7 of 95 long frames of a drive
    /// had 4,104 to 4,136 new pages, which is two chunks, and 7 to 15 ms in one buffer.) It does so too while somebody puts bytes into a room: theirs go
    /// with that batch, and the chunk stays for it anyway.
    fn take(&mut self, shares: bool) -> Batch {
        let all = std::mem::take(&mut self.batch);
        if (shares || !self.open.is_empty()) && all.used < CHUNK {
            self.batch.chunks.extend(all.chunks.last().cloned());
            self.batch.used = all.used;
        }
        all
    }
}

struct List {
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList7,
}

struct Sent {
    value: u64,
    bytes: u64,
    chunks: Vec<Arc<Chunk>>,
    list: List,
}

/// What the queue was given.
#[derive(Default)]
struct Under {
    sent: VecDeque<Sent>,
    bytes: u64,
    lists: Vec<List>,
    /// The memory it goes to is about to go ([`Carrier::end`]).
    over: bool,
}

/// How long something took since the start (nanoseconds), and the longest time since the last line.
#[derive(Default)]
pub(super) struct Took([AtomicU64; 2]);

impl Took {
    /// It took from `began` until now. What comes behind it begins at the moment this returns.
    pub(super) fn since(&self, began: Instant) -> Instant {
        let now = Instant::now();
        let ns = (now - began).as_nanos() as u64;
        self.0[0].fetch_add(ns, Relaxed);
        self.0[1].fetch_max(ns, Relaxed);
        now
    }

    pub(super) fn text(&self) -> String {
        let ms = |ns: u64| ns as f64 / 1e6;
        format!("{:.1} ms (the longest {:.1})", ms(self.0[0].load(Relaxed)), ms(self.0[1].swap(0, Relaxed)))
    }
}

/// Where the time of whoever sends copies goes.
#[derive(Default)]
struct Spent {
    /// Another one sends.
    others: Took,
    /// Somebody still puts his bytes into a chunk.
    writers: Took,
    /// The marks are taken and the copies recorded.
    records: Took,
    /// The queue gets them.
    hands: Took,
    /// Copies of the frames' data among them.
    stretches: AtomicU64,
}

impl Spent {
    fn text(&self) -> String {
        let [others, writers, records, hands] = [&self.others, &self.writers, &self.records, &self.hands].map(Took::text);
        let n = self.stretches.load(Relaxed);
        format!(
            "{others} behind another who sent, {writers} for bytes still being written, {records} recording ({n} stretches of the frames' data), {hands} with \
             the queue"
        )
    }
}

/// As long as this is there its thread goes before the engine's.
struct Raised(Option<i32>);

impl Drop for Raised {
    fn drop(&mut self) {
        if let Some(own) = self.0 {
            // SAFETY: the calling thread's own.
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY(own)) };
        }
    }
}

/// See the module.
pub(super) struct Carrier {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    books: Mutex<Books>,
    some: Condvar,
    /// Batches share chunks, and those are made and let go while nobody stands behind the books or `under` ([`SHARED`]).
    shares: bool,
    /// Somebody makes a chunk without the books. (Taken before them.)
    makes: Mutex<()>,
    /// Whoever submits lists goes on without the copies ([`PROMISED`]), as long as somebody is in [`Self::work`].
    promises: bool,
    works: AtomicBool,
    /// The one of who is in there.
    moment: OnceLock<Moment>,
    /// See [`Self::room`]; how many put their bytes there while the batch went, which would have waited for them; and how often one had to do it again.
    bytes_first: bool,
    went: AtomicU64,
    again: AtomicU64,
    /// The frames' data, where the card has its like of them: each part of it.
    mirrors: OnceLock<Vec<Mirror>>,
    /// (One batch after the other, and the fence's values go up. Taken before the books.)
    under: Mutex<Under>,
    /// The last value the fence was asked for. (Changed under `under`.)
    told: AtomicU64,
    pieces: AtomicU64,
    bytes: AtomicU64,
    over: AtomicU64,
    waits: AtomicU64,
    held_up: AtomicU64,
    /// How long who says a word took to send what was there before it ([`Self::say`]).
    said: Took,
    /// Chunks made, how long that took in all, and the longest (microseconds); and chunks let go.
    made: AtomicU64,
    made_in: AtomicU64,
    made_most: AtomicU64,
    let_go: AtomicU64,
    /// How often a queue was promised copies that were not sent yet, how long it took until they were, in all, and the most since the last line (microseconds).
    promised: AtomicU64,
    promised_took: AtomicU64,
    promised_most: AtomicU64,
    /// Of the frames' data.
    their_bytes: AtomicU64,
    /// Whoever hands lists over, for which the card may stand still meanwhile; and all others.
    lists: Spent,
    others: Spent,
    /// See [`Self::first`]; and how often a thread was raised for it.
    rank: bool,
    raised: AtomicU64,
    /// See [`Self::something`]; and how often marks went that way.
    ahead: bool,
    early: AtomicU64,
}

impl Carrier {
    pub(super) fn new(device: &ID3D12Device) -> Result<Carrier, String> {
        // SAFETY: plain creations.
        let (queue, fence) = unsafe {
            let desc = D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_COPY, Priority: D3D12_COMMAND_QUEUE_PRIORITY_HIGH.0, ..Default::default() };
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&desc).map_err(err("the queue for what the processor writes"))?;
            (queue, device.CreateFence(0, D3D12_FENCE_FLAG_NONE).map_err(err("its fence"))?)
        };
        let measured = measured();
        Ok(Carrier {
            device: device.clone(),
            queue,
            fence,
            books: Mutex::new(Books { value: 1, ..Books::default() }),
            some: Condvar::new(),
            shares: switched("FRUKI_MOTOR_COPY_ROOM_SHARED", SHARED && measured),
            makes: Mutex::default(),
            promises: switched("FRUKI_MOTOR_COPIES_PROMISED", PROMISED && measured),
            works: AtomicBool::new(false),
            moment: OnceLock::new(),
            bytes_first: switched("FRUKI_MOTOR_COPY_BYTES_FIRST", BYTES_FIRST),
            went: AtomicU64::new(0),
            again: AtomicU64::new(0),
            mirrors: OnceLock::new(),
            under: Mutex::default(),
            told: AtomicU64::new(0),
            pieces: AtomicU64::new(0),
            bytes: AtomicU64::new(0),
            over: AtomicU64::new(0),
            waits: AtomicU64::new(0),
            held_up: AtomicU64::new(0),
            said: Took::default(),
            made: AtomicU64::new(0),
            made_in: AtomicU64::new(0),
            made_most: AtomicU64::new(0),
            let_go: AtomicU64::new(0),
            promised: AtomicU64::new(0),
            promised_took: AtomicU64::new(0),
            promised_most: AtomicU64::new(0),
            their_bytes: AtomicU64::new(0),
            lists: Spent::default(),
            others: Spent::default(),
            rank: switched("FRUKI_MOTOR_COPIES_RANK", RANK && measured),
            raised: AtomicU64::new(0),
            ahead: switched("FRUKI_MOTOR_MARKS_AHEAD", AHEAD && measured),
            early: AtomicU64::new(0),
        })
    }

    /// What is marked there goes along from now on. (Once.)
    pub(super) fn mirrors(&self, mirrors: Vec<Mirror>) {
        let _ = self.mirrors.set(mirrors);
    }

    fn books(&self) -> MutexGuard<'_, Books> {
        self.books.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn under(&self) -> MutexGuard<'_, Under> {
        self.under.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The bytes at `from` are to be at byte `at` of `to`, which is title address `address`, for lists that are submitted from now on. They may change
    /// as soon as this returns. `Ok(true)`: so much waits that somebody should send it.
    ///
    /// # Safety
    /// `from` is readable for `len` bytes, and `to` has as many from `at` on.
    pub(super) unsafe fn put(&self, to: &ID3D12Resource, at: u64, address: u64, from: *const u8, len: u64) -> Result<bool, String> {
        let (mut done, mut full) = (0, false);
        while done < len {
            if self.bytes_first {
                let room = self.room(address + done, len - done)?;
                let n = room.len;
                // SAFETY: the caller's; `n` bytes of the chunk that are nobody else's.
                unsafe { past_the_caches(from.add(done as usize), room.cpu, n as usize) };
                if let Some(many) = self.note(room, to, at + done, address + done) {
                    full |= many;
                    done += n;
                    continue;
                }
            }
            let (cpu, n, writers, wake) = {
                let mut b = self.books_with_room()?;
                let b = &mut *b;
                let (chunk, from) = (b.batch.chunks.len() - 1, b.batch.used);
                let n = (CHUNK - from).min(len - done);
                b.outdates(address + done, n);
                let batch = &mut b.batch;
                let behind = batch.lies_over(address + done, n);
                self.over.fetch_add(behind.into(), Relaxed);
                batch.pieces.push(Piece { to: to.clone(), at: at + done, chunk, from, len: n, behind });
                batch.used = (from + n).next_multiple_of(16);
                batch.bytes += n;
                full |= batch.bytes >= FULL;
                // (Under the lock: who takes the batch waits until these bytes are there.)
                batch.writers.fetch_add(1, Relaxed);
                (batch.chunks[chunk].cpu + from as usize, n, batch.writers.clone(), std::mem::take(&mut b.asleep))
            };
            if wake {
                self.some.notify_one();
            }
            // SAFETY: the caller's; `n` bytes of the chunk that are nobody else's.
            unsafe { past_the_caches(from.add(done as usize), cpu, n as usize) };
            writers.fetch_sub(1, Release);
            done += n;
            self.pieces.fetch_add(1, Relaxed);
        }
        self.bytes.fetch_add(len, Relaxed);
        Ok(full)
    }

    /// The books, with room in the last chunk of the batch.
    fn books_with_room(&self) -> Result<MutexGuard<'_, Books>, String> {
        let mut b = self.books();
        while self.shares && b.batch.is_full() && b.free.is_empty() {
            drop(b);
            self.make_room(1)?;
            b = self.books();
        }
        if b.batch.is_full() {
            let chunk = b.free.pop().map_or_else(|| self.chunk(), Ok)?;
            b.batch.chunks.push(Arc::new(chunk));
            b.batch.used = 0;
        }
        Ok(b)
    }

    /// Room for up to `most` bytes that belong to `address`, for [`Self::note`] once they are there. Until then no batch knows of them, and none waits for
    /// them. (Otherwise whoever sends stands still, with the lock all who send need, until those who write are done. That is microseconds, unless Windows
    /// takes the processor of one away: then it was up to 46 ms in six windows of 300 frames, and 1.6 ms a frame, on an RTX 3070 and six cores.)
    fn room(&self, address: u64, most: u64) -> Result<Room, String> {
        let mut b = self.books_with_room()?;
        let batch = &mut b.batch;
        let (from, chunk) = (batch.used, batch.chunks[batch.chunks.len() - 1].clone());
        let len = (CHUNK - from).min(most);
        batch.used = (from + len).next_multiple_of(16);
        let (cpu, writers) = (chunk.cpu + from as usize, batch.writers.clone());
        b.open.push(Open { cpu, address, len, late: false });
        Ok(Room { chunk, cpu, from, len, writers })
    }

    /// The bytes are in their room: from now on their copy to byte `at` of `to` goes with the next batch. (Nobody submits a list that needs them before
    /// [`Self::put`] returns.) `Some(true)`: so much waits that somebody should send it. `None`: they do not go. Another's copy to the same place was noted
    /// meanwhile, and what he wrote may not be in these, which would go over it. They are to be read once more, behind the note of their copy. (Whoever sends
    /// waits for that, as without all this.)
    fn note(&self, room: Room, to: &ID3D12Resource, at: u64, address: u64) -> Option<bool> {
        let Room { chunk, cpu, from, len, writers } = room;
        let mut b = self.books();
        self.went.fetch_add((!Arc::ptr_eq(&b.batch.writers, &writers)).into(), Relaxed);
        // (The room's hold of the chunk ends here, under the books: later it might be the last one, and the chunk gone in place of free.)
        let chunk = b.batch.number(chunk);
        let own = b.open.iter().position(|o| o.cpu == cpu);
        if own.is_some_and(|n| b.open.swap_remove(n).late) {
            self.again.fetch_add(1, Relaxed);
            return None;
        }
        b.outdates(address, len);
        let batch = &mut b.batch;
        let behind = batch.lies_over(address, len);
        batch.pieces.push(Piece { to: to.clone(), at, chunk, from, len, behind });
        batch.bytes += len;
        let full = batch.bytes >= FULL;
        let wake = std::mem::take(&mut b.asleep);
        drop(b);
        if wake {
            self.some.notify_one();
        }
        self.over.fetch_add(behind.into(), Relaxed);
        self.pieces.fetch_add(1, Relaxed);
        Some(full)
    }

    /// Sees to it that so many chunks are free, without the books. (One after the other: as a rule the first one's is enough for all who want one.)
    fn make_room(&self, least: usize) -> Result<(), String> {
        let _one = self.makes.lock().unwrap_or_else(|e| e.into_inner());
        while self.books().free.len() < least {
            let chunk = self.chunk()?;
            self.books().free.push(chunk);
        }
        Ok(())
    }

    /// Whoever sends goes before the engine's threads until this is gone, if that is switched on. They spin while they wait, and with all processors busy
    /// Windows may take his away while he has the lock. Then whoever hands lists over stands still for him, and the card for both.
    fn first(&self) -> Raised {
        let own = if self.rank { raise(true) } else { None };
        self.raised.fetch_add(own.is_some().into(), Relaxed);
        Raised(own)
    }

    fn chunk(&self) -> Result<Chunk, String> {
        let began = Instant::now();
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: CHUNK,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_UPLOAD, ..Default::default() };
        let mut buffer: Option<ID3D12Resource> = None;
        let mut cpu = std::ptr::null_mut();
        // SAFETY: a plain creation, mapped for as long as it lives.
        let buffer = unsafe {
            self.device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_GENERIC_READ, None, &mut buffer)
                .map_err(err("memory for what the processor writes"))?;
            let buffer = buffer.ok_or("no memory for what the processor writes")?;
            buffer.Map(0, None, Some(&mut cpu)).map_err(err("its mapping"))?;
            buffer
        };
        let took = began.elapsed().as_micros() as u64;
        self.made.fetch_add(1, Relaxed);
        self.made_in.fetch_add(took, Relaxed);
        self.made_most.fetch_max(took, Relaxed);
        Ok(Chunk { buffer, cpu: cpu as usize })
    }

    fn list(&self) -> Result<List, String> {
        // SAFETY: plain creations. (Closed, as one that comes back is.)
        unsafe {
            let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COPY).map_err(err("memory for a list of copies"))?;
            let list: ID3D12GraphicsCommandList7 =
                self.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_COPY, &allocator, None).map_err(err("a list of copies"))?;
            list.Close().map_err(err("a list of copies"))?;
            Ok(List { allocator, list })
        }
    }

    fn done(&self) -> u64 {
        // SAFETY: a plain query. (A card that is gone says it is through with everything.)
        unsafe { self.fence.GetCompletedValue() }
    }

    /// What the card is through with is there for the next ones. `gone`: the chunks that are too many.
    fn land(&self, u: &mut Under, gone: &mut Vec<Chunk>) {
        let done = self.done();
        while u.sent.front().is_some_and(|s| s.value <= done)
            && let Some(s) = u.sent.pop_front()
        {
            u.bytes -= s.bytes;
            u.lists.push(s.list);
            let mut b = self.books();
            // (One that a later batch goes on in is not free yet: that one's landing gives it back.)
            b.free.extend(s.chunks.into_iter().filter_map(Arc::into_inner));
            // (What is left over goes here, and not under the lock.)
            let more = b.free.len().saturating_sub(KEPT);
            gone.extend(b.free.drain(..more));
            drop(b);
            self.let_go.fetch_add(more as u64, Relaxed);
            if !self.shares {
                gone.clear();
            }
        }
    }

    /// Gives the queue what was written so far. `mapped` lets it wait for the memory behind the card's addresses.
    pub(super) fn send(&self, mapped: impl FnOnce(&ID3D12CommandQueue) -> Result<(), String>) -> Result<(), String> {
        self.send_in(&self.others, mapped).map(drop)
    }

    /// The same, and how many stretches of the frames' data went. `spent`: whose time it is.
    fn send_in(&self, spent: &Spent, mapped: impl FnOnce(&ID3D12CommandQueue) -> Result<(), String>) -> Result<u64, String> {
        let began = Instant::now();
        // (In front of `under`, so that it goes behind it.)
        let mut gone = Vec::new();
        // (Before the lock, and until behind it.)
        let _first = self.first();
        let mut u = self.under();
        let began = spent.others.since(began);
        if u.over {
            // (A queue that was promised something goes on all the same.)
            let mut b = self.books();
            let next = b.wanted.is_some().then(|| b.next());
            drop(b);
            next.map_or(Ok(()), |next| self.signal(next))?;
            return Ok(0);
        }
        let marked = self.marked();
        let (batch, next) = {
            let mut b = self.books();
            if b.batch.pieces.is_empty() && !marked && b.wanted.is_none() {
                return Ok(0);
            }
            (b.take(self.shares), b.next())
        };
        // (Behind taking the value: who is promised the next one finds all marked that is not in here.)
        let frames: Vec<Vec<(u64, u64)>> = self.all_mirrors().iter().map(|m| m.marks.take()).collect();
        let began = spent.records.since(began);
        while batch.writers.load(Acquire) != 0 {
            std::thread::yield_now();
        }
        let began = spent.writers.since(began);
        let list = self.record(&mut u, &batch, &frames, mapped, &mut gone);
        let began = spent.records.since(began);
        let list = list.and_then(|l| {
            let closed = l.list.cast().map_err(err("a list of copies"))?;
            // SAFETY: a closed list of the queue's kind, which nobody records into before the card is through with it.
            unsafe { self.queue.ExecuteCommandLists(&[Some(closed)]) };
            Ok(l)
        });
        // (Also if that failed.)
        self.signal(next)?;
        spent.hands.since(began);
        let list = list?;
        let stretches = frames.iter().flatten().count() as u64;
        spent.stretches.fetch_add(stretches, Relaxed);
        self.their_bytes.fetch_add(frames.iter().flatten().map(|f| f.1).sum(), Relaxed);
        u.bytes += batch.bytes;
        u.sent.push_back(Sent { value: next.0, bytes: batch.bytes, chunks: batch.chunks, list });
        Ok(stretches)
    }

    /// The copies of a batch and of the frames' data, as a list that is closed.
    fn record(
        &self,
        u: &mut Under,
        batch: &Batch,
        frames: &[Vec<(u64, u64)>],
        mapped: impl FnOnce(&ID3D12CommandQueue) -> Result<(), String>,
        gone: &mut Vec<Chunk>,
    ) -> Result<List, String> {
        // (Behind taking the batch: whoever wrote asked for that memory before.)
        mapped(&self.queue)?;
        self.land(u, gone);
        while u.bytes + batch.bytes > MOST
            && let Some(first) = u.sent.front().map(|s| s.value)
        {
            self.held_up.fetch_add(1, Relaxed);
            // SAFETY: our fence; without an event the call returns when it has come so far.
            unsafe { self.fence.SetEventOnCompletion(first, Default::default()) }.map_err(err("a wait for copies"))?;
            self.land(u, gone);
        }
        let l = u.lists.pop().map_or_else(|| self.list(), Ok)?;
        // SAFETY: a list the card is through with; places inside the callers' buffers and our own, all of which live until the card is through.
        unsafe {
            l.allocator.Reset().map_err(err("memory for a list of copies"))?;
            l.list.Reset(&l.allocator, None).map_err(err("a list of copies"))?;
            for p in &batch.pieces {
                if p.behind {
                    one_after_the_other(&l.list);
                }
                l.list.CopyBufferRegion(&p.to, p.at, &batch.chunks[p.chunk].buffer, p.from, p.len);
            }
            // (No buffer of the engine's lies in the block of its frames: none of these lies over one of those.)
            for (m, all) in self.all_mirrors().iter().zip(frames) {
                all.iter().for_each(|&(from, len)| l.list.CopyBufferRegion(&m.to, m.at + from, &m.from, from, len));
            }
            l.list.Close().map_err(err("a list of copies"))?;
        }
        Ok(l)
    }

    /// (Under `under`: the values go up.)
    fn signal(&self, (value, wanted): Next) -> Result<(), String> {
        // SAFETY: our queue and fence.
        unsafe { self.queue.Signal(&self.fence, value) }.map_err(err("the copies' signal"))?;
        self.told.store(value, Release);
        if let Some(since) = wanted {
            let took = since.elapsed().as_micros() as u64;
            self.promised.fetch_add(1, Relaxed);
            self.promised_took.fetch_add(took, Relaxed);
            self.promised_most.fetch_max(took, Relaxed);
        }
        Ok(())
    }

    fn all_mirrors(&self) -> &[Mirror] {
        self.mirrors.get().map_or(&[][..], Vec::as_slice)
    }

    /// Some of the frames' data is not on its way yet.
    fn marked(&self) -> bool {
        self.all_mirrors().iter().any(|m| m.marks.any())
    }

    /// The fence's value behind all that was written before, which the thread that sends goes to at once: who submits lists does not stand behind the
    /// copies then, only the card does. (That thread gives the fence every value somebody took, as [`super::mapper`] does.) `None`: nobody is in
    /// [`Self::work`] for that, and the caller sends it himself.
    fn promised(&self) -> Option<u64> {
        if !self.works.load(Acquire) {
            return None;
        }
        let marked = self.marked();
        let mut b = self.books();
        if b.batch.pieces.is_empty() && !marked && b.wanted.is_none() {
            return Some(b.value - 1);
        }
        let n = b.value;
        let first = b.wanted.is_none();
        b.wanted.get_or_insert_with(Instant::now);
        let asleep = std::mem::take(&mut b.asleep);
        drop(b);
        if first {
            self.some.notify_one();
            // (Awake it may be in its moment. If it is not, the next one begins anew all the same.)
            if !asleep && let Some(moment) = self.moment.get() {
                moment.ends_in(Duration::ZERO);
            }
        }
        Some(n)
    }

    /// Waits for the copies that are on their way: they write into buffers that go.
    pub(super) fn settle(&self) {
        let n = self.told.load(Acquire);
        if self.done() < n {
            // SAFETY: our fence; without an event the call returns when it has come so far.
            let _ = unsafe { self.fence.SetEventOnCompletion(n, Default::default()) };
        }
    }

    /// The same for good: the memory they go to is let go behind this, and nothing is copied there any more, whoever asks. (What is not sent yet is
    /// lost. Somebody may have been in [`Self::before`] with it: the card wrote to memory then that was another's already.)
    pub(super) fn end(&self) {
        self.under().over = true;
        self.settle();
    }

    /// Lists sent to `queue` from now on find all that was written before.
    pub(super) fn before(&self, queue: &ID3D12CommandQueue, mapped: impl FnOnce(&ID3D12CommandQueue) -> Result<(), String>) -> Result<bool, String> {
        let n = match self.promised() {
            Some(n) => n,
            None => {
                self.send_in(&self.lists, mapped)?;
                self.told.load(Acquire)
            }
        };
        if self.done() >= n {
            return Ok(false);
        }
        self.waits.fetch_add(1, Relaxed);
        // SAFETY: a queue of the same device; the signal for the value is on ours already, or the thread that puts it there is on its way. (A device that
        // is gone lets nobody wait.)
        unsafe { queue.Wait(&self.fence, n) }.map_err(err("a wait for copies"))?;
        Ok(true)
    }

    #[cfg(test)]
    pub(super) fn queue(&self) -> &ID3D12CommandQueue {
        &self.queue
    }

    /// Sends all that was written before. The number to ask [`Self::is_there`] for. (0, and nothing is sent, where the card has no like of the frames' data:
    /// such a word goes at once there, as it always did.)
    pub(super) fn sent(&self, mapped: impl FnOnce(&ID3D12CommandQueue) -> Result<(), String>) -> Result<u64, String> {
        if self.mirrors.get().is_none() {
            return Ok(0);
        }
        self.send(mapped)?;
        Ok(self.told.load(Acquire))
    }

    pub(super) fn is_there(&self, n: u64) -> bool {
        self.done() >= n
    }

    /// The engine's processor says a word that a queue may wait for: `word` gets `value` when all that was written before is there. `Ok(false)`: it is
    /// there, and the caller can say it himself.
    pub(super) fn say(&self, word: &ID3D12Fence, value: u64, mapped: impl FnOnce(&ID3D12CommandQueue) -> Result<(), String>) -> Result<bool, String> {
        let began = Instant::now();
        let _first = self.first();
        self.send(mapped)?;
        let _one = self.under();
        self.said.since(began);
        if self.done() >= self.told.load(Acquire) {
            return Ok(false);
        }
        // SAFETY: our queue, and a fence of the same device that lives as long as the engine's words.
        unsafe { self.queue.Signal(word, value) }.map_err(err("a word behind copies"))?;
        // (Our own signal behind it: else the next word could be said by the processor, and be overtaken by this one. Where a queue waits for the next
        // batch already that one's does, for the value is the batch's: whoever says the next word sends that first.)
        let mut b = self.books();
        let next = b.wanted.is_none().then(|| b.next());
        drop(b);
        next.map_or(Ok(()), |next| self.signal(next))?;
        Ok(true)
    }

    /// Stands still until there is something to send and others had a moment to come with it, and says whether that is marks alone. Those wake nobody, for
    /// thousands come in a frame: they go along with what is written into buffers, or with the lists. What is left by then is a copy for each stretch, which
    /// whoever hands lists over records while those are done and the card may have nothing else to do. So with [`Self::ahead`] it is looked every now and
    /// then whether many wait, and they go. (What is written again is marked again and goes behind them: lists find the newest bytes either way.)
    fn something(&self) -> bool {
        let (mut b, mut marks) = (self.books(), false);
        while b.batch.pieces.is_empty() && b.wanted.is_none() && !marks {
            b.asleep = true;
            let Some(mirrors) = self.mirrors.get().filter(|_| self.ahead) else {
                b = self.some.wait(b).unwrap_or_else(|e| e.into_inner());
                continue;
            };
            b = self.some.wait_timeout(b, LOOK).unwrap_or_else(|e| e.into_inner()).0;
            marks = b.batch.pieces.is_empty() && b.wanted.is_none() && mirrors.iter().map(|m| m.marks.places()).sum::<u32>() >= MANY;
        }
        b.asleep = false;
        if let Some(moment) = self.moment.get() {
            // (Under the books: who wants it to end sooner comes behind.)
            let gathers = b.wanted.is_none() && moment.ends_in(GATHER);
            drop(b);
            if gathers {
                moment.wait();
            }
        } else {
            drop(b);
            std::thread::sleep(GATHER);
        }
        marks
    }

    /// Sends what is written next, a moment after the first of it.
    fn next(&self, mapped: impl FnOnce(&ID3D12CommandQueue) -> Result<(), String>) -> Result<(), String> {
        let marks = self.something();
        // (Whoever handed lists over in that moment took them along: then none is left, and none went ahead.)
        let stretches = self.send_in(&self.others, mapped)?;
        self.early.fetch_add((marks && stretches != 0).into(), Relaxed);
        Ok(())
    }

    /// Sends what was written, time after time ([`Self::next`]), until the process ends.
    pub(super) fn work(&self, mapped: impl Fn(&ID3D12CommandQueue) -> Result<(), String>) {
        if self.shares {
            // (Whoever finds none makes one, and says it if that fails.)
            let _ = self.make_room(KEPT);
        }
        // (Without a timer nobody is promised anything, and all goes as without [`PROMISED`].)
        let moment = self.promises.then(Moment::new).flatten();
        if self.rank || moment.is_some() {
            // SAFETY: this thread's own, which does nothing else. (The card stands still for what it does then: it goes before the engine's threads, which
            // spin. Not for marks that go ahead: what each switch is worth has to be seen alone.)
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), above_the_rest()) };
        }
        let mut works = moment.map(|moment| {
            let _ = self.moment.set(moment);
            Works::begin(&self.works)
        });
        loop {
            if let Err(why) = self.next(&mapped) {
                // (The device is gone. Whoever submits lists says so.)
                tracing::warn!(why, "PC renderer: what the processor writes does not get to the card");
                // (He sends them himself from now on: no queue is to wait until we are awake again.)
                drop(works.take());
                std::thread::sleep(Duration::from_secs(5));
            }
        }
    }

    pub(super) fn line(&self) -> String {
        let n = |v: &AtomicU64| v.load(Relaxed);
        let bytes_first = if self.bytes_first {
            format!("on, {} writers a list would have waited for, {} times bytes were read again", n(&self.went), n(&self.again))
        } else {
            "off".into()
        };
        format!(
            "copies in place of Resizable BAR: {} with {} MiB in {} lists, {} over another; a queue waited for them {} times, a writer for the card {} times; \
             who says a word a queue may wait for took {} to send what was there before it",
            n(&self.pieces),
            n(&self.bytes) >> 20,
            n(&self.told),
            n(&self.over),
            n(&self.waits),
            n(&self.held_up),
            self.said.text()
        ) + &format!(
            "; {} pieces of memory of {} MiB made for that in {:.1} ms ({:.1} the longest) and {} let go, each for {} (FRUKI_MOTOR_COPY_ROOM_SHARED)",
            n(&self.made),
            CHUNK >> 20,
            n(&self.made_in) as f64 / 1000.0,
            n(&self.made_most) as f64 / 1000.0,
            n(&self.let_go),
            if self.shares { "as many lists as have room in it" } else { "one list" }
        ) + &format!("; bytes are there before their copy is noted (FRUKI_MOTOR_COPY_BYTES_FIRST): {bytes_first}") + &format!(
            "; lists are handed over {} the copies (FRUKI_MOTOR_COPIES_PROMISED): {} times ahead of some, which were sent {:.1} ms later in all and {:.1} at most since \
             the last line",
            if self.works.load(Acquire) { "without waiting for" } else { "behind" },
            n(&self.promised),
            n(&self.promised_took) as f64 / 1000.0,
            self.promised_most.swap(0, Relaxed) as f64 / 1000.0
        ) + &self.mirrors.get().map_or(String::new(), |_| {
            let stretches = n(&self.lists.stretches) + n(&self.others.stretches);
            format!("; the frames' data to the card's own memory: {} MiB in {stretches} stretches", n(&self.their_bytes) >> 20)
        })
    }

    /// What sending took, for the line of the lists.
    pub(super) fn spent(&self) -> String {
        let ahead = if self.ahead { format!("on, {} times", self.early.load(Relaxed)) } else { "off".into() };
        let rank = if self.rank { format!("on, {} times a thread was raised for it", self.raised.load(Relaxed)) } else { "off".into() };
        format!(
            "; sending copies for the card: whoever hands lists over {}; all others {}; marks go ahead of the lists (FRUKI_MOTOR_MARKS_AHEAD): {ahead}; \
             whoever sends goes first (FRUKI_MOTOR_COPIES_RANK): {rank}",
            self.lists.text(),
            self.others.text()
        )
    }
}

/// Puts bytes into a chunk. (Such memory is written past the caches: the fence has all of it there before anybody hears of it.)
///
/// # Safety
/// `n` bytes at `from` that are readable, and as many at `cpu` that are the caller's.
unsafe fn past_the_caches(from: *const u8, cpu: usize, n: usize) {
    // SAFETY: by contract.
    unsafe {
        std::ptr::copy_nonoverlapping(from, cpu as *mut u8, n);
        std::arch::x86_64::_mm_sfence();
    }
}

/// What the list copies from now on lies over what it copied before.
fn one_after_the_other(list: &ID3D12GraphicsCommandList7) {
    let all = [D3D12_GLOBAL_BARRIER {
        SyncBefore: D3D12_BARRIER_SYNC_COPY,
        SyncAfter: D3D12_BARRIER_SYNC_COPY,
        AccessBefore: D3D12_BARRIER_ACCESS_COPY_DEST,
        AccessAfter: D3D12_BARRIER_ACCESS_COPY_DEST,
    }];
    let group = D3D12_BARRIER_GROUP {
        Type: D3D12_BARRIER_TYPE_GLOBAL,
        NumBarriers: 1,
        Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: all.as_ptr() },
    };
    // SAFETY: one barrier, which lives for the call.
    unsafe { list.Barrier(&[group]) };
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use windows::Win32::System::Threading::GetThreadPriority;

    use super::super::mirror::Marks;
    use super::super::testgpu::{Gpu, committed};
    use super::*;

    /// It is as short as it should be, and over at once for who wants that.
    #[test]
    fn a_moment_is_no_longer_than_asked_and_can_end_sooner() {
        let moment = Moment::new().expect("a timer");
        let one = |_| {
            let began = Instant::now();
            assert!(moment.ends_in(GATHER));
            moment.wait().then(|| began.elapsed())
        };
        // (The shortest of some: the others' tests want the processor too.)
        let shortest = (0..50).filter_map(one).min().unwrap();
        assert!(shortest > GATHER / 2 && shortest < Duration::from_millis(1), "{shortest:?}");
        let long = Duration::from_secs(10);
        assert!(moment.ends_in(long) && !moment.wait());
        assert!(moment.ends_in(Duration::ZERO) && moment.wait());
        // One that ended while nobody stood there does not end the next.
        assert!(moment.ends_in(Duration::ZERO));
        std::thread::sleep(Duration::from_millis(5));
        assert!(moment.ends_in(long) && !moment.wait());
    }

    /// The card gets the same bytes, whether each batch has a piece of memory of its own or goes on where the one before it ended, and whether a copy is
    /// noted before its bytes are there or behind them.
    #[test]
    fn batches_that_share_their_memory_bring_the_same() {
        const LEN: u64 = 2 * CHUNK;
        let Some(gpu) = Gpu::get() else { return };
        for (shares, bytes_first) in [(false, false), (true, false), (false, true), (true, true)] {
            let c = Carrier { shares, bytes_first, ..Carrier::new(&gpu.device).expect("a carrier") };
            let to = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, LEN, D3D12_RESOURCE_FLAG_NONE);
            let mut must = vec![0u8; LEN as usize];
            let mut write = |at: usize, len: usize, byte: u8| {
                let from = vec![byte; len];
                // SAFETY: our own bytes, and a buffer that has as many there.
                unsafe { c.put(&to, at as u64, at as u64, from.as_ptr(), len as u64) }.expect("room");
                must[at..at + len].fill(byte);
                c.send(|_| Ok(())).expect("sent");
            };
            // Twenty small ones, one that begins in what they left and ends in the next piece of memory, and one over the first.
            (0..20).for_each(|n| write(n * 100_000, 90_001, n as u8 + 1));
            write(3 << 20, CHUNK as usize + 5, 77);
            write(50, 10, 78);
            c.settle();
            assert!(gpu.read_buffer(&to, 0, LEN) == must, "shared: {shares}, bytes first: {bytes_first}");
            if shares {
                assert_eq!(c.made.load(Relaxed), 2);
                // The first is free again as soon as the card is through with all that lay in it. (The second goes on.)
                // SAFETY: as above.
                unsafe { c.put(&to, 0, 0, must.as_ptr(), 100) }.expect("room");
                c.send(|_| Ok(())).expect("sent");
                c.settle();
                assert_eq!((c.made.load(Relaxed), c.books().free.len()), (2, 1), "{}", c.line());
            }
        }
        assert_eq!(gpu.complaints(), Vec::<String>::new());
    }

    /// A batch goes while two others still put their bytes into the same piece of memory, and waits for neither. Theirs go with the next, which goes on
    /// in that piece if there is room left in it.
    #[test]
    fn a_batch_does_not_wait_for_bytes_that_are_not_noted() {
        const LEN: usize = 4096;
        let Some(gpu) = Gpu::get() else { return };
        for (shares, full) in [(false, false), (true, false), (false, true), (true, true)] {
            let c = Carrier { shares, bytes_first: true, ..Carrier::new(&gpu.device).expect("a carrier") };
            let to = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, LEN as u64, D3D12_RESOURCE_FLAG_NONE);
            let put = |at: usize, len: usize, byte: u8| {
                let bytes = vec![byte; len];
                // SAFETY: the test's bytes, and a buffer that has as many there.
                unsafe { c.put(&to, at as u64, at as u64, bytes.as_ptr(), len as u64) }.expect("room");
            };
            let room = |at: u64, len: u64| c.room(at, len).expect("room");
            let note = |room: Room, at: usize, byte: u8| {
                let bytes = vec![byte; room.len as usize];
                // SAFETY: the test's bytes, and room for as many that is nobody else's.
                unsafe { past_the_caches(bytes.as_ptr(), room.cpu, bytes.len()) };
                c.note(room, &to, at as u64, at as u64).is_some()
            };
            let send = || {
                if full {
                    c.books().batch.used = CHUNK;
                }
                c.send(|_| Ok(())).expect("sent");
            };
            put(0, 100, 1);
            let (one, two) = (room(50, 100), room(1000, 300));
            send();
            // The next batch goes on where that one ended, or is empty.
            assert!(note(one, 50, 2) && note(two, 1000, 3));
            put(120, 60, 4);
            let (one, two) = (room(2050, 100), room(3000, 300));
            send();
            // It has something of its own by then.
            put(2000, 40, 5);
            assert!(note(one, 2050, 6));
            put(2040, 20, 7);
            assert!(note(two, 3000, 8));
            // Another was here since: these may be older than his, and do not go over them.
            let one = room(3000, 10);
            put(3005, 20, 9);
            assert!(!note(one, 3000, 10));
            send();
            c.settle();
            let mut must = vec![0u8; LEN];
            for (at, len, byte) in
                [(0, 100, 1), (50, 100, 2), (1000, 300, 3), (120, 60, 4), (2000, 40, 5), (2050, 100, 6), (2040, 20, 7), (3000, 300, 8), (3005, 20, 9)]
            {
                must[at..at + len].fill(byte);
            }
            assert!(gpu.read_buffer(&to, 0, LEN as u64) == must, "shared: {shares}, full: {full}");
            assert_eq!([&c.went, &c.over, &c.again].map(|n| n.load(Relaxed)), [4, 3, 1], "{}", c.line());
            assert!(c.books().open.is_empty());
            // One piece is enough for all three batches if it has the room. None is lost: all are free once the card is through, but for the one the next
            // batch goes on in.
            c.land(&mut c.under(), &mut Vec::new());
            let must = if full { (3, 3) } else { (1, usize::from(!shares)) };
            assert_eq!((c.made.load(Relaxed), c.books().free.len()), must, "shared: {shares}, full: {full}");
        }
        assert_eq!(gpu.complaints(), Vec::<String>::new());
    }

    /// Lists are handed over while nobody can send the copies, and find all that was written before: buffers' bytes, and what was marked.
    #[test]
    fn a_queue_finds_the_copies_it_was_promised() {
        let Some(gpu) = Gpu::get() else { return };
        let c = Arc::new(Carrier { promises: true, ..Carrier::new(&gpu.device).expect("a carrier") });
        let [to, from] = [D3D12_HEAP_TYPE_DEFAULT, D3D12_HEAP_TYPE_UPLOAD].map(|heap| committed(&gpu.device, heap, 4096, D3D12_RESOURCE_FLAG_NONE));
        let mut beside = std::ptr::null_mut();
        // SAFETY: memory that stays mapped for as long as the buffer is there, and a plain creation.
        let heap = unsafe {
            from.Map(0, None, Some(&mut beside)).unwrap();
            let desc = D3D12_HEAP_DESC {
                SizeInBytes: 1 << 16,
                Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
                ..Default::default()
            };
            let mut heap: Option<ID3D12Heap> = None;
            gpu.device.CreateHeap(&desc, &mut heap).unwrap();
            heap.unwrap()
        };
        let marks = Arc::new(Marks::new(1024));
        c.mirrors(vec![Mirror { marks: marks.clone(), from: from.clone(), _heap: heap, to: to.clone(), at: 2048 }]);
        // Every other turn is a piece, the others are marked.
        let write = |turn: u8| {
            let bytes = [turn; 64];
            // SAFETY: our own bytes, a buffer that has as many, and memory that is mapped for us.
            unsafe {
                if turn.is_multiple_of(2) {
                    c.put(&to, 0, 0, bytes.as_ptr(), 64).expect("room");
                } else {
                    std::ptr::copy_nonoverlapping(bytes.as_ptr(), beside.cast::<u8>(), 64);
                    marks.add(0, 64);
                }
            }
        };
        let seen = |turn: u8| gpu.read_buffer(&to, if turn.is_multiple_of(2) { 0 } else { 2048 }, 64) == [turn; 64];
        let before = || c.before(&gpu.queue, |_| Ok(())).expect("a wait");
        // While the thread is not there whoever submits lists sends them himself.
        write(1);
        assert!(c.promised().is_none());
        before();
        assert!(c.told.load(Relaxed) == 1 && seen(1));
        let worker = c.clone();
        std::thread::spawn(move || worker.work(|_| Ok(())));
        while !c.works.load(Acquire) {
            std::thread::yield_now();
        }
        for turn in 2..60 {
            let under = c.under();
            write(turn);
            let told = c.told.load(Relaxed);
            assert!(before(), "turn {turn}: it is there, and nobody could send it");
            assert_eq!(c.told.load(Relaxed), told, "turn {turn}");
            drop(under);
            assert!(seen(turn), "turn {turn}: {}", c.line());
        }
        assert!(!before(), "nothing new, and nothing to wait for");
        // Where nothing is copied any more a queue goes on all the same.
        c.end();
        write(60);
        before();
        assert!(!seen(60));
        assert_eq!(gpu.complaints(), Vec::<String>::new());
    }

    #[test]
    fn whoever_sends_goes_before_others_until_it_is_done() {
        let Some(gpu) = Gpu::get() else { return };
        // SAFETY: the calling thread's own.
        let rank = || unsafe { GetThreadPriority(GetCurrentThread()) };
        let to = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_NONE);
        let own = rank();
        for on in [false, true] {
            let c = Carrier { rank: on, ..Carrier::new(&gpu.device).expect("a carrier") };
            let (bytes, seen) = ([7 + u8::from(on); 64], Cell::new(own));
            // SAFETY: the test's bytes, and a buffer with room for them.
            unsafe { c.put(&to, 64, 64, bytes.as_ptr(), 64) }.expect("put");
            let look = |_: &ID3D12CommandQueue| {
                seen.set(rank());
                Ok(())
            };
            c.before(&gpu.queue, look).expect("sent");
            assert_eq!((seen.get(), rank()), (if on { above_the_rest().0 } else { own }, own));
            assert_eq!(gpu.read_buffer(&to, 64, 64), bytes, "the same bytes either way");
            assert!(c.spent().ends_with(if on { "on, 1 times a thread was raised for it" } else { "off" }), "{}", c.spent());
        }
        assert_eq!(gpu.complaints(), Vec::<String>::new());
    }

    /// The card finds the same bytes, whether marks went ahead of its lists or with them, also where something was written again since.
    #[test]
    fn marks_that_go_ahead_leave_the_same_bytes() {
        const PIECE: usize = 4096;
        const LEN: usize = 2 * MANY as usize * PIECE;
        let Some(gpu) = Gpu::get() else { return };
        for ahead in [false, true] {
            let c = Carrier { ahead, ..Carrier::new(&gpu.device).expect("a carrier") };
            let from = committed(&gpu.device, D3D12_HEAP_TYPE_UPLOAD, LEN as u64, D3D12_RESOURCE_FLAG_NONE);
            let to = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, LEN as u64, D3D12_RESOURCE_FLAG_NONE);
            let marks = Arc::new(Marks::new(LEN));
            // SAFETY: plain creations; mapped for as long as the buffer lives.
            let (heap, cpu) = unsafe {
                let desc = D3D12_HEAP_DESC {
                    SizeInBytes: 65536,
                    Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                    Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
                    ..Default::default()
                };
                let (mut heap, mut cpu): (Option<ID3D12Heap>, _) = (None, std::ptr::null_mut());
                gpu.device.CreateHeap(&desc, &mut heap).expect("a heap");
                from.Map(0, None, Some(&mut cpu)).expect("mapped");
                (heap.expect("a heap"), cpu.cast::<u8>())
            };
            c.mirrors(vec![Mirror { marks: marks.clone(), from, _heap: heap, to: to.clone(), at: 0 }]);
            // What nobody marks does not go.
            // SAFETY: inside the buffer.
            unsafe { cpu.write_bytes(9, LEN) };
            let mut must = vec![0u8; LEN];
            let mut writes = |piece: usize, byte: u8| {
                let at = piece * PIECE + 128;
                // SAFETY: as above.
                unsafe { cpu.add(at).write_bytes(byte, 64) };
                must[at..at + 64].fill(byte);
                marks.add(at, 64);
            };
            (0..MANY as usize).for_each(|piece| writes(2 * piece, piece as u8));
            if ahead {
                c.next(|_| Ok(())).expect("sent");
                assert_eq!((marks.places(), c.early.load(Relaxed), c.others.stretches.load(Relaxed)), (0, 1, u64::from(MANY)));
            }
            // (One that went, and one that did not.)
            writes(4, 200);
            writes(5, 201);
            c.before(&gpu.queue, |_| Ok(())).expect("sent");
            assert_eq!(c.lists.stretches.load(Relaxed), if ahead { 2 } else { u64::from(MANY) + 1 });
            assert_eq!(c.send_in(&c.others, |_| Ok(())), Ok(0), "who comes behind finds none, and does not count");
            assert!(gpu.read_buffer(&to, 0, LEN as u64) == must, "ahead: {ahead}");
        }
        assert_eq!(gpu.complaints(), Vec::<String>::new());
    }

    #[test]
    fn only_nvidias_cards_under_windows_were_tried() {
        let nvidia = Some(super::super::driver_profile::NVIDIA);
        for (maker, wine, yes) in [(nvidia, false, true), (nvidia, true, false), (Some(0x1002), false, false), (Some(0x8086), false, false), (None, false, false)] {
            assert_eq!(tried(maker, wine, 12), yes, "{maker:x?} {wine}");
        }
        assert_eq!([4, 6, 8, 11, 12, 16, 32].map(|n| tried(nvidia, false, n)), [false, false, false, false, true, true, true]);
    }

    #[test]
    fn the_longest_is_told_once_and_the_sum_stays() {
        let took = Took([AtomicU64::new(140_000_000), AtomicU64::new(100_000_000)]);
        assert_eq!([took.text(), took.text()], ["140.0 ms (the longest 100.0)", "140.0 ms (the longest 0.0)"]);
        assert!(took.since(Instant::now()) <= Instant::now());
        assert!(took.text().starts_with("140.0 ms"));
    }

    #[test]
    fn what_lies_over_another_is_seen() {
        let mut b = Batch::default();
        // Beside each other, in any order: none waits for another.
        assert_eq!([(100, 50), (150, 10), (0, 100), (400, 8), (160, 240)].map(|(at, n)| b.lies_over(at, n)), [false; 5]);
        // The same place, the end of one, the beginning of one, all of several, and inside a long one.
        for (at, n) in [(100, 50), (149, 1), (90, 11), (0, 1000), (300, 4)] {
            let mut b = Batch::default();
            for (at, n) in [(100, 50), (200, 300)] {
                b.lies_over(at, n);
            }
            assert!(b.lies_over(at, n), "{at} {n}");
            // From then on it alone counts: those before it are over when it begins.
            assert_eq!(b.places.len(), 1);
            assert!(b.lies_over(at, 1) && !b.lies_over(5000, 1));
        }
    }
}

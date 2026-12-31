//! Rows for the title's processor on their way over the bus (`docs/PC_RENDER.md`, "What the card writes and the processor reads").
//!
//! The graphics queue copied them into the title's memory itself, and did nothing else for as long as the bus took: 1.2 ms of each frame. It
//! copies them inside the card now, and from there a queue for copies brings them over while the next frame is drawn. The engine hears that
//! a batch is through when its rows are there as well ([`super::submit`]), so its processor finds what it found before.
//!
//! What nobody uses any more is given back to the card on a thread of its own ([`goes`]).
//!
//! Giving memory back is a call into the driver and Windows that usually takes a fraction of a millisecond. But only one thread at a time is let
//! in there: when the engine's thread did it at the end of a frame, while the one that looks after the heaps ([`super::space`]) did the same, it
//! stood still for up to 85 ms, and the frame with it. Nothing waits for that memory, so nobody who works on a frame has to. And whoever makes
//! memory meanwhile wants in there too, so between one and the next there is a pause ([`pause`]).
use std::any::Any;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::card;
use super::textures::Tex;
use crate::d3d::err;

/// The memory for a trip grows by this.
const STEP: u64 = 1 << 20;

/// What one list of the graphics queue leaves on the card, and the list that brings it over.
pub(crate) struct Trip {
    pub(super) buffer: ID3D12Resource,
    size: u64,
    used: u64,
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    /// It is over when the queue has come so far.
    value: u64,
}

impl Trip {
    /// `bytes` go to byte `at` of `to`: where they are to be left in [`Trip::buffer`]. None: there is no room.
    pub(super) fn takes(&mut self, to: &ID3D12Resource, at: u64, bytes: u64) -> Option<u64> {
        let from = self.used.next_multiple_of(D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT.into());
        if from + bytes > self.size {
            return None;
        }
        self.used = from + bytes;
        // SAFETY: an open list of ours; places inside both buffers, which live until the card is through.
        unsafe { self.list.CopyBufferRegion(to, at, &self.buffer, from, bytes) };
        Some(from)
    }
}

#[derive(Default)]
struct Under {
    value: u64,
    trips: Vec<Trip>,
}

/// See the module.
pub(super) struct Away {
    device: ID3D12Device,
    pub(super) queue: ID3D12CommandQueue,
    /// The graphics queue left the rows; they are there.
    left: ID3D12Fence,
    pub(super) there: ID3D12Fence,
    under: Mutex<Under>,
    /// Something went wrong: from then on the graphics queue brings all rows itself.
    off: AtomicBool,
}

impl Away {
    pub(super) fn new(device: &ID3D12Device) -> Result<Away, String> {
        let desc = D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_COPY, ..Default::default() };
        // SAFETY: plain creations.
        unsafe {
            Ok(Away {
                device: device.clone(),
                queue: device.CreateCommandQueue(&desc).map_err(err("the queue for the processor's rows"))?,
                left: device.CreateFence(0, D3D12_FENCE_FLAG_NONE).map_err(err("its fence"))?,
                there: device.CreateFence(0, D3D12_FENCE_FLAG_NONE).map_err(err("its fence"))?,
                under: Mutex::default(),
                off: AtomicBool::new(false),
            })
        }
    }

    fn under(&self) -> MutexGuard<'_, Under> {
        self.under.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// One with room for `bytes`. None: the graphics queue is to bring them.
    pub(super) fn trip(&self, bytes: u64) -> Option<Trip> {
        if self.off.load(Relaxed) {
            return None;
        }
        self.ready(bytes).map_err(|why| self.stops(&why)).ok()
    }

    fn stops(&self, why: &str) {
        if !self.off.swap(true, Relaxed) {
            tracing::warn!(why, "PC renderer: the graphics queue brings the processor's rows itself from now on");
        }
    }

    /// What `queue` is given next writes rows into the title's memory itself: not before its own older ones are there (`value`; 0: it has none),
    /// which might lie in the same place. (Nobody waits for those of another queue here: that one may be waiting for this one.)
    pub(super) fn first(&self, queue: &ID3D12CommandQueue, value: u64) {
        if value != 0 {
            // SAFETY: a queue and a fence of one device; the signal for the value is on ours already. (If it fails the device is gone.)
            let _ = unsafe { queue.Wait(&self.there, value) };
        }
    }

    fn ready(&self, bytes: u64) -> Result<Trip, String> {
        // SAFETY: a plain query.
        let done = unsafe { self.there.GetCompletedValue() };
        let back = {
            let mut u = self.under();
            u.trips.iter().position(|t| t.value <= done).map(|n| u.trips.swap_remove(n))
        };
        // SAFETY: a list the card is through with, or a new one.
        unsafe {
            if let Some(mut trip) = back.filter(|t| t.size >= bytes) {
                trip.allocator.Reset().map_err(err("memory for the processor's rows' list"))?;
                trip.list.Reset(&trip.allocator, None).map_err(err("the processor's rows' list"))?;
                trip.used = 0;
                return Ok(trip);
            }
            let size = bytes.next_multiple_of(STEP);
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: size,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                ..Default::default()
            };
            let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
            let mut buffer: Option<ID3D12Resource> = None;
            self.device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut buffer)
                .map_err(err("memory for the processor's rows"))?;
            let allocator: ID3D12CommandAllocator =
                self.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COPY).map_err(err("memory for the processor's rows' list"))?;
            let list = self.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_COPY, &allocator, None).map_err(err("the processor's rows' list"))?;
            Ok(Trip { buffer: buffer.ok_or("no memory for the processor's rows")?, size, used: 0, allocator, list, value: 0 })
        }
    }

    /// Nothing more goes with this one. `false`: it cannot go at all. (Asked while what it was to bring can still be brought in another way.)
    pub(super) fn closes(&self, trip: &Trip) -> bool {
        // SAFETY: an open list of ours.
        unsafe { trip.list.Close() }.map_err(err("the processor's rows' list")).map_err(|why| self.stops(&why)).is_ok()
    }

    /// The list of `graphics` that leaves the rows of these was just sent: they follow. How far [`Away::there`] is when all are there. None: they
    /// do not get there, and those of later frames go the other way.
    pub(super) fn go(&self, graphics: &ID3D12CommandQueue, trips: Vec<Trip>) -> Option<u64> {
        let mut u = self.under();
        let value = u.value + 1;
        if let Err(why) = self.follow(graphics, &trips, value) {
            // (The list that was sent writes into their memory: it stays.)
            std::mem::forget(trips);
            self.stops(&why);
            return None;
        }
        u.value = value;
        u.trips.extend(trips.into_iter().map(|t| Trip { value, ..t }));
        Some(value)
    }

    fn follow(&self, graphics: &ID3D12CommandQueue, trips: &[Trip], value: u64) -> Result<(), String> {
        // SAFETY: queues and fences of one device; lists that nobody records into before the card is through with them.
        unsafe {
            let mut lists = Vec::with_capacity(trips.len());
            for t in trips {
                lists.push(Some(t.list.cast::<ID3D12CommandList>().map_err(err("the processor's rows' list"))?));
            }
            graphics.Signal(&self.left, value).map_err(err("a signal for the processor's rows"))?;
            self.queue.Wait(&self.left, value).map_err(err("a wait for the processor's rows"))?;
            self.queue.ExecuteCommandLists(&lists);
            self.queue.Signal(&self.there, value).map_err(err("the processor's rows' signal"))
        }
    }
}

/// With more than so many waiting while the card is short of memory there is no pause.
const MANY: usize = 32;
/// The longest pause.
const LONGEST: Duration = Duration::from_millis(2);

/// How long the driver is left to others after a call that `took` so long, with so many still waiting: as long again. So they go half as fast as
/// they could at the least, which still is some hundred MiB a second.
fn pause(took: Duration, waiting: usize, short: bool) -> Duration {
    if waiting == 0 || short && waiting > MANY { Duration::ZERO } else { took.min(LONGEST) }
}

/// Something of the card's whose last owner gives it away.
pub(super) trait Gone: 'static {}
impl Gone for ID3D12Heap {}
impl Gone for ID3D12Resource {}
impl Gone for std::sync::Arc<Tex> {}

/// One that waits. (Only ever dropped.)
struct Waits(#[allow(dead_code)] Box<dyn Any>);

// SAFETY: what is a [`Gone`] are D3D12 objects, which are free-threaded, and a texture's books, which are `Send`.
unsafe impl Send for Waits {}

#[derive(Default)]
struct Queue {
    /// Whether anybody works on it. (Else it goes where it comes up, as in tests.)
    worked: bool,
    waits: VecDeque<Waits>,
}

struct GivenBack {
    queue: Mutex<Queue>,
    called: Condvar,
}

static GIVEN_BACK: GivenBack = GivenBack::new();

impl GivenBack {
    const fn new() -> GivenBack {
        GivenBack { queue: Mutex::new(Queue { worked: false, waits: VecDeque::new() }), called: Condvar::new() }
    }

    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn goes<T: Gone>(&self, these: impl IntoIterator<Item = T>) {
        // (Whatever making them takes is done before the lock.)
        let these: Vec<Waits> = these.into_iter().map(|t| Waits(Box::new(t))).collect();
        if these.is_empty() {
            return;
        }
        let mut q = self.lock();
        if !q.worked {
            drop(q);
            return drop(these);
        }
        q.waits.extend(these);
        drop(q);
        self.called.notify_one();
    }

    /// Lets go of one after the other, without the lock; `on`: whether to go on once nothing waits.
    fn work(&self, on: impl Fn() -> bool) {
        let mut q = self.lock();
        q.worked = true;
        loop {
            while let Some(one) = q.waits.pop_front() {
                let waiting = q.waits.len();
                drop(q);
                let began = Instant::now();
                drop(one);
                let pause = pause(began.elapsed(), waiting, card::short());
                if !pause.is_zero() {
                    std::thread::sleep(pause);
                }
                q = self.lock();
            }
            if !on() {
                q.worked = false;
                return;
            }
            q = self.called.wait(q).unwrap_or_else(|e| e.into_inner());
        }
    }
}

/// Nobody uses these any more, neither a list nor the card. They go soon, on another thread.
pub(super) fn goes<T: Gone>(these: impl IntoIterator<Item = T>) {
    GIVEN_BACK.goes(these);
}

/// Lets go of them until the process ends.
pub(super) fn work() {
    GIVEN_BACK.work(|| true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::thread::ThreadId;

    /// Says which thread let go of it, and takes its time if it is told to.
    struct Slow(Sender<ThreadId>, Option<Receiver<()>>);
    impl Gone for Slow {}
    impl Drop for Slow {
        fn drop(&mut self) {
            if let Some(until) = &self.1 {
                until.recv().unwrap();
            }
            self.0.send(std::thread::current().id()).unwrap();
        }
    }

    #[test]
    fn others_get_their_turn_unless_the_card_is_full() {
        let ms = Duration::from_millis;
        assert_eq!(pause(ms(1), 5, false), ms(1), "as long again");
        assert_eq!(pause(ms(30), 500, false), LONGEST);
        assert_eq!(pause(ms(1), 0, false), Duration::ZERO, "nothing waits");
        // The memory is wanted elsewhere: a few still take turns, many do not.
        assert_eq!((pause(ms(1), MANY, true), pause(ms(1), MANY + 1, true)), (ms(1), Duration::ZERO));
    }

    #[test]
    fn who_gives_something_away_does_not_wait_for_it() {
        let (away, on) = (Arc::new(GivenBack::new()), Arc::new(AtomicBool::new(true)));
        let (says, said) = channel();
        // Nobody is there for it yet: it goes at once.
        away.goes([Slow(says.clone(), None)]);
        assert_eq!(said.try_recv().unwrap(), std::thread::current().id());
        let works = {
            let (away, on) = (away.clone(), on.clone());
            std::thread::spawn(move || away.work(|| on.load(SeqCst)))
        };
        while !away.lock().worked {
            std::thread::yield_now();
        }
        // The first one stands still in the driver. Neither that nor those behind it hold anybody up who gives more away.
        let (go_on, until) = channel();
        away.goes([Slow(says.clone(), Some(until)), Slow(says.clone(), None)]);
        away.goes([Slow(says.clone(), None)]);
        assert!(said.try_recv().is_err(), "nothing has gone yet");
        on.store(false, SeqCst);
        go_on.send(()).unwrap();
        // All of them go, on that thread, also what waited when it was told to end.
        let who = works.thread().id();
        (0..3).for_each(|_| assert_eq!(said.recv().unwrap(), who));
        away.called.notify_one();
        works.join().unwrap();
        assert!(away.lock().waits.is_empty() && !away.lock().worked);
    }
}

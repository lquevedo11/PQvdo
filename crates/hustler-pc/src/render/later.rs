//! Shows pictures at even steps while there is frame generation (`generate.rs`).
//!
//! The engine's thread draws everything a present needs into pictures of ours, the generated ones first and the engine's last, each with the
//! interface and our panels over it, and goes on at once. A thread of this module waits until the card has drawn them, copies each into the
//! window's buffer and presents it when its time has come. The window's buffers belong to a queue of its own: on the engine's, a present would
//! wait behind what the engine has sent of the next frame already.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};

use super::generate::{self, At, Maker, texture, turn};
use super::{hold, reflex};
use super::screen::{Air, Chain};
use super::submit::lock;
use crate::d3d::err;

static TIMES: AtomicU64 = AtomicU64::new(0);

/// One present's pictures are shown, one's wait, one's are drawn.
const SLOTS: usize = 3;

/// One present's pictures: so many generated ones, and the engine's behind them.
struct Job {
    slot: usize,
    /// The engine's queue comes to this when they are drawn.
    until: u64,
    generated: usize,
    /// The frame's number, when its tick began, and when the engine submitted it.
    frame: u64,
    began: Option<Instant>,
    submitted: Instant,
}

struct Books {
    jobs: VecDeque<Job>,
    /// The slots nobody uses, and what this queue has to come to before anybody draws into them.
    free: VecDeque<(usize, u64)>,
    stop: bool,
    failed: Option<String>,
}

struct Shared {
    books: Mutex<Books>,
    bell: Condvar,
}

pub(super) struct Later {
    pub(super) many: u32,
    pub(super) size: [u32; 2],
    pub(super) format: DXGI_FORMAT,
    pub(super) window: usize,
    pub(super) bright: bool,
    pub(super) maker: Maker,
    /// For each slot its pictures, with their views to draw into: the engine's is the last.
    slots: Vec<Vec<(ID3D12Resource, D3D12_CPU_DESCRIPTOR_HANDLE)>>,
    _views: ID3D12DescriptorHeap,
    /// What this queue is through with.
    shown: ID3D12Fence,
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// Hears of frames that were sent: when their lists began and when the last was sent, and what the engine's queue comes to when they are drawn.
    sent: Option<Sender<(Instant, Instant, u64)>>,
    watch: Option<std::thread::JoinHandle<()>>,
}

/// When the first of a present's pictures is to be shown, and how long after it each next one: `drawn` is when the card had them, `last` when the
/// last one before was shown, `usual` how long the engine takes for a frame.
fn times(drawn: Instant, last: Option<Instant>, usual: Duration, generated: usize) -> (Instant, Duration) {
    let step = usual / (generated as u32 + 1);
    // (Never much later than it could be: being late once must not add up.
    // And a little sooner each time, or the one that was drawn latest would have a say for good.)
    let first = last.map_or(drawn, |last| (last + step).clamp(drawn, drawn + step / 2));
    let first = drawn + (first - drawn).mul_f32(0.9);
    (first, step)
}

/// How long the engine takes for a frame: a little of the last one, much of those before it. After a pause it begins anew.
fn usual(before: Duration, took: Duration) -> Duration {
    match took {
        t if t > Duration::from_millis(250) => Duration::ZERO,
        t if before.is_zero() => t,
        t => (before * 7 + t) / 8,
    }
}

impl Later {
    /// `drawn`: the fence of the engine's queue that says what is drawn.
    pub(super) fn new(device: &ID3D12Device, drawn: ID3D12Fence, many: u32, window: usize, size: [u32; 2], format: DXGI_FORMAT, bright: bool) -> Result<Later, String> {
        let desc = D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, Priority: D3D12_COMMAND_QUEUE_PRIORITY_HIGH.0, ..Default::default() };
        // SAFETY: a plain creation.
        let queue: ID3D12CommandQueue = unsafe { device.CreateCommandQueue(&desc) }.map_err(err("a queue for the window"))?;
        let aside = match std::env::var("LARP_FRAME_GENERATION_ASIDE").as_deref() {
            Ok("1") => true,
            // (Every other time, to compare.)
            Ok("ab") => TIMES.fetch_add(1, Relaxed) % 2 == 1,
            // (The driver's sleep is erratic with it: none for seconds, then so long that a fifth of the frames is lost. `hold.rs` does better.)
            _ => false,
        } && reflex::aside(&queue);
        let all = many + 1;
        let desc = D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: all * SLOTS as u32, ..Default::default() };
        // SAFETY: a plain creation and two plain questions.
        let (views, first, step) = unsafe {
            let views: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&desc).map_err(err("views of the pictures to show"))?;
            let first = views.GetCPUDescriptorHandleForHeapStart().ptr;
            (views, first, device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) as usize)
        };
        let one = |i: usize| -> Result<_, String> {
            let picture = texture(size, format, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET)?;
            let view = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + step * i };
            // SAFETY: a live picture, and a place in the heap that is its own.
            unsafe { device.CreateRenderTargetView(&picture, None, view) };
            Ok((picture, view))
        };
        let all = all as usize;
        let slots = (0..SLOTS).map(|slot| (0..all).map(|i| one(slot * all + i)).collect()).collect::<Result<Vec<Vec<_>>, String>>()?;
        let maker = Maker::new(many, size, format)?;
        let chain = Chain::new(device, &queue, window, size, format, 0)?;
        let mut chain = chain;
        chain.colours(bright);
        let air = Air::new(device)?;
        let books = Books { jobs: VecDeque::new(), free: (0..SLOTS).map(|slot| (slot, 0)).collect(), stop: false, failed: None };
        let shared = Arc::new(Shared { books: Mutex::new(books), bell: Condvar::new() });
        let shown = air.fence.clone();
        let (sent, frames) = channel::<(Instant, Instant, u64)>();
        let fence = drawn.clone();
        // (The thread that shows them looks too late: it sleeps until a picture's turn.)
        let watch = move || {
            for (sent, whole, until) in frames {
                // SAFETY: a live fence. (Without an event the call itself waits.)
                if unsafe { fence.SetEventOnCompletion(until, Default::default()) }.is_ok() {
                    hold::drawn(sent, whole, Instant::now());
                }
            }
        };
        let watch = std::thread::Builder::new().name("sees frames drawn".into()).spawn(watch).map_err(|e| format!("a thread for frames that are drawn: {e}"))?;
        let pictures = slots.iter().map(|slot: &Vec<_>| slot.iter().map(|(p, _): &(ID3D12Resource, _)| p.clone()).collect()).collect();
        let hands = Hands { device: device.clone(), queue, aside, chain, air, drawn, pictures, shared: shared.clone() };
        let thread = std::thread::Builder::new().name("shows pictures".into()).spawn(move || hands.work()).map_err(|e| format!("a thread for the window: {e}"))?;
        let held = hold::begins();
        tracing::info!(
            "frame generation: {}x from here on{}{}",
            many + 1,
            if aside { ", on a queue the driver counts apart" } else { "" },
            if held { ", and ticks are held for it" } else { "" }
        );
        Ok(Later { many, size, format, window, bright, maker, slots, _views: views, shown, shared, thread: Some(thread), sent: Some(sent), watch: Some(watch) })
    }

    /// A slot to draw into, once there is one; the engine's `queue` waits until its last pictures are out of it.
    pub(super) fn slot(&self, queue: &ID3D12CommandQueue) -> Result<usize, String> {
        let mut books = lock(&self.shared.books);
        loop {
            if let Some(why) = books.failed.take() {
                return Err(why);
            }
            if let Some((slot, until)) = books.free.pop_front() {
                // SAFETY: a live fence.
                unsafe { queue.Wait(&self.shown, until) }.map_err(err("a picture to draw into"))?;
                return Ok(slot);
            }
            let (more, late) = self.shared.bell.wait_timeout(books, Duration::from_secs(5)).unwrap_or_else(|e| e.into_inner());
            books = more;
            if late.timed_out() && books.free.is_empty() {
                return Err("the window does not come to the pictures it has".into());
            }
        }
    }

    /// The pictures of a slot: the generated ones, then the engine's.
    pub(super) fn pictures(&self, slot: usize) -> &[(ID3D12Resource, D3D12_CPU_DESCRIPTOR_HANDLE)] {
        &self.slots[slot]
    }

    /// The slot is not used after all.
    pub(super) fn back(&self, slot: usize) {
        lock(&self.shared.books).free.push_back((slot, 0));
    }

    /// Its pictures are on their way, drawn once the engine's queue has come to `until`: the first `generated` of them count, and the last.
    pub(super) fn show(&self, slot: usize, until: u64, generated: usize, frame: u64) {
        let began = reflex::began(frame);
        let submitted = Instant::now();
        lock(&self.shared.books).jobs.push_back(Job { slot, until, generated, frame, began, submitted });
        self.shared.bell.notify_all();
        if let (Some(since), Some(sent)) = (reflex::sent_since(), &self.sent) {
            let _ = sent.send((since, submitted, until));
        }
    }
}

impl Drop for Later {
    /// (The engine's queue is through with all of it: whoever has this waits for that before.)
    fn drop(&mut self) {
        hold::ends();
        self.sent = None;
        if let Some(watch) = self.watch.take() {
            let _ = watch.join();
        }
        lock(&self.shared.books).stop = true;
        self.shared.bell.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        tracing::info!("frame generation: off, or made anew");
    }
}

/// What the thread works with.
struct Hands {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    /// The driver knows that it is not the engine's.
    aside: bool,
    chain: Chain,
    air: Air,
    drawn: ID3D12Fence,
    pictures: Vec<Vec<ID3D12Resource>>,
    shared: Arc<Shared>,
}

impl Hands {
    fn work(mut self) {
        // SAFETY: this thread's own.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
        let (mut last, mut prev_submitted, mut every) = (None, None::<Instant>, Duration::ZERO);
        while let Some(job) = self.next() {
            // Measure true engine frame interval from submission times (immune to this thread's pacing sleep).
            every = prev_submitted.map_or(Duration::ZERO, |prev| usual(every, job.submitted.saturating_duration_since(prev)));
            prev_submitted = Some(job.submitted);
            // SAFETY: a live fence. (Without an event the call itself waits.)
            unsafe {
                if self.drawn.GetCompletedValue() < job.until {
                    let _ = self.drawn.SetEventOnCompletion(job.until, Default::default());
                }
            }
            let now = Instant::now();
            let (first, step) = times(now, last, every, job.generated);
            let real = self.pictures[job.slot].len() - 1;
            for (i, picture) in (0..job.generated).chain([real]).enumerate() {
                super::pace::sleep((first + step * i as u32).saturating_duration_since(Instant::now()));
                last = Some(Instant::now());
                if let Err(why) = self.present(job.slot, picture, job.frame) {
                    lock(&self.shared.books).failed = Some(why);
                }
                generate::showed(job.began.filter(|_| picture == real));
            }
            lock(&self.shared.books).free.push_back((job.slot, self.air.n));
            self.shared.bell.notify_all();
        }
        // (Before the window's buffers go.)
        let _ = self.air.settle(&self.queue);
    }

    fn next(&self) -> Option<Job> {
        let mut books = lock(&self.shared.books);
        loop {
            if let Some(job) = books.jobs.pop_front() {
                return Some(job);
            }
            if books.stop {
                return None;
            }
            books = self.shared.bell.wait(books).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn present(&mut self, slot: usize, picture: usize, frame: u64) -> Result<(), String> {
        let n = self.air.open(&self.device)?;
        let list = self.air.all[n].list.clone();
        // SAFETY: an open list; the window's next buffer, and a picture of its size and format that lies at home.
        unsafe {
            let (buffer, _) = &self.chain.targets[self.chain.swap.GetCurrentBackBufferIndex() as usize];
            turn(&list, &[(buffer, At::Home, At::To)]);
            list.CopyResource(buffer, &self.pictures[slot][picture]);
            turn(&list, &[(buffer, At::To, At::Home)]);
        }
        self.air.fly(n, &self.queue)?;
        if self.aside { reflex::presenting_aside(&self.queue, frame, || self.chain.present()) } else { self.chain.present() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_come_at_even_steps() {
        let ms = Duration::from_millis;
        let zero = Instant::now();
        // Frames of 20 ms: one is drawn at 100, and the last picture was shown at 90. The next two come at 100 and 110.
        assert_eq!(times(zero + ms(100), Some(zero + ms(90)), ms(20), 1), (zero + ms(100), ms(10)));
        assert_eq!(times(zero + ms(98), Some(zero + ms(90)), ms(20), 1).0, zero + Duration::from_micros(99_800));
        // It was drawn early: a little later. Late: at once.
        assert_eq!(times(zero + ms(108), Some(zero + ms(90)), ms(20), 1).0, zero + ms(108));
        // Never later than half a step.
        assert_eq!(times(zero + ms(90), Some(zero + ms(90)), ms(20), 1).0, zero + Duration::from_micros(94_500));
        assert_eq!(times(zero, None, ms(40), 3), (zero, ms(10)));
    }

    #[test]
    fn the_usual_time_follows_slowly_and_forgets_pauses() {
        let ms = Duration::from_millis;
        assert_eq!((usual(Duration::ZERO, ms(20)), usual(ms(16), ms(24)), usual(ms(20), ms(900))), (ms(20), ms(17), Duration::ZERO));
    }
}

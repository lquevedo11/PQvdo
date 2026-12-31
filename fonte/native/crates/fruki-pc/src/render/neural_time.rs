//! How long the card is at NVIDIA's neural rendering: a timestamp in front of it and one behind it, for each picture. Its lists are not among those
//! [`super::clock`] knows, and without this the log only showed that a frame was longer than what was in it.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;

use crate::d3d::err;

/// So many pictures have places of their own: many more than are ever on their way to the card, so what is read is done with.
const PLACES: u64 = 32;
/// The log has a line so soon after the model was made, and then one so often.
const FIRST: Duration = Duration::from_secs(20);
const EVERY: Duration = Duration::from_secs(120);

/// One for each model made; what is recorded holds on to it like to the model.
pub(super) struct Timer {
    heap: ID3D12QueryHeap,
    answers: ID3D12Resource,
    /// The answers, for the processor.
    seen: usize,
    /// Ticks of a millisecond.
    rate: f64,
    /// Pictures begun.
    begun: AtomicU64,
    sums: Mutex<Sums>,
}

struct Sums {
    /// Ticks in all and of the longest.
    all: u64,
    most: u64,
    pictures: u32,
    next: Instant,
}

fn lock(sums: &Mutex<Sums>) -> MutexGuard<'_, Sums> {
    sums.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Sums {
    fn new(now: Instant) -> Sums {
        Sums { all: 0, most: 0, pictures: 0, next: now + FIRST }
    }

    /// (One that never ran, or whose answers are not whole, says nothing.)
    fn add(&mut self, [from, to]: [u64; 2]) {
        if from != 0 && to > from {
            let took = to - from;
            (self.all, self.most, self.pictures) = (self.all + took, self.most.max(took), self.pictures + 1);
        }
    }

    /// The line for the log, when it is time for one.
    fn line(&mut self, rate: f64, now: Instant) -> Option<String> {
        if now < self.next || self.pictures == 0 {
            return None;
        }
        let ms = |ticks: f64| ticks / rate;
        let line = format!(
            "neural rendering: the card is at it for {:.1} ms of a real frame, the longest {:.1} ms, over {} pictures",
            ms(self.all as f64 / f64::from(self.pictures)),
            ms(self.most as f64),
            self.pictures
        );
        *self = Sums { next: now + EVERY, ..Sums::new(now) };
        Some(line)
    }
}

/// Ticks of the card's clock in a millisecond.
fn rate(device: &ID3D12Device) -> Result<f64, String> {
    static RATE: OnceLock<f64> = OnceLock::new();
    if let Some(rate) = RATE.get() {
        return Ok(*rate);
    }
    // SAFETY: a plain creation and a question.
    let ticks = unsafe {
        let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).map_err(err("a queue to ask"))?;
        queue.GetTimestampFrequency().map_err(err("the card's clock"))?
    };
    Ok(*RATE.get_or_init(|| ticks as f64 / 1000.0))
}

impl Timer {
    pub(super) fn new(device: &ID3D12Device) -> Result<Timer, String> {
        let rate = rate(device)?;
        let place = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        let desc = super::space::buffer_desc(PLACES * 16, D3D12_RESOURCE_FLAG_NONE);
        let of = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: PLACES as u32 * 2, NodeMask: 0 };
        let (mut heap, mut answers, mut seen) = (None::<ID3D12QueryHeap>, None::<ID3D12Resource>, std::ptr::null_mut());
        // SAFETY: plain creations; the descriptions live for the calls, and a buffer for reading back may stay mapped.
        unsafe {
            device.CreateQueryHeap(&of, &mut heap).map_err(err("timestamps"))?;
            device.CreateCommittedResource(&place, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut answers).map_err(err("room for timestamps"))?;
            let (heap, answers) = (heap.ok_or("no timestamps")?, answers.ok_or("no room for timestamps")?);
            answers.Map(0, None, Some(&mut seen)).map_err(err("timestamps for the processor"))?;
            std::ptr::write_bytes(seen.cast::<u8>(), 0, PLACES as usize * 16);
            Ok(Timer { heap, answers, seen: seen as usize, rate, begun: AtomicU64::new(0), sums: Mutex::new(Sums::new(Instant::now())) })
        }
    }

    /// Runs `f`, which records the work into `list`, between two timestamps.
    ///
    /// # Safety
    /// An open list for the graphics queue; this lives until it has run.
    pub(super) unsafe fn around<T>(&self, list: &ID3D12GraphicsCommandList7, f: impl FnOnce() -> T) -> T {
        let place = self.begun.fetch_add(1, Relaxed) % PLACES;
        self.read(place);
        let first = place as u32 * 2;
        // SAFETY: the caller's; the places are this picture's own.
        unsafe { list.EndQuery(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, first) };
        let done = f();
        // SAFETY: as above.
        unsafe {
            list.EndQuery(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, first + 1);
            list.ResolveQueryData(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, first, 2, &self.answers, place * 16);
        }
        done
    }

    /// Takes the answers of the picture that had this place before.
    fn read(&self, place: u64) {
        let at = (self.seen + place as usize * 16) as *mut [u64; 2];
        // SAFETY: in the buffer, which stays mapped; the list that wrote there is [`PLACES`] pictures old.
        let answers = unsafe { at.replace([0; 2]) };
        lock(&self.sums).add(answers);
    }

    /// The line for the log, now and then.
    pub(super) fn says(&self) -> Option<String> {
        lock(&self.sums).line(self.rate, Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use super::super::testgpu::{Gpu, committed};
    use super::*;

    #[test]
    fn the_log_hears_soon_and_then_now_and_then() {
        let begun = Instant::now();
        let mut s = Sums::new(begun);
        assert_eq!(s.line(1000.0, begun + EVERY), None, "nothing was measured");
        for answers in [[5_000, 25_000], [30_000, 60_000], [0, 0], [0, 9_000], [70_000, 60_000]] {
            s.add(answers);
        }
        assert_eq!(s.line(1000.0, begun + FIRST / 2), None);
        let line = s.line(1000.0, begun + FIRST).unwrap();
        assert_eq!(line, "neural rendering: the card is at it for 25.0 ms of a real frame, the longest 30.0 ms, over 2 pictures");
        s.add([1_000, 2_000]);
        assert_eq!(s.line(1000.0, begun + FIRST + EVERY / 2), None);
        assert!(s.line(1000.0, begun + FIRST + EVERY).unwrap().contains("1.0 ms of a real frame, the longest 1.0 ms, over 1 pictures"));
    }

    #[test]
    fn the_card_says_how_long_it_was_at_it() {
        let Some(gpu) = Gpu::get() else { return };
        let timer = Timer::new(&gpu.device).unwrap();
        const BYTES: u64 = 64 << 20;
        let [from, to] = [(); 2].map(|()| committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, BYTES, D3D12_RESOURCE_FLAG_NONE));
        for _ in 0..PLACES + 3 {
            // SAFETY: an open list, which has run before the timer and the buffers go.
            gpu.run(|l| unsafe { timer.around(l, || l.CopyBufferRegion(&to, 0, &from, 0, BYTES)) });
        }
        let s = lock(&timer.sums);
        // (Those whose places were used again. No card copies as much in a hundredth of a millisecond.)
        let longest = s.most as f64 / timer.rate;
        assert!(s.pictures == 3 && (0.01..1000.0).contains(&longest), "{} pictures, {longest} ms", s.pictures);
        drop(s);
        assert_eq!(gpu.complaints(), Vec::<String>::new());
    }
}

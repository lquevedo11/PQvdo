//! The recorder with a context a test makes up: the engine's memory by its offsets, stand-ins for its functions, small programs of the
//! finished programs' kind, and the card to say what came of it.
use std::collections::HashMap;
use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use super::super::bindings::tests::{COMPUTE, Data, MESH, PIXEL, TABLE, VERTEX};
use super::super::decode::{BufferView, Form};
use super::super::files::Files;
use super::super::pack::tests::pack;
use super::super::pipelines::Pipelines;
use super::super::pipelines::tests::compiled;
use super::super::records::Says;
use super::super::resources::tests as api;
use super::super::testgpu::Gpu;
use super::super::textures::{DEPTH, TARGET, UNORDERED};
use super::*;

const CONTEXT: usize = 0x4_8000;
/// Where the tests' buffers lie in the title's space.
const HIGH: u64 = 0x5_0000_0000;
const RESULTS: u64 = 0x6_0000_0000;
const ARENA: u64 = 0x2ff3_0000;
/// The root parameters of the made-up signatures: two tables, the constants, root views.
const TABLE_A: u8 = 0;
const TABLE_B: u8 = 1;
const CONSTANTS: u8 = 2;
const ROOT_SRV: u8 = 3;
const ROOT_UAV: u8 = 4;
/// Sources of words, as the binding data numbers them.
const FROM_CONSTANTS: u32 = 0;
const MASK: u32 = 6 + 0x109;
const SHIFTS: u32 = 6 + 0x10b;

/// Runs each list as soon as it is sent, and waits for it.
#[derive(Default)]
struct Ran {
    /// The engine's list each ran in front of.
    tokens: Vec<usize>,
    wasted: usize,
    /// The card is said not to be through with what was begun from then on.
    late: Option<Instant>,
}

struct AtOnce {
    gpu: Arc<Gpu>,
    ran: Arc<Mutex<Ran>>,
    open: Mutex<HashMap<usize, (ID3D12CommandAllocator, Instant)>>,
    next: AtomicUsize,
}

impl Lists for AtOnce {
    fn open(&self, compute: bool) -> Result<Open, String> {
        let kind = if compute { D3D12_COMMAND_LIST_TYPE_COMPUTE } else { D3D12_COMMAND_LIST_TYPE_DIRECT };
        // SAFETY: plain creations.
        unsafe {
            let a: ID3D12CommandAllocator = self.gpu.device.CreateCommandAllocator(kind).unwrap();
            let list: ID3D12GraphicsCommandList = self.gpu.device.CreateCommandList(0, kind, &a, None).unwrap();
            let number = self.next.fetch_add(1, Relaxed);
            self.open.lock().unwrap().insert(number, (a, Instant::now()));
            Ok(Open { list: list.cast().unwrap(), number, name: 0, marks: Vec::new(), crumbs: Vec::new() })
        }
    }
    fn send(&self, open: Open, token: usize) {
        let allocator = self.open.lock().unwrap().remove(&open.number);
        listing::ran(open.name, 0);
        self.gpu.execute(&open.list);
        drop(allocator);
        self.ran.lock().unwrap().tokens.push(token);
    }
    fn waste(&self, open: Open) {
        self.open.lock().unwrap().remove(&open.number);
        self.ran.lock().unwrap().wasted += 1;
    }
    fn still(&self, f: &mut dyn FnMut()) -> Result<(), [usize; 2]> {
        let open = self.open.lock().unwrap();
        if open.is_empty() { Ok(f()) } else { Err([open.len(), 0]) }
    }
    fn through(&self, when: Instant) -> bool {
        self.open.lock().unwrap().values().all(|(_, since)| *since > when) && self.ran.lock().unwrap().late.is_none_or(|since| since > when)
    }
}

// The engine's functions.

static TOKENS: AtomicUsize = AtomicUsize::new(0x1000);

extern "system" fn take(b: usize) {
    // SAFETY: the block of a context of these tests.
    unsafe {
        assert_eq!(get::<usize>(b + block::LIST), 0, "a list is open already");
        ((b + block::LIST) as *mut usize).write(TOKENS.fetch_add(0x10, Relaxed));
        ((b - engine::GRAPHICS_BLOCK + at::PENDING) as *mut u64).write(0xff_ffff_ffff);
    }
}
/// What a slot says of its bytes until the engine has brought them to the card.
const LATE_BYTES: u16 = 48;
extern "system" fn resolve(_: usize, _: usize, object: usize, bytes: usize) -> usize {
    assert_eq!(bytes, LATE_BYTES as usize, "the size the slot had");
    object
}
/// The pipeline's record is what the layout says (its last field here).
extern "system" fn look_up(key: *const u8, now: u8) -> usize {
    assert_eq!(now, 1, "made here, not put on the engine's list");
    // SAFETY: the key begins with the layout, one of these tests'.
    unsafe { get::<usize>(key.cast::<usize>().read() + 0x80) }
}
/// Rows of 256 bytes, the levels 4096 bytes apart.
extern "system" fn location(out: *mut [u64; 6], _: *const [u16; 3], mip: u32, _: u32, _: u32, object: usize) {
    // SAFETY: a texture object of these tests, and room for the answer.
    unsafe {
        let (width, height) = (u32::from(get::<u16>(object + 0x38)) >> mip, u32::from(get::<u16>(object + 0x3a)) >> mip);
        out.write([1, 1, 4096 * u64::from(mip), 28 | u64::from(width) << 32, u64::from(height) | 1 << 32, 256]);
    }
}
extern "system" fn address_of(object: usize) -> u64 {
    // SAFETY: a buffer object of these tests.
    unsafe { get::<u64>(object + 0x38) }
}
/// The three queries of the test lie the other way round.
extern "system" fn query(_: usize, i: u32, _: usize) -> u32 {
    2 - i
}
extern "system" fn query_ended(_: usize, room: usize, i: u32) {
    // SAFETY: the room of the arena segment in a test's context.
    unsafe { ((room) as *mut u32).write(i + 100) };
}

/// Memory of the engine's that a test puts things into, and that lives as long as the test.
struct Memory(Vec<Box<[u64]>>);

impl Memory {
    fn take(&mut self, bytes: usize) -> usize {
        self.0.push(vec![0; bytes.div_ceil(8)].into());
        self.0.last().unwrap().as_ptr() as usize
    }
    fn of<T: Copy>(&mut self, value: T) -> usize {
        let at = self.take(size_of::<T>());
        put(at, value);
        at
    }
}

fn put<T>(at: usize, value: T) {
    // SAFETY: places in memory the tests made for it.
    unsafe { (at as *mut T).write_unaligned(value) }
}

/// Everything a test needs.
struct Desk {
    gpu: Arc<Gpu>,
    r: Arc<Renderer>,
    ran: Arc<Mutex<Ran>>,
    m: Memory,
    ctx: usize,
    /// The arena's memory for the processor.
    arena: usize,
    /// The engine's persistent records.
    records: usize,
    rec: Recorder,
}

/// An API object of the engine's: the programs and the parts of its description.
struct Object {
    programs: Vec<(u8, u64)>,
    parts: Vec<(i32, Vec<u8>)>,
}

fn description(o: &Object) -> Arc<[u8]> {
    let mut d = vec![o.programs.len() as u8];
    for (stage, hash) in &o.programs {
        d.push(*stage);
        d.extend(hash.to_le_bytes());
    }
    d.push(1);
    for (kind, bytes) in &o.parts {
        d.extend(kind.to_le_bytes());
        d.extend((bytes.len() as u32).to_le_bytes());
        d.extend(bytes);
    }
    d.into()
}

fn words(w: &[u32]) -> Vec<u8> {
    w.iter().flat_map(|w| w.to_le_bytes()).collect()
}

impl Desk {
    fn new(name: &str, programs: &[(u64, u8, u8, Vec<u8>, Vec<u8>)], objects: &[Object]) -> Option<Desk> {
        let gpu = Arc::new(Gpu::get()?);
        let mut m = Memory(Vec::new());
        // (As large as the engine's: what lies in it is told from what is made for a draw by its address.)
        let records = m.take(32 * TITLE as usize);
        let nulls = m.take(8 * 8);
        // (A state with depth bounds is the second of two.)
        let states = [m.take(0x48), m.take(0x48)];
        put(states[1] + 0x44, 1u32);
        let states = m.of(states);
        let engine = Engine {
            take,
            take_async: take,
            resolve: [resolve; 4],
            pipeline: look_up,
            views: m.of(records as u64),
            views_delta: m.of(0x7000_0000_0000u64),
            nulls: [nulls, nulls + 24, nulls + 56],
            depth_states: states,
            quad_indices: m.of(0usize),
            fan_indices: 0,
            trackers: m.of(0usize),
            location,
            address_of,
            query_begins: query,
            query_ends: query,
            query_ended,
            time_ended: query_ended,
        };
        let space = Arc::new(Space::new(&gpu.device).expect("the space"));
        let arena = space.arena(ARENA, (1 << 20) + (64 << 10), 1 << 20, 1 << 20).expect("the arena");
        for address in [HIGH, RESULTS] {
            space.hold(address, 1 << 16).expect("memory");
        }
        let textures = Arc::new(Textures::new(&gpu.device).expect("textures"));
        let tables = Arc::new(space.near(WORDS + 16 * PIECE).expect("the tables' buffer"));
        let files = Files::new(&gpu.device).expect("the books");
        let views = Views::new(&gpu.device, space.clone(), textures.clone(), tables, files).expect("views");
        let descriptions: Vec<Arc<[u8]>> = objects.iter().map(description).collect();
        let programs = Programs::new(
            Pipelines::new(&gpu.device, Arc::new(pack(name, programs)), 2).expect("pipelines"),
            // (The objects are numbers from one.)
            Box::new(move |o| descriptions.get(o.checked_sub(1)?).cloned()),
            Duration::from_secs(20),
        );
        let ran = Arc::new(Mutex::new(Ran::default()));
        let lists = AtOnce { gpu: gpu.clone(), ran: ran.clone(), open: Mutex::default(), next: AtomicUsize::new(0) };
        let r = Arc::new(Renderer::new(&gpu.device, engine, space, textures, views, programs, Arc::new(lists)).expect("the renderer"));
        let ctx = m.take(CONTEXT);
        put(ctx + at::STATUS, m.take(4));
        put(ctx + at::QUAD_MASK, u64::MAX);
        let rec = Recorder::new(r.clone(), ctx, false, Arc::default()).expect("the recorder");
        Some(Desk { gpu, r, ran, m, ctx, arena, records, rec })
    }

    fn set<T>(&self, at: usize, value: T) {
        put(self.ctx + at, value);
    }
    /// The engine's setters say what changed.
    fn raise(&self, bits: u64) {
        // SAFETY: a place in the context.
        put(self.ctx + at::PENDING, unsafe { get::<u64>(self.ctx + at::PENDING) } | bits);
    }

    /// A table's layout: (slot of the context, entry) of shader views, of unordered ones, of constants.
    fn layout(&mut self, size: u16, shader: &[(u32, u32)], unordered: &[(u32, u32)], constants: &[(u32, u32)]) -> usize {
        let l = self.m.take(0x18 + 4 * 32);
        put(l + 8, size);
        put(l + 0xb, shader.len() as u8);
        put(l + 0xd, unordered.len() as u8);
        put(l + 0xf, constants.len() as u8);
        for (i, (slot, entry)) in shader.iter().chain(unordered).chain(constants).enumerate() {
            put(l + 0x18 + 4 * i, slot | entry << 16);
        }
        l
    }

    /// Binds the record of a persistent view, or of constants, to a slot of the context.
    fn bind(&mut self, kind: usize, slot: usize, record: usize) {
        let (place, field) = [(at::SHADER, engine::VIEW_RECORD), (at::UNORDERED, engine::VIEW_RECORD), (at::CONSTANT, engine::CONSTANT_RECORD)][kind];
        let object = self.m.take(0x40);
        put(object + field, record);
        self.set(place + 8 * slot, object);
        // (Every other one is bytes that still have to go to the card.)
        if let Some(sizes) = [Some(at::SHADER_LAZY), None, Some(at::CONSTANT_LAZY)][kind].filter(|_| slot % 2 == 1) {
            self.set(sizes + 2 * slot, LATE_BYTES);
        }
    }

    fn record(&self, slot: u32) -> usize {
        self.records + 32 * slot as usize
    }

    /// Constants of one draw: a record as the device writes it for the engine.
    fn constants(&mut self, slot: usize, address: u64, size: u32) {
        let record = self.m.of(constant_record(address, size));
        // SAFETY: just made.
        assert_eq!(unsafe { Views::constants_at(record as u64) }, Some((address, size)));
        self.bind(2, slot, record);
    }

    fn arena_words(&self, at: usize, w: &[u32]) {
        w.iter().enumerate().for_each(|(i, w)| put(self.arena + at + 4 * i, *w));
    }

    fn write(&self, address: u64, w: &[u32]) {
        // SAFETY: the tests' own words.
        unsafe { self.r.space.write(address, w.as_ptr().cast(), 4 * w.len() as u64) }.expect("written");
    }

    /// Ends the recorder's list (it runs at once) and reads what programs wrote.
    fn results(&mut self, count: usize) -> Vec<u32> {
        self.rec.end();
        let (buffer, at) = self.r.space.place(RESULTS).expect("the results' memory");
        let bytes = self.gpu.read_buffer(buffer, at, 4 * count as u64);
        bytes.chunks(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect()
    }

    /// (What the recorder counted in a list that is still open is not in it before [`Recorder::tell`].)
    fn count(&self, of: impl Fn(&Counts) -> &AtomicU64) -> u64 {
        of(&self.r.counts).load(Relaxed)
    }

    fn quiet(&self) {
        let mut said = self.gpu.complaints();
        // (A remark on speed: the engine says what it clears a texture to when it does.)
        said.retain(|s| !s.contains("did not pass any clear value"));
        assert!(said.is_empty(), "{}", said.join(" | "));
        assert!(self.r.whys.lock().unwrap().is_empty(), "{}", self.r.line());
    }
}

/// As the engine's device writes it ([`super::super::records`]).
fn constant_record(address: u64, size: u32) -> [u32; 8] {
    super::super::records::constants(address, size, super::super::records::NOWHERE)
}

/// How the finished programs find what a word names (`native_compute.hlsli`).
const FINDS: &str = "
    ByteAddressBuffer t_tables : register(t252, space1);
    ByteAddressBuffer t_shifts : register(t253, space1);
    uint table_at(uint word) { return (word >> 5) << 2; }
    uint entry(uint word, uint n) { return t_tables.Load(table_at(word) + 4 * n); }
    uint plain_raw(uint word, uint at) {
        bool arena = int(word) < 0;
        ByteAddressBuffer b = ResourceDescriptorHeap[arena ? 606783 : word];
        return b.Load((arena ? word << 4 : t_shifts.Load(4 * word)) + at);
    }
    uint packed_raw(uint word, uint at) {
        bool arena = int(word) < 0;
        ByteAddressBuffer b = ResourceDescriptorHeap[arena ? 606783 : word & 0xfffffff];
        return b.Load((arena ? word << 4 : (word >> 28) * 4) + at);
    }
    struct Rows { uint4 row[16]; };
";

const READS: &str = "
    cbuffer W : register(b0) { uint4 w[2]; };
    ByteAddressBuffer taken : register(t128, space1);
    cbuffer Taken : register(b128, space1) { uint4 taken_rows[1]; };
    Buffer<float4> alone : register(t0, space2);
    Buffer<float4> first : register(t1, space2);
    Buffer<float4> second : register(t2, space2);
    ByteAddressBuffer raw_alone : register(t3, space2);
    Buffer<float4> third : register(t4, space2);
    ByteAddressBuffer raw_among : register(t5, space2);
    ByteAddressBuffer theirs : register(t3, space1);
    RWByteAddressBuffer o : register(u4, space1);
    [numthreads(1, 1, 1)] void main() {
        o.Store(0, w[0].x);
        o.Store(4, raw(entry(w[0].y, 0), 4));
        o.Store(8, raw(entry(w[0].y, 1), 8));
        ConstantBuffer<Rows> c = ResourceDescriptorHeap[entry(w[0].y, 5)];
        o.Store(12, c.row[1].y);
        o.Store(16, raw(entry(w[0].z, 0), 0));
        o.Store(20, raw(entry(w[0].z, 1), 4));
        ConstantBuffer<Rows> d = ResourceDescriptorHeap[entry(w[0].z, 2)];
        o.Store(24, d.row[0].z);
        o.Store(28, taken.Load((w[1].x & 3) * 4));
        o.Store(32, taken_rows[0].w);
        o.Store(36, asuint(alone[1].x));
        o.Store(40, asuint(first[0].y));
        o.Store(44, asuint(second[0].z));
        o.Store(48, theirs.Load(4));
        o.Store(52, raw(entry(w[0].y, 6), 0));
        o.Store(56, w[1].y);
        // (Views in tables have their shifts from the top of the word down.)
        o.Store(60, raw_alone.Load((w[1].x >> 2 * (15 - 3) & 3) * 4 + 4));
        o.Store(64, raw_among.Load((w[1].x >> 2 * (15 - 5) & 3) * 4 + 4));
        o.Store(68, asuint(third[1].x));
#ifdef OWN_VIEW
        o.Store(72, raw(entry(w[0].y, 8), 0));
#endif
    }";

/// Persistent views of the tests: bytes with their shift, numbers, constants.
fn persistent(d: &Desk) {
    let bytes = |address, shift| BufferView { unordered: false, form: Form::Raw, address, count: 64, shift, stride: 1 };
    let numbers = |address| BufferView { unordered: false, form: Form::Typed { format: 2, texel: 16 }, address, count: 8, shift: 0, stride: 0 };
    assert!(d.r.views.buffer(7, &bytes(HIGH + 0x100, 4)));
    assert!(d.r.views.buffer(8, &bytes(HIGH + 0x200, 8)));
    assert!(d.r.views.buffer(9, &numbers(HIGH + 0x300)));
    assert!(d.r.views.buffer(10, &numbers(HIGH + 0x400)));
    for (slot, at) in [(20, 0x1000), (22, 0x1100)] {
        d.r.views.describe(slot, &Says::Constant { address: HIGH + at, size: 256 });
        assert!(d.r.views.is_short(slot), "constants of the card's memory have a short address");
    }
    assert!(d.r.views.buffer(21, &bytes(HIGH + 0x500, 12)));
}

/// Every way a program gets at something, in a dispatch between draws; then what a change costs. Both kinds of programs: those that find
/// a raw view's shift in a list, and those that find it in the table's word.
/// Its arguments and what its shaders read come from a dispatch without a barrier of the engine's between them.
#[test]
fn a_draw_waits_for_another_threads_pipeline_but_not_for_long() {
    use std::time::Duration;
    let asked = std::cell::Cell::new(0);
    let third = || {
        asked.set(asked.get() + 1);
        asked.get() == 3
    };
    assert!(soon(Duration::from_secs(5), third) && asked.get() == 3);
    assert!(!soon(Duration::from_millis(1), || false));
}

#[test]
fn only_the_far_windows_wait_unasked() {
    let indirect = Work::Indirect { kind: 0, address: HIGH };
    assert!(waits_for_windows(Some(0xa09d_cf11_2c93_45a7), indirect));
    assert!(!waits_for_windows(Some(0xa09d_cf11_2c93_45a7), Work::Vertices { count: 3, instances: 1, first: 0 }));
    assert!(!waits_for_windows(Some(0xa09d_cf11_2c93_45a6), indirect) && !waits_for_windows(None, indirect));
}

/// The exposure's sums wait for the dispatch that cleared them, though the engine does not say so. Nothing else waits for what it did not say.
#[test]
fn the_exposures_sums_wait_for_what_cleared_them() {
    const SUMS: u64 = 0x214c_ae4f_6e1e_f745;
    let Some(code) = compiled("cs_6_6", "[numthreads(1, 1, 1)] void main() {}") else { return };
    let programs = [0xc0de, SUMS].map(|hash| (hash, 3, 0, Data { stage: COMPUTE, ..Data::default() }.written(), code.clone()));
    let objects = [0xc0de, SUMS].map(|hash| Object { programs: vec![(5, hash)], parts: vec![] });
    let Some(mut d) = Desk::new("sums", &programs, &objects) else { return };
    // The barriers in front of the second of two dispatches of the same.
    let mut waits = |object: usize| {
        let program = d.m.take(0x130);
        put(program + 0x120, object);
        d.set(at::PROGRAM, program);
        // SAFETY: the context is as the engine leaves it before a dispatch, and this is its thread.
        unsafe { d.rec.dispatch([1, 1, 1], None) };
        let before = d.rec.tracker.counts.emitted;
        // SAFETY: as above.
        unsafe { d.rec.dispatch([1, 1, 1], None) };
        d.rec.tracker.counts.emitted - before
    };
    assert_eq!([waits(1), waits(2), waits(1)], [0, 1, 0]);
    d.rec.segment();
    d.quiet();
}

/// Each compute program that makes pieces of textures has a wait before it and one behind it, though the engine asks for neither.
#[test]
fn programs_that_make_textures_wait_and_are_waited_for() {
    let Some(code) = compiled("cs_6_6", "[numthreads(1, 1, 1)] void main() {}") else { return };
    // (The first of the list is the ground's painter, which draws.)
    let hashes = [&[0xc0de][..], &super::super::programs::MAKES_TEXTURES[1..]].concat();
    let programs: Vec<_> = hashes.iter().map(|&hash| (hash, 3, 0, Data { stage: COMPUTE, ..Data::default() }.written(), code.clone())).collect();
    let objects: Vec<_> = hashes.iter().map(|&hash| Object { programs: vec![(5, hash)], parts: vec![] }).collect();
    let Some(mut d) = Desk::new("makers", &programs, &objects) else { return };
    // The barriers in front of a dispatch.
    let mut waits = |object: usize| {
        let program = d.m.take(0x130);
        put(program + 0x120, object);
        d.set(at::PROGRAM, program);
        let before = d.rec.tracker.counts.emitted;
        // SAFETY: the context is as the engine leaves it before a dispatch, and this is its thread.
        unsafe { d.rec.dispatch([1, 1, 1], None) };
        d.rec.tracker.counts.emitted - before
    };
    // (The first one has the list's own.)
    waits(1);
    for maker in 2..=hashes.len() {
        assert_eq!([waits(maker), waits(maker), waits(1), waits(1)], [1, 1, 1, 0], "{:x}", hashes[maker - 1]);
    }
    d.rec.segment();
    d.quiet();
}

/// A copy out of a texture that shaders write into one of blocks waits for whoever packed them, and once. No other copy waits for what the engine did not say.
#[test]
fn a_copy_into_blocks_waits_for_whoever_packed_them() {
    let Some(code) = compiled("cs_6_6", "[numthreads(1, 1, 1)] void main() {}") else { return };
    let programs = [(0xc0de, 3, 0, Data { stage: COMPUTE, ..Data::default() }.written(), code)];
    let Some(mut d) = Desk::new("blocks", &programs, &[Object { programs: vec![(5, 0xc0de)], parts: vec![] }]) else { return };
    let program = d.m.take(0x130);
    put(program + 0x120, 1usize);
    d.set(at::PROGRAM, program);
    // (A texel of the first two is a block of the third.)
    let (packed, ..) = d.texture(17, UNORDERED, 1, false, 0);
    let (plain, ..) = d.texture(17, 0, 1, false, 0x9_0000_0000);
    let (blocks, ..) = d.texture(71, 0, 1, false, 0x9_1000_0000);
    // The barriers of a copy behind a dispatch, and with those of the same copy again.
    let mut waits = |to: usize, from: usize| {
        // SAFETY: the context is as the engine leaves it before a dispatch, and this is its thread.
        unsafe { d.rec.dispatch([1, 1, 1], None) };
        let before = d.rec.tracker.counts.emitted;
        let (to, from) = (d.end(0, to, [0; 2], [0; 6], 0), d.end(0, from, [0; 2], [0, 0, 0, 2, 2, 1], 0));
        [(); 2].map(|()| {
            d.copy(to, from);
            d.rec.tracker.counts.emitted - before
        })
    };
    // (The textures are made with the first copies.)
    waits(plain, packed);
    waits(blocks, packed);
    assert_eq!([waits(blocks, packed), waits(plain, packed), waits(blocks, plain)], [[1, 2], [0, 1], [0, 1]]);
    d.rec.segment();
    d.quiet();
}

#[test]
fn a_dispatch_reads_everything_the_engine_bound() {
    let _listed = listing::TESTED.lock().unwrap_or_else(|e| e.into_inner());
    for (flags, raw) in [(0, "plain_raw"), (1, "packed_raw")] {
        let Some(code) = compiled("cs_6_6", &format!("#define raw {raw}\n#define OWN_VIEW\n{FINDS}{READS}")) else { return };
        if !reads(raw, flags, code) {
            return;
        }
    }
}

fn reads(name: &str, flags: u32, code: Vec<u8>) -> bool {
    let data = Data {
        stage: COMPUTE,
        // (Number, title's parameter, source, dword.)
        words: vec![
            [0, u32::from(CONSTANTS), FROM_CONSTANTS, 2],
            [1, u32::from(TABLE_A), TABLE, 0],
            [2, u32::from(TABLE_B), TABLE, 0],
            [4, 0, SHIFTS, 0],
            [5, u32::from(CONSTANTS), FROM_CONSTANTS, 0],
        ],
        roots: [vec![128], vec![ROOT_SRV, 252, 253, 128], vec![ROOT_UAV]],
        slot_views: vec![[u32::from(TABLE_A), 5], [u32::from(TABLE_B), 2]],
        cbvs: vec![[128, u32::from(TABLE_A), 4]],
        raw_srvs: vec![[128, u32::from(TABLE_A), 3, 0]],
        srvs: [(2, 10), (2, 10), (7, 10), (1, 11), (2, 10), (3, 11)].iter().zip(0..).map(|(&(entry, shape), n)| [n, u32::from(TABLE_A), entry, shape]).collect(),
        bundle: 2,
        flags,
        ..Data::default()
    };
    let object = Object { programs: vec![(5, 0xc0de)], parts: vec![] };
    let Some(mut d) = Desk::new(name, &[(0xc0de, 3, 0, data.written(), code)], &[object]) else { return false };
    persistent(&d);
    let floats = |f: [f32; 8]| f.map(f32::to_bits);
    d.write(HIGH + 0x100, &[0, 70, 71, 72, 73]);
    d.write(HIGH + 0x200, &[0, 0, 80, 81, 82]);
    d.write(HIGH + 0x300, &floats([0.0, 0.5, 0.0, 0.0, 9.25, 0.0, 0.0, 0.0]));
    d.write(HIGH + 0x400, &floats([0.0, 0.0, 10.5, 0.0, 0.0, 0.0, 0.0, 0.0]));
    d.write(HIGH + 0x500, &[0, 0, 0, 210, 211]);
    d.write(HIGH + 0x1000, &[200, 201]);
    d.write(HIGH + 0x1100, &[220, 221, 222]);
    // A view of a draw's own buffer, with no short address (its memory is shown in place): its cell decodes it, and the
    // table's word must use that decoding rather than decode the record again.
    crate::system::pieces::open_with(&d.gpu.device).expect("pieces of memory");
    let piece = crate::system::pieces::new(1 << 20, 0).expect("a piece of memory") as u64;
    let transient_at = piece + 0x100;
    // SAFETY: the piece is ours and is large enough.
    unsafe { std::ptr::copy_nonoverlapping([111u32, 222, 333].as_ptr().cast::<u8>(), transient_at as *mut u8, 12) };
    d.r.space.show(transient_at, 12, Wants::Always("a test's own view")).expect("shown");
    assert!(d.r.space.is_shown(transient_at));
    assert!(d.r.space.short(transient_at, 12).is_none(), "the view should need a slot of the ring");
    let own_record = d.m.of(
        super::super::records::of_object(false, Name::of(api::buffer(transient_at, 12)), None, super::super::records::NOWHERE)
            .expect("a record of the view"),
    );
    d.bind(0, 8, own_record);
    // The first table is put together for the draw, the second is a run of persistent records from number 20 on.
    let a = d.layout(9, &[(3, 1), (4, 3), (5, 2), (6, 7), (8, 8)], &[], &[(1, 0), (2, 4), (9, 5), (11, 6)]);
    let b = d.layout(3, &[(3, 0), (3, 1), (3, 2)], &[], &[]);
    let program = d.m.take(0x130);
    [0xffu8, 0xff, TABLE_A, TABLE_B].iter().enumerate().for_each(|(i, s)| put(program + 0x108 + i, *s));
    put(program + 0xe8 + 16, a);
    put(program + 0xe8 + 24, b);
    put(program + 0x10e, [CONSTANTS, 4]);
    put(program + 0x110, [ROOT_SRV, 1]);
    put(program + 0x112, [ROOT_UAV, 1]);
    put(program + 0x120, 1usize);
    d.set(at::PROGRAM, program);
    [(3, 7), (4, 8), (5, 9), (6, 10)].iter().for_each(|&(slot, record)| d.bind(0, slot, d.record(record)));
    d.arena_words(0x40, &[11, 12, 13, 14]);
    d.arena_words(0x100, &[0, 0, 0, 42]);
    d.arena_words(0x200, &[0, 0, 0, 0, 0, 52]);
    d.constants(1, ARENA + 0x40, 16);
    // (The engine's own code names the arena by the processor's address in places.)
    d.constants(2, d.arena as u64 + 0x100, 16);
    d.constants(9, ARENA + 0x200, 64);
    let (ready, constants, shader, unordered) = Pipe::Compute.values();
    d.set(ready + 24, d.record(20) as u64 + 0x7000_0000_0000);
    d.set(constants, [1u32, 2, 1234, 4]);
    d.set(shader, HIGH + 0x204);
    d.set(unordered, RESULTS);

    let transient_before = d.r.views.transient_count();
    // SAFETY: the context is as the engine leaves it before a dispatch, and this is its thread.
    unsafe { d.rec.dispatch([1, 1, 1], None) };
    // (Nothing is bound to the slot of entry 6, and the engine has no null for it here: zero.)
    let mut want = [1234, 12, 72, 52, 200, 211, 222, 80, 42, 9.25f32.to_bits(), 0.5f32.to_bits(), 10.5f32.to_bits(), 80, 0, 1, 71, 81, 9.25f32.to_bits(), 111];
    assert_eq!(d.results(want.len()), want);
    assert_eq!(d.r.views.transient_count(), transient_before, "a cell's decoded view is reused by the table's word");
    assert_eq!((d.ran.lock().unwrap().tokens.len(), d.count(|c| &c.lists), d.count(|c| &c.dispatches)), (1, 1, 1));

    // The same again: nothing is put together anew but what a new list has to have.
    unsafe {
        d.rec.dispatch([1, 1, 1], None);
        d.rec.tell();
        let before = [&d.r.counts.tables, &d.r.counts.table_words, &d.r.counts.runs].map(|c| c.load(Relaxed));
        d.rec.dispatch([1, 1, 1], None);
        d.rec.tell();
        assert_eq!([&d.r.counts.tables, &d.r.counts.table_words, &d.r.counts.runs].map(|c| c.load(Relaxed)), before);
        // Other constants for the next one: the table is another, and only it. (It writes where the others did, in the same list: the engine
        // says so between them, else the card may run them side by side and any of them can be the last to write.)
        d.rec.tracker.memory();
        d.arena_words(0x300, &[0, 99]);
        d.constants(1, ARENA + 0x300, 16);
        d.raise(engine::table_bits(2));
        d.set(constants + 8, 77u32);
        d.rec.dispatch([1, 1, 1], None);
        d.rec.tell();
        assert_eq!(d.count(|c| &c.tables), before[0] + 1);
    }
    (want[0], want[1]) = (77, 99);
    assert_eq!(d.results(want.len()), want);

    // A wait the engine puts into its list ends ours: what comes is another, of the same list of its.
    unsafe {
        d.rec.end();
        d.set(constants + 8, 78u32);
        d.rec.dispatch([1, 1, 1], None);
        want[0] = 78;
        assert_eq!(d.results(want.len()), want);
        let tokens = d.ran.lock().unwrap().tokens.clone();
        assert!(tokens.len() > 2 && tokens.iter().all(|t| *t == tokens[0]), "{tokens:x?}");
    }

    // The number of groups by an address of the card's: none is a dispatch of nothing.
    d.write(HIGH + 0x2000, &[0, 1, 1, 1, 1, 1]);
    let looks = crate::render::sheet::Programs::new(&d.gpu.device).unwrap();
    listing::begin(&d.gpu.device, &looks).unwrap();
    unsafe {
        d.set(constants + 8, 79u32);
        d.rec.dispatch([0; 3], Some(HIGH + 0x2000));
        assert_eq!(d.results(want.len()), want);
        d.rec.dispatch([0; 3], Some(HIGH + 0x200c));
        want[0] = 79;
        assert_eq!(d.results(want.len()), want);
    }
    // (And both are in the list of the frame, with the numbers the card used.)
    let list = listing::end().unwrap().text().unwrap();
    let mut lines: Vec<&str> = list.lines().collect();
    // (First the lists in the order they ran in: each dispatch had one to itself.)
    let ran = lines.remove(0).strip_prefix("RAN ").unwrap();
    // (What tests beside this one did meanwhile is in it as well.)
    lines.retain(|l| l.contains(&format!("dispatch at {:#x}", HIGH + 0x2000)) || l.contains(&format!("dispatch at {:#x}", HIGH + 0x200c)));
    assert_eq!(lines.len(), 2, "{list}");
    let ours: Vec<&str> = lines.iter().map(|l| l.split('.').next().unwrap()).collect();
    assert_eq!(ran.split(' ').filter(|n| ours.contains(n)).collect::<Vec<_>>(), ours);
    let bytes = d.r.bytes_at(HIGH + 0x2000, 24);
    assert!(bytes.starts_with("     0: 00000000 00000001 00000001 00000001 | 0.000000e0 1.4") && bytes.lines().count() == 2, "{bytes}");
    for (line, end) in lines.iter().zip([format!("dispatch at {:#x}", HIGH + 0x2000), format!("dispatch at {:#x}", HIGH + 0x200c)]) {
        assert!(line.contains(" cs=") && line.contains(&end), "{line}");
    }
    assert!(lines[0].ends_with(" ARGS [0, 1, 1]") && lines[1].ends_with(" ARGS [1, 1, 1]"), "{list}");
    println!("{list}");
    // Constants that begin between two multiples of 256, as in the game's files: read by their address, and from one copy both as a root
    // view and through a slot, for as long as nobody writes them.
    let between = HIGH + 0x1250;
    d.write(between, &[600, 601, 602, 603, 604, 605]);
    d.r.views.describe(23, &Says::Constant { address: between, size: 64 });
    put(d.record(23), constant_record(between, 64));
    [1, 2, 9].iter().for_each(|&slot| d.bind(2, slot, d.record(23)));
    d.raise(engine::table_bits(2));
    unsafe { d.rec.dispatch([1, 1, 1], None) };
    (want[1], want[8], want[3]) = (601, 603, 605);
    assert_eq!(d.results(want.len()), want);
    assert_eq!((d.r.kept.numbers(), d.count(|c| &c.beside)), ((1, 0, 0), 0));
    // (`results` ran the list: the next one asks again.)
    for (n, first) in [600u32, 610].into_iter().enumerate() {
        d.write(between, &[first, first + 1, first + 2, first + 3, first + 4, first + 5]);
        d.raise(engine::table_bits(2));
        unsafe { d.rec.dispatch([1, 1, 1], None) };
        (want[1], want[8], want[3]) = (first + 1, first + 3, first + 5);
        assert_eq!(d.results(want.len()), want);
        assert_eq!((d.r.kept.numbers(), d.count(|c| &c.beside)), ((1, n as u64 + 1, 0), 0));
    }
    // Constants in the title's own memory, which has no short address: a draw's own (one copy for the list), and those a record keeps.
    let own = d.m.take(3 << 16).next_multiple_of(1 << 16);
    put(own + 0x50, [700u32, 701, 702, 703, 704, 705]);
    put(own + 0x150, [800u32, 801, 802, 803, 804, 805]);
    [1, 2, 9].iter().for_each(|&slot| d.constants(slot, own as u64 + 0x50, 64));
    d.raise(engine::table_bits(2));
    unsafe { d.rec.dispatch([1, 1, 1], None) };
    (want[1], want[8], want[3]) = (701, 703, 705);
    assert_eq!(d.results(want.len()), want);
    assert_eq!((d.count(|c| &c.beside), d.count(|c| &c.beside_bytes)), (1, 64));
    put(d.record(24), constant_record(own as u64 + 0x150, 64));
    d.r.views.describe(24, &Says::Constant { address: own as u64 + 0x150, size: 64 });
    // (Copied with the record: what the engine does there afterwards belongs to another.)
    put(own + 0x150, [0u32; 6]);
    [1, 2, 9].iter().for_each(|&slot| d.bind(2, slot, d.record(24)));
    d.raise(engine::table_bits(2));
    unsafe { d.rec.dispatch([1, 1, 1], None) };
    (want[1], want[8], want[3]) = (801, 803, 805);
    assert_eq!(d.results(want.len()), want);
    assert_eq!((d.count(|c| &c.beside), d.r.kept.numbers().0), (1, 1));
    // The engine's own record for no constants, copied into a slot: nought, and nothing is said about it.
    let none = [u32::from_le_bytes(*b"vVIE"), 0x17ae, 1, 0, 0, 0, 0, 0];
    let engines = d.m.of(none);
    put(d.r.engine.nulls[2], engines);
    put(d.record(25), none);
    unsafe { d.r.views.record(25, d.record(25) as u64) };
    [1, 2, 9].iter().for_each(|&slot| d.bind(2, slot, d.record(25)));
    d.raise(engine::table_bits(2));
    unsafe { d.rec.dispatch([1, 1, 1], None) };
    (want[1], want[8], want[3]) = (0, 0, 0);
    assert_eq!(d.results(want.len()), want);
    d.rec.segment();
    d.r.frame();
    d.quiet();
    true
}

/// The same program finds its two tables at each other's slots in the same list, though neither table is another one: what was put together
/// for the first call must not answer for the second.
#[test]
fn tables_that_change_places_show_what_they_hold_now() {
    let Some(code) = compiled("cs_6_6", &format!("#define raw plain_raw\n{FINDS}{READS}")) else { return };
    let data = Data {
        stage: COMPUTE,
        words: vec![
            [0, u32::from(CONSTANTS), FROM_CONSTANTS, 2],
            [1, u32::from(TABLE_A), TABLE, 0],
            [2, u32::from(TABLE_B), TABLE, 0],
            [4, 0, SHIFTS, 0],
            [5, u32::from(CONSTANTS), FROM_CONSTANTS, 0],
        ],
        roots: [vec![128], vec![ROOT_SRV, 252, 253, 128], vec![ROOT_UAV]],
        slot_views: vec![[u32::from(TABLE_A), 5], [u32::from(TABLE_B), 2]],
        cbvs: vec![[128, u32::from(TABLE_A), 4]],
        raw_srvs: vec![[128, u32::from(TABLE_A), 3, 0]],
        srvs: [(2, 10), (2, 10), (7, 10), (1, 11), (2, 10), (3, 11)].iter().zip(0..).map(|(&(entry, shape), n)| [n, u32::from(TABLE_A), entry, shape]).collect(),
        bundle: 2,
        ..Data::default()
    };
    let object = Object { programs: vec![(5, 0xc0de)], parts: vec![] };
    let Some(mut d) = Desk::new("tables-change-places", &[(0xc0de, 3, 0, data.written(), code)], &[object]) else { return };
    persistent(&d);
    d.write(HIGH + 0x100, &[0, 70, 71, 72, 73]);
    d.write(HIGH + 0x200, &[0, 0, 80, 81, 82]);
    d.write(HIGH + 0x300, &[0, 0.5f32.to_bits(), 0, 0, 9.25f32.to_bits(), 0, 0, 0]);
    d.write(HIGH + 0x400, &[0, 0, 10.5f32.to_bits(), 0, 0, 0, 0, 0]);
    d.write(HIGH + 0x500, &[0, 0, 0, 210, 211]);
    d.write(HIGH + 0x1000, &[200, 201]);
    d.write(HIGH + 0x1100, &[220, 221, 222]);
    let a = d.layout(8, &[(3, 1), (4, 3), (5, 2), (6, 7)], &[], &[(1, 0), (2, 4), (9, 5), (11, 6)]);
    let b = d.layout(3, &[(3, 0), (3, 1), (3, 2)], &[], &[]);
    let program = d.m.take(0x130);
    [0xffu8, 0xff, TABLE_A, TABLE_B].iter().enumerate().for_each(|(i, s)| put(program + 0x108 + i, *s));
    put(program + 0xe8 + 16, a);
    put(program + 0xe8 + 24, b);
    put(program + 0x10e, [CONSTANTS, 4]);
    put(program + 0x110, [ROOT_SRV, 1]);
    put(program + 0x112, [ROOT_UAV, 1]);
    put(program + 0x120, 1usize);
    d.set(at::PROGRAM, program);
    [(3, 7), (4, 8), (5, 9), (6, 10)].iter().for_each(|&(slot, record)| d.bind(0, slot, d.record(record)));
    d.arena_words(0x40, &[11, 12, 13, 14]);
    d.arena_words(0x100, &[0, 0, 0, 42]);
    d.arena_words(0x200, &[0, 0, 0, 0, 0, 52]);
    d.constants(1, ARENA + 0x40, 16);
    d.constants(2, d.arena as u64 + 0x100, 16);
    d.constants(9, ARENA + 0x200, 64);
    let (ready, constants, shader, unordered) = Pipe::Compute.values();
    d.set(ready + 24, d.record(20) as u64 + 0x7000_0000_0000);
    d.set(constants, [1u32, 2, 1234, 4]);
    d.set(shader, HIGH + 0x204);
    d.set(unordered, RESULTS);
    // SAFETY: the context is as the engine leaves it before a dispatch, and this is its thread.
    unsafe {
        d.rec.dispatch([1, 1, 1], None);
        // Swap which root slot (0/1) names table a and table b. Layouts, ready tables and their stamps stay the same.
        put(program + 0x108 + 2, TABLE_B);
        put(program + 0x108 + 3, TABLE_A);
        d.rec.tracker.memory();
        d.rec.dispatch([1, 1, 1], None);
    }
    let same_list = d.results(18);
    // SAFETY: as above; a fresh list resolves the swapped mapping without any cached run.
    unsafe { d.rec.dispatch([1, 1, 1], None) };
    let fresh_list = d.results(18);
    assert_eq!(same_list, fresh_list, "a list goes on with what a new one would show");
    d.rec.segment();
    d.r.frame();
}

/// A program that wants nothing of its tables but their words.
fn asks_nothing() -> (Plan, StagePlan) {
    let plan = Plan { slot_entries: Vec::new(), slot_ranges: Vec::new(), system: None, stages: Vec::new(), dwords: 0 };
    let stage = StagePlan {
        stage: super::super::desc::Stage::Compute,
        words: None,
        root_srvs: Vec::new(),
        root_uavs: Vec::new(),
        root_cbvs: Vec::new(),
        cbvs: Vec::new(),
        searched: Vec::new(),
        raw_srvs: Vec::new(),
        structures: Vec::new(),
        pool: None,
        srvs: Vec::new(),
        uavs: Vec::new(),
        samplers: Vec::new(),
        halves: Vec::new(),
        half_ranges: Vec::new(),
    };
    (plan, stage)
}

#[test]
fn a_plain_table_word_reuses_the_cell_view_and_rejects_a_stale_one() {
    let Some(code) = compiled("cs_6_6", "RWByteAddressBuffer o : register(u4, space1); [numthreads(1,1,1)] void main() { o.Store(0, 0); }") else { return };
    let data = Data::of(COMPUTE).written();
    let object = Object { programs: vec![(5, 0xc0de)], parts: vec![] };
    let Some(mut d) = Desk::new("words", &[(0xc0de, 3, 0, data, code)], &[object]) else { return };
    crate::system::pieces::open_with(&d.gpu.device).expect("pieces of memory");
    let piece = crate::system::pieces::new(1 << 20, 0).expect("a piece of memory") as u64;
    let shown = |d: &mut Desk, at: u64, bytes: [u32; 3]| {
        // SAFETY: the piece is ours and is large enough.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr().cast::<u8>(), at as *mut u8, 12) };
        d.r.space.show(at, 12, Wants::Always("a test's own view")).expect("shown");
        assert!(d.r.space.short(at, 12).is_none(), "no short address");
        d.m.of(
            super::super::records::of_object(false, Name::of(api::buffer(at, 12)), None, super::super::records::NOWHERE)
                .expect("a record of the view"),
        )
    };
    let first = shown(&mut d, piece + 0x100, [111, 222, 333]) as u64;
    let second = shown(&mut d, piece + 0x200, [444, 555, 666]) as u64;
    // A table put together for the draw, with no numbered or halved entries: `words` takes its plain loop.
    d.rec.tables[1][0] = Table { run: NONE, cells: vec![Cell { record: first, known: false, ..EMPTY }], stamp: 1, ..Default::default() };
    let (plan, stage) = asks_nothing();
    let before = d.r.views.transient_count();
    // SAFETY: the table and plan are ours, and the recorder records on this thread.
    let _at = unsafe { d.rec.words(1, 0, 0, false, &plan, 0, &stage) };
    assert_ne!(d.rec.tables[1][0].cells[0].slot, NONE);
    assert_eq!(d.r.views.transient_count(), before, "the cell's decoded view is reused by the plain table word");
    // A view decoded for another record must not be taken for this one.
    let v = match unsafe { d.r.views.raw_view(first) } {
        RawView::Buffer(v) => v,
        RawView::None | RawView::Other => panic!("the record is a buffer view"),
    };
    d.rec.last_view = Some((first, v));
    let cell = Cell { record: second, slot: NONE, short: 0, va: 0, known: true };
    // SAFETY: this cell's record is valid and the recorder records on this thread.
    let slot = unsafe { d.rec.slot_of_cell(1, 0, 0, cell) };
    assert_ne!(slot, NONE);
    assert_eq!(d.r.views.transient_count(), before + 1, "a stale view is not reused");
}

/// What a dispatch reads behind the end of the one row it is given: noughts with the switch, what lies there without. A draw's table and longer views
/// keep their short addresses, and a list makes the view of a row once.
#[test]
fn a_dispatch_reads_noughts_behind_a_row() {
    const READS_BEHIND: &str = "
        cbuffer W : register(b0) { uint4 w[1]; };
        RWByteAddressBuffer o : register(u4, space1);
        [numthreads(1, 1, 1)] void main() {
            [unroll] for (uint i = 0; i < 3; i++) {
                o.Store(12 * i, raw(entry(w[0].y, i), 0));
                o.Store(12 * i + 4, raw(entry(w[0].y, i), 60));
                o.Store(12 * i + 8, raw(entry(w[0].y, i), 64));
            }
        }";
    for (flags, raw) in [(0, "plain_raw"), (1, "packed_raw")] {
        let Some(code) = compiled("cs_6_6", &format!("#define raw {raw}\n{FINDS}{READS_BEHIND}")) else { return };
        let data =
            Data { stage: COMPUTE, words: vec![[1, u32::from(TABLE_A), TABLE, 0]], roots: [vec![], vec![252, 253], vec![ROOT_UAV]], flags, ..Data::default() };
        let object = Object { programs: vec![(5, 0xc0de)], parts: vec![] };
        let Some(mut d) = Desk::new(&format!("rows {raw}"), &[(0xc0de, 3, 0, data.written(), code)], &[object]) else { return };
        // Two views of one row, and one that is longer; behind the row lies something else.
        d.arena_words(0x400, &(1..=64).collect::<Vec<u32>>());
        let records = [64, 64, 128].map(|bytes| {
            d.m.of(super::super::records::of_object(false, Name::of(api::buffer(ARENA + 0x400, bytes)), None, super::super::records::NOWHERE)
                .expect("a record of the view"))
        });
        let constants = d.m.of(constant_record(ARENA + 0x400, 64));
        records.iter().enumerate().for_each(|(slot, &record)| d.bind(0, slot, record));
        let layout = d.layout(3, &[(0, 0), (1, 1), (2, 2)], &[], &[]);
        let program = d.m.take(0x130);
        [0xffu8, 0xff, TABLE_A, 0xff].iter().enumerate().for_each(|(i, s)| put(program + 0x108 + i, *s));
        put(program + 0xe8 + 16, layout);
        put(program + 0x112, [ROOT_UAV, 1]);
        put(program + 0x120, 1usize);
        d.set(at::PROGRAM, program);
        let (_, _, _, unordered) = Pipe::Compute.values();
        d.set(unordered, RESULTS);

        // SAFETY: (all of them) the context is as the engine leaves it before a dispatch, and this is its thread.
        d.rec.bounded_rows = false;
        unsafe { d.rec.dispatch([1, 1, 1], None) };
        assert_eq!(d.results(9), [1, 16, 17, 1, 16, 17, 1, 16, 17], "without the switch: as before");
        d.rec.tell();
        assert_eq!((d.count(|c| &c.rows), d.count(|c| &c.rows_again)), (0, 0));

        d.rec.bounded_rows = true;
        unsafe { d.rec.dispatch([1, 1, 1], None) };
        let [first, second, long] = [0, 1, 2].map(|e| d.rec.tables[1][2].cells[e]);
        assert!(first.slot != NONE && first.short == 0 && first.slot == second.slot, "{first:?} {second:?}");
        assert!(long.slot == NONE && long.short != 0 && long.va == first.va && second.va == first.va, "{long:?} {first:?}");
        assert_eq!(d.results(9), [1, 16, 0, 1, 16, 0, 1, 16, 17]);
        d.rec.tell();
        assert_eq!((d.count(|c| &c.rows), d.count(|c| &c.rows_again)), (1, 1));
        // (The next list makes its own.)
        unsafe { d.rec.dispatch([1, 1, 1], None) };
        assert_eq!(d.results(9), [1, 16, 0, 1, 16, 0, 1, 16, 17]);
        d.rec.tell();
        assert_eq!((d.count(|c| &c.rows), d.count(|c| &c.rows_again)), (2, 2));

        // The address of the row is asked for before the words are made, as for a root view: one view does for both tables all the same. (A new list
        // begins with no rows.)
        d.rec.rows.clear();
        let (plan, stage) = asks_nothing();
        for i in 0..2 {
            d.rec.tables[1][i] = Table { run: NONE, cells: vec![Cell { record: records[i] as u64, known: false, ..EMPTY }], stamp: 1, ..Default::default() };
            assert_eq!(unsafe { d.rec.bytes_of(1, i, 0) }, first.va);
        }
        let [one, two] = [0, 1].map(|i| {
            unsafe { d.rec.words(1, i, 0, flags != 0, &plan, 0, &stage) };
            d.rec.tables[1][i].cells[0]
        });
        assert!(one.slot != NONE && one.slot == two.slot && one.short == 0 && two.short == 0, "{one:?} {two:?}");
        d.rec.tell();
        assert_eq!((d.count(|c| &c.rows), d.count(|c| &c.rows_again)), (3, 3));

        // Draws keep the short address, and so do constants, whoever reads them.
        for (n, record) in [(0, records[0]), (0, constants), (1, constants)] {
            let c = unsafe { d.rec.look_up(record as u64, n == 1) };
            assert!(c.short != 0 && c.slot == NONE, "{n} {c:?}");
        }
        d.rec.segment();
        d.quiet();
    }
}

/// The title's memory becomes the card's own in the middle of a list: the view of the row that shows the title's is not taken again. Nor is one that shows
/// nothing.
#[test]
fn a_row_whose_memory_moved_gets_another_view() {
    let Some(mut d) = Desk::new("moved rows", &[], &[]) else { return };
    crate::system::pieces::open_with(&d.gpu.device).expect("pieces of memory");
    let row = (crate::system::pieces::new(1 << 20, 0).expect("a piece of memory") as u64).next_multiple_of(1 << 16) + (1 << 16);
    d.r.space.show(row, 64, Wants::Always("a test's own view")).expect("shown");
    let record = |d: &mut Desk, at: u64| {
        d.m.of(super::super::records::of_object(false, Name::of(api::buffer(at, 64)), None, super::super::records::NOWHERE).expect("a record of the view"))
            as u64
    };
    let (shown, nowhere) = (record(&mut d, row), record(&mut d, super::super::space::SPAN + 0x100));
    d.rec.bounded_rows = true;
    let (plan, stage) = asks_nothing();
    // Each time as a table of its own.
    let slot = |d: &mut Desk, record: u64| {
        d.rec.tables[1][0] = Table { run: NONE, cells: vec![Cell { record, known: false, ..EMPTY }], stamp: 1, ..Default::default() };
        // SAFETY: the table and plan are ours, and the recorder records on this thread.
        unsafe { d.rec.words(1, 0, 0, false, &plan, 0, &stage) };
        d.rec.tables[1][0].cells[0].slot
    };
    let (first, before) = (slot(&mut d, shown), d.r.space.va(row));
    assert_eq!((slot(&mut d, shown), d.r.views.va(first)), (first, before));
    assert_eq!(d.r.space.hold(row, 1 << 16), Ok(true));
    let moved = slot(&mut d, shown);
    assert!(moved != first && d.r.space.va(row) != before);
    assert_eq!((d.r.views.va(first), d.r.views.va(moved)), (before, d.r.space.va(row)));
    assert_eq!(slot(&mut d, shown), moved, "the new one takes the old one's place");
    let nothing = slot(&mut d, nowhere);
    assert_eq!(d.r.views.va(nothing), 0);
    assert_ne!(slot(&mut d, nowhere), nothing);
    d.rec.tell();
    assert_eq!((d.count(|c| &c.rows), d.count(|c| &c.rows_again)), (2, 2));
}

const PLACES: &str = "
    cbuffer W : register(b0) { uint4 w[1]; };
    struct I { float2 at : POSITION; float4 colour : COLOR; };
    struct O { float4 at : SV_Position; float4 colour : TEXCOORD0; };
    O main(I i) { O o; o.at = float4(i.at, asfloat(w[0].x), 1); o.colour = i.colour; return o; }";
const COLOURS: &str = "
    cbuffer W : register(b0) { uint4 w[1]; };
    float4 main(float4 at : SV_Position, float4 colour : TEXCOORD0) : SV_Target {
        #ifdef QUAD
        if ((w[0].y >> ((uint(at.x) & 1) | (uint(at.y) & 1) << 1) & 1) == 0) discard;
        #endif
        return colour + float4(asfloat(plain_raw(entry(w[0].x, 0), 0)), 0, 0, 0); }";
/// Shows the depth it is tested against.
const SHOWS_DEPTH: &str = "
    Texture2D<float> depth : register(t0, space2);
    float4 main(float4 at : SV_Position, float4 colour : TEXCOORD0) : SV_Target { return float4(depth[uint2(at.xy)].xxx, 1); }";
const READS_PICTURE: &str = "
    Texture2D<float4> picture : register(t0, space2);
    RWByteAddressBuffer o : register(u4, space1);
    [numthreads(8, 8, 1)] void main(uint2 p : SV_DispatchThreadID) {
        uint4 c = uint4(picture[p] * 255 + 0.5);
        o.Store(4 * (p.y * 8 + p.x), c.x | c.y << 8 | c.z << 16 | c.w << 24); }";
const WRITES_PICTURE: &str = "
    RWTexture2D<unorm float4> picture : register(u0, space2);
    [numthreads(8, 8, 1)] void main(uint2 p : SV_DispatchThreadID) { picture[p] = float4(p.x / 255.0, p.y / 255.0, 0, 1); }";

const RED: u32 = 0xff00_00ff;
const GREEN: u32 = 0xff00_ff00;
const BLUE: u32 = 0xffff_0000;
const MAGENTA: u32 = 0xffff_00ff;

/// A pipeline of the test: the console's topology, the pixel program, whether depth is written (else tested: at least as near as what is
/// there), whether it has bounds.
fn drawing(topology: u32, pixel: u64, writes: bool) -> Object {
    let mut inputs = words(&[2]);
    for (name, rest) in [(&b"POSITION\0"[..], [0, 16, 0, 0, 0, 0]), (b"COLOR\0", [0, 2, 1, 0, 0, 0])] {
        inputs.extend(words(&[name.len() as u32]));
        inputs.extend(name);
        inputs.extend(words(&rest));
    }
    Object {
        programs: vec![(0, 0x51), (1, pixel)],
        parts: vec![
            (10, words(&[3, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0])),
            (12, inputs),
            (14, words(&[topology])),
            (15, words(&[28, 0, 0, 0, 0, 0, 0, 0, 1])),
            (16, words(&[40])),
            (21, words(&[1, u32::from(writes), if writes { 8 } else { 7 }, 0, 0xffff, 1, 1, 1, 8, 1, 1, 1, 8, 1, 0])),
        ],
    }
}

/// Draws of every kind into one picture, read by a dispatch after a barrier of the engine's.
#[test]
fn draws_of_every_kind_make_the_picture_they_should() {
    let _listed = listing::TESTED.lock().unwrap_or_else(|e| e.into_inner());
    let _one = crate::render::rr::MEASURES.lock().unwrap_or_else(|e| e.into_inner());
    let quad = format!("#define QUAD\n{FINDS}{COLOURS}");
    let sources = [("vs_6_0", PLACES), ("ps_6_6", &format!("{FINDS}{COLOURS}")), ("ps_6_6", &quad), ("ps_6_0", SHOWS_DEPTH), ("cs_6_0", READS_PICTURE), ("cs_6_0", WRITES_PICTURE)];
    let code: Vec<_> = sources.iter().map_while(|(profile, source)| compiled(profile, source)).collect();
    let Ok([places, colours, masked, shows, picture, writes]) = <[Vec<u8>; 6]>::try_from(code) else { return };
    let table = [0, u32::from(TABLE_A), TABLE, 0];
    let system = [vec![], vec![252, 253], vec![]];
    let a = u32::from(TABLE_A);
    let programs = [
        (0x51, 1, 0, Data { words: vec![[0, u32::from(CONSTANTS), FROM_CONSTANTS, 1]], ..Data::of(VERTEX) }.written(), places),
        (0x52, 2, 0, Data { words: vec![table], roots: system.clone(), ..Data::of(PIXEL) }.written(), colours),
        (0x52, 0, 0, Data { words: vec![table, [1, 0, MASK, 0]], roots: system, ..Data::of(PIXEL) }.written(), masked),
        (0x53, 2, 0, Data { srvs: vec![[0, a, 1, 2]], ..Data::of(PIXEL) }.written(), shows),
        (0x54, 3, 0, Data { srvs: vec![[0, a, 0, 2]], roots: [vec![], vec![], vec![ROOT_UAV]], ..Data::of(COMPUTE) }.written(), picture),
        (0x55, 3, 0, Data { uavs: vec![[0, a, 1, 2]], ..Data::of(COMPUTE) }.written(), writes),
    ];
    let objects = [
        drawing(19, 0x52, true),
        drawing(32, 0x52, true),
        drawing(3, 0x52, true),
        drawing(3, 0x53, false),
        Object { programs: vec![(5, 0x54)], parts: vec![] },
        Object { programs: vec![(5, 0x55)], parts: vec![] },
    ];
    let Some(mut d) = Desk::new("draws", &programs, &objects) else { return };
    // The engine's records of pipelines: made (its sign), and the API's object.
    let pipelines: Vec<usize> = (1..=4usize)
        .map(|object| {
            let p = d.m.take(0x40);
            put(p + 0x1d, 0x80u8);
            put(p + 0x38, object);
            p
        })
        .collect();
    // Both kinds of programs have one table: constants, a texture or two.
    let of_draws = d.layout(2, &[(4, 1)], &[], &[(1, 0)]);
    let of_dispatches = d.layout(2, &[(6, 0)], &[(2, 1)], &[]);
    let layout = d.m.take(0x90);
    put(layout + 0x30, of_draws);
    put(layout + 0x50, [TABLE_A, 0xff, 0xff, 0xff]);
    put(layout + 0x56, [CONSTANTS, 2]);
    // (Looked up, the pipeline is the one for triangles.)
    put(layout + 0x80, pipelines[2]);
    d.set(at::LAYOUT, layout);
    let compute = [5usize, 6].map(|object| {
        let p = d.m.take(0x130);
        put(p + 0xe8, of_dispatches);
        put(p + 0x108, [TABLE_A, 0xff, 0xff, 0xff]);
        put(p + 0x112, [ROOT_UAV, 1]);
        put(p + 0x120, object);
        p
    });
    d.set(Pipe::Compute.values().3, RESULTS);

    // The pictures: what the draws go to, their depth, and one a dispatch writes.
    let shape = |format, flags| [3, 0, 0, 0, 8, 0, 8, 1 | 1 << 16, format, 1, 0, 0, flags, 0u32];
    let [colour, depth, other] = [(28, TARGET), (40, DEPTH), (28, UNORDERED)].map(|(format, flags)| api::plain(shape(format, flags), 0));
    let onto = d.onto(0, colour, false, None);
    let deep = d.onto(0, depth, true, None);
    // Tested only: bit 0 of the third word.
    let tested = d.onto(0, depth, true, Some([40, 3, 1, 0, 0, 0]));
    d.r.views.own(30, colour, &shape(28, TARGET), None, false);
    d.r.views.own(31, depth, &shape(40, DEPTH), Some(&[41, 4, 0x1688, 0, 0, 1, 0, 0, 0, 0]), false);
    d.r.views.own(32, other, &shape(28, UNORDERED), Some(&[28, 4, 0, 0, 0, 0, 0, 0, 0, 0]), true);
    d.r.views.own(33, other, &shape(28, UNORDERED), None, false);
    d.set(at::TARGETS, onto);
    d.set(at::TARGET_COUNT, 1u32);
    d.set(at::DEPTH, deep);
    d.set(at::VIEWPORT, [0f32, 0.0, 8.0, 8.0, 0.0, 1.0]);

    // Vertices: three corners of all of it, four of its left half, a triangle over all of it.
    let places: [[f32; 2]; 10] =
        [[-1.0, 1.0], [-1.0, -1.0], [1.0, 1.0], [-1.0, 1.0], [0.0, 1.0], [0.0, -1.0], [-1.0, -1.0], [-1.0, 1.0], [3.0, 1.0], [-1.0, -3.0]];
    let colours = |n| [f32::from(n < 3), f32::from((3..7).contains(&n)), f32::from(n >= 7), 1.0];
    d.write(HIGH, &places.concat().iter().map(|f| f.to_bits()).collect::<Vec<_>>());
    d.write(HIGH + 0x100, &(0..10).flat_map(colours).map(f32::to_bits).collect::<Vec<_>>());
    d.write(HIGH + 0x400, &[1 << 16, 2, 2 | 3 << 16]);
    d.write(HIGH + 0x500, &[8 << 16 | 7, 9]);
    let buffer = |d: &mut Desk, address: u64, count: u32, stride: u16| {
        let o = d.m.take(0x40);
        put(o + 0x38, address);
        put(o + 8, count);
        // (Some engine buffers have more in the bits above.)
        put(o + 0xc, stride | 0x3000);
        o
    };
    let (of_places, of_colours) = (buffer(&mut d, HIGH, 10, 8), buffer(&mut d, HIGH + 0x80, 288, 1));
    // A place with nothing in it: the engine moves the rest up. The colours begin 128 bytes into their buffer.
    d.set(at::VERTEX, [of_places, 0, of_colours]);
    d.set(at::VERTEX_COUNT, 3u32);
    d.set(at::VERTEX_PLACE, [8u64, 0, 0x80 << 32 | 16]);
    let quads = buffer(&mut d, HIGH + 0x400, 6, 2);
    put(d.r.engine.quad_indices, quads);
    let own = buffer(&mut d, HIGH + 0x500, 3, 2);
    d.set(at::INDEX, own);
    d.arena_words(0x40, &[0f32.to_bits()]);
    d.arena_words(0x80, &[1f32.to_bits()]);
    d.constants(1, ARENA + 0x40, 16);
    d.bind(0, 4, d.record(31));
    let constants = Pipe::Graphics.values().1;
    let rows = |d: &Desk, from: i32, to: i32| d.set(at::SCISSOR, [0, from, 8, to - from]);

    // SAFETY: the context is as the engine leaves it before each draw, and this is its thread.
    unsafe {
        d.set(constants, [0u32, 0.6f32.to_bits()]);
        // All of it red, by three corners; wider than the viewport, as passes leave it that want no scissor.
        d.set(at::SCISSOR, [0i32, 0, 16384, 16384]);
        d.set(at::PIPELINE, pipelines[0]);
        d.set(at::TOPOLOGY, engine::RECTANGLES);
        d.rec.draw(Work::Vertices { count: 3, instances: 1, first: 0 });
        // (Before this one and the next three the light under skin is measured, as if the draws of it had just ended: each begins a list of its own
        // in its midst, and draws the same.)
        let skin = |d: &mut Desk| d.rec.skin_was_drawn();
        skin(&mut d);
        // The left half green, by four.
        d.set(at::PIPELINE, pipelines[1]);
        d.set(at::TOPOLOGY, engine::QUADS);
        d.rec.draw(Work::Vertices { count: 4, instances: 1, first: 3 });
        // Two rows blue, by indices, with the pipeline looked up.
        d.set(at::PIPELINE, 0usize);
        d.set(at::TOPOLOGY, 4u8);
        d.raise(engine::PIPELINE);
        rows(&d, 0, 2);
        skin(&mut d);
        d.rec.draw(Work::Indices { count: 3, instances: 1, first: 0, base: 0 });
        // Two rows with other constants, by arguments of the card's.
        d.write(HIGH + 0x600, &[3, 1, 7, 0]);
        d.constants(1, ARENA + 0x80, 16);
        d.raise(engine::table_bits(0));
        rows(&d, 6, 8);
        skin(&mut d);
        d.rec.draw(Work::Indirect { kind: 0, address: HIGH + 0x600 });
        // In two more only the second pixel of each four.
        d.set(at::QUAD_MASK, 0xffff_0000u64);
        rows(&d, 4, 6);
        skin(&mut d);
        d.rec.draw(Work::Vertices { count: 3, instances: 1, first: 7 });
        // None of them: nothing to draw.
        d.set(at::QUAD_MASK, 0u64);
        d.rec.draw(Work::Vertices { count: 3, instances: 1, first: 7 });
        assert_eq!(d.count(|c| &c.masked), 1);
        d.set(at::QUAD_MASK, u64::MAX);
        // The depth there is out of these bounds: nothing.
        d.set(at::DEPTH_STATE, 1u16);
        d.set(at::DEPTH_BOUNDS, [0.75f32, 1.0]);
        rows(&d, 0, 8);
        d.rec.draw(Work::Vertices { count: 3, instances: 1, first: 7 });
        d.set(at::DEPTH_STATE, 0u16);
        // The depth on the picture where it is tested against: in the two last columns. (This one and the next are written down.)
        let looks = crate::render::sheet::Programs::new(&d.gpu.device).unwrap();
        listing::begin(&d.gpu.device, &looks).unwrap();
        d.set(at::DEPTH, tested);
        d.set(at::PIPELINE, pipelines[3]);
        d.raise(engine::PIPELINE | engine::TARGETS);
        d.set(at::SCISSOR, [6i32, 0, 2, 8]);
        d.set(constants, [0u32, 0.75f32.to_bits()]);
        d.rec.draw(Work::Vertices { count: 3, instances: 1, first: 7 });
        // Farther than what is there: nothing.
        d.set(at::SCISSOR, [0i32, 0, 8, 8]);
        d.set(constants, [0u32, 0.25f32.to_bits()]);
        d.rec.draw(Work::Vertices { count: 3, instances: 1, first: 7 });
    }
    d.rec.tell();
    assert_eq!((d.count(|c| &c.draws), d.count(|c| &c.left_out)), (8, 1), "{}", d.r.line());
    let mut want = [[0u32; 8]; 8];
    for (y, row) in want.iter_mut().enumerate() {
        for (x, p) in row.iter_mut().enumerate() {
            *p = match (x, y) {
                // (0.6 of 255.)
                (6.., _) => 0xff99_9999,
                (_, 0..2) => BLUE,
                (_, 6..) => MAGENTA,
                (_, 4..6) if x & 1 == 1 && y & 1 == 0 => MAGENTA,
                (0..4, _) => GREEN,
                _ => RED,
            };
        }
    }

    // A dispatch reads the picture: the engine says so first, by a record among its barriers.
    let barrier = |d: &mut Desk, object: usize, from: u32, to: u32| {
        let record = d.m.take(64);
        put(record + 0x10, [from, to]);
        put(record + 0x18, object);
        put(record + 0x20, [u32::MAX, 0, 0, 0, 0, 0]);
        let b = engine::GRAPHICS_BLOCK;
        d.set(b + block::GROUPS, [1u32, 1]);
        d.set(b + block::GROUPS + 8, record);
        d.set(b + block::GROUP_COUNT, 1u32);
    };
    let picture = |d: &mut Desk, slot: u32| {
        d.set(at::PROGRAM, compute[0]);
        d.bind(0, 6, d.record(slot));
        d.raise(engine::table_bits(0));
        // SAFETY: as above.
        unsafe { d.rec.dispatch([1, 1, 1], None) };
        let all = d.results(64);
        <[[u32; 8]; 8]>::try_from(all.chunks(8).map(|r| r.try_into().unwrap()).collect::<Vec<_>>()).unwrap()
    };
    barrier(&mut d, colour, 2, 6);
    let got = picture(&mut d, 30);
    assert_eq!(got, want, "{got:08x?}");
    // The list's end is written down too: what became of the draws, and what is in the textures behind them.
    let listing = listing::end().unwrap();
    // SAFETY: as above.
    assert!(unsafe { d.rec.aside(&[], |list| listing.resolve(list, &d.gpu.device)) });
    assert_eq!(d.results(1).len(), 1);
    let line = d.r.textures.of(0xb000, &[2, 0, 0, 0, 64, 0, 1, 1 | 1 << 16, 10, 1, 0, 0, UNORDERED, 0]).expect("a texture of one dimension");
    let views: ID3D12DescriptorHeap = unsafe {
        let desc = D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, NumDescriptors: 1, ..Default::default() };
        d.gpu.device.CreateDescriptorHeap(&desc).unwrap()
    };
    let at = unsafe { views.GetCPUDescriptorHandleForHeapStart() };
    assert!(crate::render::sheet::look_at(&d.gpu.device, &line, at).is_none(), "no picture of it");
    let list = listing.text().unwrap();
    println!("{list}");
    let counts: Vec<&str> = list.lines().filter_map(|l| l.split(" COUNTS ").nth(1)).collect();
    assert_eq!(counts, ["vertices 3 mesh threads 0 triangles 1 clipped 1 pixels 16", "vertices 3 mesh threads 0 triangles 1 clipped 1 pixels 0"], "{list}");
    let left = |object: usize| {
        let name = format!(" LEFT tex{}: ", d.r.textures.get(object).unwrap().id);
        list.lines().find_map(|l| l.split(&name).nth(1)).unwrap_or_else(|| panic!("{name}: {list}"))
    };
    assert!(left(colour).starts_with("least [0.0, 0.0, 0.0] greatest [1.0, 1.0, 1.0] mean "), "{list}");
    // First stand the lists in the order they ran in, those of the frame alone: here it is one.
    let ran = list.lines().next().and_then(|l| l.strip_prefix("RAN ")).unwrap();
    assert!(list.lines().skip(1).all(|l| l.starts_with(&format!("{ran}.")) || l.starts_with(&format!("{ran} LEFT "))), "{list}");

    // Another list: the target is one again without a word of the engine's, and what a dispatch wrote is read by the next.
    unsafe {
        d.set(at::DEPTH, deep);
        d.set(at::PIPELINE, pipelines[0]);
        d.set(at::TOPOLOGY, engine::RECTANGLES);
        d.raise(engine::PIPELINE | engine::TARGETS);
        d.set(at::SCISSOR, [0i32, 0, 8, 1]);
        d.rec.draw(Work::Vertices { count: 3, instances: 1, first: 0 });
        want[0] = [RED; 8];
        barrier(&mut d, colour, 2, 6);
        assert_eq!(picture(&mut d, 30), want);

        // Nothing was done with the other one so far: it takes no memory, and its views show nothing. A barrier for programs that read it
        // changes nothing of that; when some are to write it, it is there, and in the views that were written before.
        assert!(d.r.textures.get(other).is_none() && d.r.textures.get(colour).is_some());
        assert_eq!(picture(&mut d, 33), [[0; 8]; 8]);
        d.rec.first_use(other, [0xffff; 3], false);
        assert!(d.r.textures.get(other).is_none());
        println!("{}", d.r.views.line());
        d.rec.first_use(other, [0xffff; 3], true);
        assert!(d.r.textures.get(other).is_some_and(|t| t.bytes() >= 4 * 64));
        println!("{}\n{}", d.r.views.line(), d.r.textures.line());
        d.set(at::PROGRAM, compute[1]);
        d.bind(1, 2, d.record(32));
        d.raise(engine::table_bits(0));
        d.rec.dispatch([1, 1, 1], None);
        barrier(&mut d, other, 3, 6);
        let got = picture(&mut d, 33);
        assert_eq!(got, std::array::from_fn(|y| std::array::from_fn(|x| 0xff00_0000 | (y as u32) << 8 | x as u32)));
    }
    d.rec.segment();
    d.r.frame();
    d.quiet();
}

/// What goes into a list, in its order, told by a table of functions of ours in the place of the list's own.
mod told {
    use std::cell::{Cell, RefCell};
    use std::ffi::c_void;

    use super::*;

    type Theirs = windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList7_Vtbl;

    thread_local! {
        static THEIRS: Cell<*const Theirs> = const { Cell::new(std::ptr::null()) };
        static ALL: RefCell<Vec<(&'static str, usize)>> = const { RefCell::new(Vec::new()) };
    }

    macro_rules! tells {
        ($($name:ident of $($base:ident).* ($first:ident: $t:ty $(, $more:ident: $of:ty)*) $(-> $back:ty)?;)*) => {
            $(#[expect(non_snake_case, reason = "Direct3D's name")]
            unsafe extern "system" fn $name(this: *mut c_void, $first: $t $(, $more: $of)*) $(-> $back)? {
                ALL.with_borrow_mut(|all| all.push((stringify!($name), $first as usize)));
                // SAFETY: the list's own function, with what it was called with.
                unsafe { ((*THEIRS.get()).$($base.)*$name)(this, $first $(, $more)*) }
            })*

            /// Everything `list` is told from here on is written down on this thread.
            pub(super) fn follow(list: &ID3D12GraphicsCommandList7) {
                // SAFETY: an object of COM's begins with the address of its functions; ours are a copy of them, all but these, that stays.
                unsafe {
                    let place = list.as_raw().cast::<*const Theirs>();
                    THEIRS.set(*place);
                    let ours = Box::leak(Box::new(std::ptr::read(*place)));
                    $(ours.$($base.)*$name = $name;)*
                    ours.base__.base__.base__.base__.base__.base__.base__.Close = close;
                    ours.base__.base__.base__.base__.base__.base__.base__.ClearRenderTargetView = clear;
                    *place = ours;
                }
            }
        };
    }
    tells! {
        SetPipelineState of base__.base__.base__.base__.base__.base__.base__ (state: *mut c_void);
        Dispatch of base__.base__.base__.base__.base__.base__.base__ (x: u32, y: u32, z: u32);
        CopyBufferRegion of base__.base__.base__.base__.base__.base__.base__ (to: *mut c_void, at: u64, from: *mut c_void, of: u64, bytes: u64);
        BeginQuery of base__.base__.base__.base__.base__.base__.base__ (heap: *mut c_void, kind: D3D12_QUERY_TYPE, n: u32);
        EndQuery of base__.base__.base__.base__.base__.base__.base__ (heap: *mut c_void, kind: D3D12_QUERY_TYPE, n: u32);
        ExecuteIndirect of base__.base__.base__.base__.base__.base__.base__ (kind: *mut c_void, most: u32, from: *mut c_void, at: u64, count: *mut c_void, of: u64);
        DispatchMesh of base__ (x: u32, y: u32, z: u32);
        Barrier of (count: u32, groups: *const D3D12_BARRIER_GROUP);
    }
    unsafe extern "system" fn close(this: *mut c_void) -> windows::core::HRESULT {
        ALL.with_borrow_mut(|all| all.push(("Close", 0)));
        // SAFETY: as above.
        unsafe { ((*THEIRS.get()).base__.base__.base__.base__.base__.base__.base__.Close)(this) }
    }
    unsafe extern "system" fn clear(this: *mut c_void, view: D3D12_CPU_DESCRIPTOR_HANDLE, to: *const f32, count: u32, parts: *const RECT) {
        ALL.with_borrow_mut(|all| all.push(("ClearRenderTargetView", 0)));
        // SAFETY: as above.
        unsafe { ((*THEIRS.get()).base__.base__.base__.base__.base__.base__.base__.ClearRenderTargetView)(this, view, to, count, parts) }
    }

    /// What was written down, and nothing is from then on that was not asked for.
    pub(super) fn all() -> Vec<(&'static str, usize)> {
        ALL.take()
    }
}

/// One triangle over all of the picture, and its colour.
const MESHES: &str = "
    cbuffer W : register(b0) { uint4 w[1]; };
    struct O { float4 at : SV_Position; };
    [outputtopology(\"triangle\")] [numthreads(1, 1, 1)] void main(out vertices O v[3], out indices uint3 t[1]) {
        SetMeshOutputCounts(3, 1);
        for (uint n = 0; n < 3; ++n) v[n].at = float4(n == 1 ? 3 : -1, n == 2 ? 3 : -1, 0, 1);
        t[0] = uint3(0, 1, 2);
    }";
const COLOUR: &str = "cbuffer W : register(b0) { uint4 w[1]; }; float4 main() : SV_Target { return float4(w[0].x / 255.0, 0, 0, 1); }";

/// The ground's painter waits for what was done before it and not for itself. No other draw waits for what the engine did not say.
#[test]
fn the_grounds_painter_waits_for_all_but_itself() {
    const PAINTER: u64 = super::super::programs::MAKES_TEXTURES[0];
    let sources = [("ms_6_5", MESHES), ("ps_6_0", COLOUR), ("cs_6_6", "[numthreads(1, 1, 1)] void main() {}")];
    let code: Vec<_> = sources.iter().map_while(|(profile, source)| compiled(profile, source)).collect();
    let Ok([mesh, colour, nothing]) = <[Vec<u8>; 3]>::try_from(code) else { return };
    let of = |stage: u32| Data { words: vec![[0, u32::from(CONSTANTS), FROM_CONSTANTS, 0]], ..Data::of(stage) }.written();
    let programs = [
        (0x61, 4, 0, of(MESH), mesh),
        (0x62, 2, 0, of(PIXEL), colour.clone()),
        (PAINTER, 2, 0, of(PIXEL), colour),
        (0xc0de, 3, 0, Data { stage: COMPUTE, ..Data::default() }.written(), nothing),
    ];
    let draws = |pixel: u64| {
        let mut parts = drawing(3, pixel, false).parts;
        parts.retain(|(kind, _)| !matches!(kind, 12 | 14 | 16 | 21));
        Object { programs: vec![(7, 0x61), (1, pixel)], parts }
    };
    let objects = [draws(0x62), draws(PAINTER), Object { programs: vec![(5, 0xc0de)], parts: vec![] }];
    let Some(mut d) = Desk::new("painter", &programs, &objects) else { return };
    let [other, painter] = [1usize, 2].map(|object| {
        let p = d.m.take(0x40);
        put(p + 0x1d, 0x80u8);
        put(p + 0x38, object);
        p
    });
    let layout = d.m.take(0x90);
    put(layout + 0x30, d.layout(0, &[], &[], &[]));
    put(layout + 0x50, [0xffu8; 4]);
    put(layout + 0x56, [CONSTANTS, 2]);
    d.set(at::LAYOUT, layout);
    let program = d.m.take(0x130);
    put(program + 0x120, 3usize);
    d.set(at::PROGRAM, program);
    let (texture, target, _) = d.texture(28, TARGET, 1, false, 0);
    let onto = d.onto(texture, target, false, None);
    d.set(at::TARGETS, onto);
    d.set(at::TARGET_COUNT, 1u32);
    d.set(at::VIEWPORT, [0f32, 0.0, 8.0, 8.0, 0.0, 1.0]);
    d.set(at::SCISSOR, [0i32, 0, 8, 8]);
    // The barriers in front of a draw with that pipeline (none: of a dispatch).
    let mut waits = |pipeline: Option<usize>| {
        let before = d.rec.tracker.counts.emitted;
        // SAFETY: the context is as the engine leaves it before a draw or a dispatch, and this is its thread.
        unsafe {
            if let Some(pipeline) = pipeline {
                d.set(at::PIPELINE, pipeline);
                d.rec.draw(Work::Groups { count: 1 });
            } else {
                d.rec.dispatch([1, 1, 1], None);
            }
        }
        d.rec.tracker.counts.emitted - before
    };
    // (The first one has the list's own.)
    waits(Some(other));
    let all = [Some(painter), Some(painter), Some(other), Some(painter), None, Some(painter)];
    assert_eq!(all.map(&mut waits), [1, 0, 0, 1, 0, 1]);
    d.rec.segment();
    assert_eq!((d.count(|c| &c.draws), d.count(|c| &c.left_out)), (6, 0), "{}", d.r.line());
    d.quiet();
}

/// Mesh draws of a row each with a clear, a dispatch, copied bytes, a wait and a query between them, eight rows in all, the first one twice and one with
/// its numbers from the card's memory: the picture, and what the list was told.
/// `cut`: how long a list gets ([`list_cut`]). The picture, what went into the first list, and how many ran.
fn meshes(name: &str, cut: u32) -> Option<(Vec<u32>, Vec<(&'static str, usize)>, usize)> {
    let code: Vec<_> = [("ms_6_5", MESHES), ("ps_6_0", COLOUR), ("cs_6_0", READS_PICTURE)].iter().map_while(|(profile, source)| compiled(profile, source)).collect();
    let Ok([mesh, colour, picture]) = <[Vec<u8>; 3]>::try_from(code) else { return None };
    let (a, constant) = (u32::from(TABLE_A), [0, u32::from(CONSTANTS), FROM_CONSTANTS, 0]);
    let programs = [
        (0x61, 4, 0, Data { words: vec![constant], ..Data::of(MESH) }.written(), mesh),
        (0x62, 2, 0, Data { words: vec![constant], ..Data::of(PIXEL) }.written(), colour),
        (0x54, 3, 0, Data { srvs: vec![[0, a, 0, 2]], roots: [vec![], vec![], vec![ROOT_UAV]], ..Data::of(COMPUTE) }.written(), picture),
    ];
    // (No inputs, no topology, no depth.)
    let mut parts = drawing(3, 0x62, false).parts;
    parts.retain(|(kind, _)| !matches!(kind, 12 | 14 | 16 | 21));
    let objects = [Object { programs: vec![(7, 0x61), (1, 0x62)], parts }, Object { programs: vec![(5, 0x54)], parts: vec![] }];
    let mut d = Desk::new(name, &programs, &objects)?;
    let pipeline = d.m.take(0x40);
    put(pipeline + 0x1d, 0x80u8);
    put(pipeline + 0x38, 1usize);
    (d.rec.cut, d.rec.work_cut) = (cut, cut);
    let layout = d.m.take(0x90);
    put(layout + 0x30, d.layout(0, &[], &[], &[]));
    put(layout + 0x50, [0xffu8; 4]);
    put(layout + 0x56, [CONSTANTS, 2]);
    d.set(at::LAYOUT, layout);
    let of_dispatches = d.layout(1, &[(6, 0)], &[], &[]);
    let program = d.m.take(0x130);
    put(program + 0xe8, of_dispatches);
    put(program + 0x108, [TABLE_A, 0xff, 0xff, 0xff]);
    put(program + 0x112, [ROOT_UAV, 1]);
    put(program + 0x120, 2usize);
    d.set(at::PROGRAM, program);
    d.set(Pipe::Compute.values().3, RESULTS);
    let (texture, target, shape) = d.texture(28, TARGET, 1, false, 0);
    let onto = d.onto(texture, target, false, None);
    d.r.views.own(30, target, &shape, None, false);
    d.set(at::TARGETS, onto);
    d.set(at::TARGET_COUNT, 1u32);
    d.set(at::VIEWPORT, [0f32, 0.0, 8.0, 8.0, 0.0, 1.0]);
    d.set(at::PIPELINE, pipeline);
    d.bind(0, 6, d.record(30));
    let tracker = d.m.take(0x200);
    let trackers = d.m.of([tracker]);
    put(d.r.engine.trackers, trackers);
    d.write(HIGH + 0x80, &[1, 1, 1]);
    let q = d.m.take(0x70);
    put(q + 8, 16u32);
    put(q + 0x58, 0x78usize);
    // The engine says so before a program reads the target.
    let record = d.m.take(64);
    put(record + 0x10, [2u32, 6]);
    put(record + 0x18, target);
    put(record + 0x20, [u32::MAX, 0, 0, 0, 0, 0]);
    let reads = |d: &mut Desk| {
        let b = engine::GRAPHICS_BLOCK;
        d.set(b + block::GROUPS, [1u32, 1]);
        d.set(b + block::GROUPS + 8, record);
        d.set(b + block::GROUP_COUNT, 1u32);
        d.raise(engine::table_bits(0));
        // SAFETY: the context is as the engine leaves it before a dispatch, and this is its thread.
        unsafe { d.rec.dispatch([1, 1, 1], None) };
    };
    // SAFETY: the context is as the engine leaves it before each call, and this is its thread.
    unsafe {
        assert!(d.rec.begin());
        told::follow(&d.rec.list());
        for row in 0..8i32 {
            d.set(at::SCISSOR, [0i32, row, 8, 1]);
            d.set(Pipe::Graphics.values().1, [10 * (row as u32 + 1), 0]);
            if row == 6 {
                d.rec.query_begins_at(q, 0);
            }
            d.rec.draw(if row == 3 { Work::Indirect { kind: 3, address: HIGH + 0x80 } } else { Work::Groups { count: 1 } });
            match row {
                0 => {
                    d.rec.clear(1, false, false);
                    d.rec.draw(Work::Groups { count: 1 });
                }
                // A dispatch that reads what is there so far, bytes copied, a wait alone, and the end of the query.
                2 => reads(&mut d),
                4 => assert!(d.rec.begin() && d.rec.copy_bytes(HIGH + 0x40, HIGH, 16).is_ok()),
                5 => d.rec.tracker.memory(),
                6 => d.rec.query_ends_at(q, 0),
                _ => {}
            }
        }
    }
    reads(&mut d);
    let picture = d.results(64);
    d.rec.segment();
    d.rec.tell();
    assert_eq!((d.count(|c| &c.draws), d.count(|c| &c.left_out)), (9, 0), "{}", d.r.line());
    d.quiet();
    let lists = d.ran.lock().unwrap().tokens.len();
    Some((picture, told::all(), lists))
}

/// With the switch no mesh pipeline is in place when anything but a mesh draw goes into the list, also where draws wait for each other
/// ([`super::super::drain`]); without it the list is as it was. The picture is the same. (Of what goes in, those calls that [`told`] names: not a
/// texture's copy, a depth's clear, a query's answer or a ray structure.)
#[test]
fn a_mesh_pipeline_does_not_stay_behind_its_draws_with_the_switch() {
    use super::super::drain::TEST_ALL;
    // How often a pipeline that draws meshes was put in place, how often another, and what came behind such a one.
    let seen = |all: &[(&'static str, usize)]| {
        let (mut now, mut meshes) = (0, Vec::new());
        for &(what, state) in all {
            match what {
                "SetPipelineState" => now = state,
                "DispatchMesh" | "ExecuteIndirect" => meshes.push(now),
                _ => {}
            }
        }
        let (mut now, mut counts, mut behind) = (0, [0; 2], Vec::new());
        for &(what, state) in all {
            match what {
                "SetPipelineState" => (now, counts[usize::from(!meshes.contains(&state))]) = (state, counts[usize::from(!meshes.contains(&state))] + 1),
                "DispatchMesh" | "ExecuteIndirect" => {}
                other if meshes.contains(&now) && !behind.contains(&other) => behind.push(other),
                _ => {}
            }
        }
        (counts, behind)
    };
    let run = |name: &str, rests: &'static str, drained: bool| {
        mesh_rest::TEST.set(Some(rests));
        TEST_ALL.set(drained);
        let out = meshes(name, 0);
        mesh_rest::TEST.set(None);
        TEST_ALL.set(false);
        out.map(|(picture, all, lists)| {
            assert_eq!(lists, 1, "{name}");
            (picture, all)
        })
    };
    let Some((picture, usual)) = run("meshes", "0", false) else { return };
    assert_eq!(picture, (0..64).map(|n| 0xff00_0000 | 10 * (n / 8 + 1)).collect::<Vec<u32>>());
    // (The dispatches' pipeline twice, and nothing of ours beside it.)
    let (counts, behind) = seen(&usual);
    assert_eq!(counts, [2, 2], "{usual:?}");
    assert!(["ClearRenderTargetView", "Barrier", "CopyBufferRegion", "EndQuery"].iter().all(|what| behind.contains(what)), "{usual:?}");
    // Behind a clear, a dispatch, a copy, a wait and a query the mesh pipeline comes back; the plain one stands in front of those, and of the last dispatch.
    for (name, drained, counts) in [("meshes-rest", false, [6, 8]), ("meshes-rest-drained", true, [9, 11])] {
        let (same, all) = run(name, "1", drained).expect("as before");
        assert_eq!(same, picture, "{name}");
        assert_eq!(seen(&all), (counts, vec![]), "{name}: {all:?}");
    }
}

/// A list that is long enough goes on in the next one, with a mesh pipeline that may stay and with one that may not, and the picture is the same.
#[test]
fn a_long_list_goes_on_in_the_next_one() {
    for rests in ["0", "1"] {
        mesh_rest::TEST.set(Some(rests));
        let out = meshes("meshes-cut", 40);
        mesh_rest::TEST.set(None);
        let Some((picture, _, lists)) = out else { return };
        assert_eq!(picture, (0..64).map(|n| 0xff00_0000 | 10 * (n / 8 + 1)).collect::<Vec<u32>>(), "{rests}");
        assert!((4..=16).contains(&lists), "{rests}: {lists}");
    }
}

#[test]
fn lists_are_cut_on_intels_cards_alone() {
    let by_itself = [None, Some(Intel::First), Some(Intel::Second), Some(Intel::Other)].map(|card| list_cut(None, card));
    assert_eq!(by_itself, [(0, 0), (0, 256), (256, 256), (256, 256)]);
    assert_eq!([list_cut(Some(0), Some(Intel::Second)), list_cut(Some(64), None)], [(0, 0), (64, 64)]);
}

/// The engine's objects of textures and buffers.
impl Desk {
    fn texture(&mut self, format: u8, flags: u32, mips: u8, rows: bool, address: u64) -> (usize, usize, [u32; 14]) {
        let shape = [3, 0, 0, 0, 8, 0, 8, 1 | u32::from(mips) << 16, u32::from(format), 1, 0, 0, flags, 0u32];
        let api = if rows { api::buffer(address, 65536) } else { api::plain(shape, address) };
        let o = self.m.take(0x90);
        put(o + 0xe, if rows { 0x100u16 } else { 0 });
        put(o + 0x10, 0x980 | if rows { 1u16 << 3 } else { 0 });
        put(o + 0x12, 1u16);
        put(o + 0x20, api);
        put(o + 0x38, [8u16, 8, 1]);
        put(o + 0x3e, [1u8, format]);
        put(o + 0x42, mips);
        (o, api, shape)
    }
    /// A view of such an object to draw into it, as the engine's device writes it.
    fn onto(&mut self, texture: usize, object: usize, depth: bool, words: Option<[u32; 6]>) -> usize {
        let (record, v) = (self.m.take(128), self.m.take(0x28));
        // SAFETY: the room there is for one.
        unsafe { super::super::targets::write(record as u64, depth, object, words.as_ref()) };
        put(v + 8, texture);
        put(v + 0x20, record);
        v
    }
    fn bytes_object(&mut self, address: u64, count: u32, stride: u16) -> usize {
        let api = api::buffer(address, 65536);
        let o = self.m.take(0x40);
        // (Its bytes begin 16 behind the resource's.)
        put(o + 0x10, 0x40u16);
        put(o + 0x14, 16u32);
        put(o + 8, count);
        put(o + 0xc, stride);
        put(o + 0x20, api);
        put(o + 0x38, address + 16);
        o
    }
    /// One end of a copy: its object (or bytes of the processor's), the two words behind it, its box and subresource.
    fn end(&mut self, kind: i32, object: usize, words: [u64; 2], area: [u32; 6], part: u32) -> usize {
        let e = self.m.take(0x40);
        put(e, kind);
        put(e + 8, object);
        put(e + 0x10, words);
        put(e + 0x20, area);
        put(e + 0x38, part);
        e
    }
    fn copy(&mut self, to: usize, from: usize) {
        // SAFETY: ends as the engine describes them; the context's thread.
        unsafe { self.rec.copy(to, from) };
    }
    fn memory(&mut self, address: u64, count: usize) -> Vec<u32> {
        self.rec.end();
        let (buffer, at) = self.r.space.place(address).expect("memory");
        self.gpu.read_buffer(buffer, at, 4 * count as u64).chunks(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect()
    }
}

/// What the particles' program is asked to run is written down, whoever says the numbers, and it runs all of it; another program is not looked at.
#[test]
fn the_particles_groups_are_counted_and_run_as_asked() {
    // (Each group adds one to a word of its dispatch's, by its constants.)
    const ADDS: &str = "cbuffer W : register(b0) { uint4 w[1]; }; cbuffer C : register(b128, space1) { uint at; }; RWByteAddressBuffer to : register(u0, space2);
        [numthreads(1, 1, 1)] void main() { uint was; to.InterlockedAdd(at * 4, 1, was); }";
    const PARTICLES: u64 = 0x186d_e577_8eb5_55c8;
    let Some(code) = compiled("cs_6_6", ADDS) else { return };
    super::super::groups::count(true);
    for (hash, name) in [(PARTICLES, "counted"), (0xc0de, "not_counted")] {
        let a = u32::from(TABLE_A);
        let data = Data { cbvs: vec![[128, a, 0]], uavs: vec![[0, a, 1, 11]], roots: [vec![128], vec![], vec![]], shift_base: 1, ..Data::of(COMPUTE) };
        let object = Object { programs: vec![(5, hash)], parts: vec![] };
        let Some(mut d) = Desk::new(name, &[(hash, 3, 0, data.written(), code.clone())], &[object]) else { return };
        let layout = d.layout(2, &[], &[(3, 1)], &[(3, 0)]);
        let program = d.m.take(0x130);
        put(program + 0xe8, layout);
        put(program + 0x108, [TABLE_A, 0xff, 0xff, 0xff]);
        put(program + 0x120, 1usize);
        d.set(at::PROGRAM, program);
        // (The third comes to more than 2^20 together. Nobody asks a card for more on an axis than it promises here.)
        let many: [[u32; 3]; 4] = [[3, 2, 1], [0, 5, 1], [1024, 1025, 1], [7, 1, 1]];
        let words = 2 * many.len() + 1;
        let raw = [39, 1, 0, 0, words as u32, 0, 0, 0, 1, 0];
        put(d.record(30), super::super::records::of_object(true, Name::of(api::buffer(RESULTS, 4 * words as u64)), Some(&raw), super::super::records::NOWHERE).expect("a record"));
        // SAFETY: just written.
        let says = unsafe { d.r.views.read(d.record(30) as u64) }.expect("it says something");
        d.r.views.describe(30, &says);
        d.bind(1, 3, d.record(30));
        let numbers = HIGH + 0x2000;
        d.write(numbers, &many.concat());
        let mut want = vec![0u32; words];
        for n in 0..words {
            let asked = many.get(n / 2).copied().unwrap_or([1; 3]);
            d.arena_words(0x100 * n, &[n as u32]);
            d.constants(3, ARENA + 0x100 * n as u64, 16);
            d.raise(engine::table_bits(0));
            // The card's numbers first, then the same of the processor's.
            let cards = (n % 2 == 0 && n + 1 < words).then_some(numbers + 12 * (n as u64 / 2));
            // SAFETY: the context is as the engine leaves it before a dispatch, and this is its thread.
            unsafe { d.rec.dispatch(if cards.is_some() { [0; 3] } else { asked }, cards) };
            want[n] = asked.iter().product();
        }
        assert_eq!(d.results(words), want, "{hash:x}");
        d.quiet();
        d.rec.segment();
    }
    super::super::groups::count(false);
    super::super::groups::frame(u64::MAX);
    assert_eq!(
        super::super::groups::line().as_deref(),
        Some("groups asked for since the start: 186de5778eb555c8 9 dispatches (2 of nothing), 2 of too many, the most 1024 x 1025 x 1 in frame 0")
    );
}

/// The engine asks for the numbers of a dispatch as such alone. What we make of it is a wait for all memory, for any use: they can be copied and read by a
/// shader behind it too ([`super::super::groups`]).
#[test]
fn a_barrier_for_a_dispatchs_numbers_is_one_for_all_memory() {
    let mut memory = vec![0u64; block::GROUP_ROOM / 8 + 1];
    let b = memory.as_mut_ptr() as usize;
    let between = [D3D12_BARRIER_SYNC_COMPUTE_SHADING.0 as u32, D3D12_BARRIER_SYNC_EXECUTE_INDIRECT.0 as u32, D3D12_BARRIER_ACCESS_UNORDERED_ACCESS.0 as u32, D3D12_BARRIER_ACCESS_INDIRECT_ARGUMENT.0 as u32];
    let mut buffer = [0u32; 10];
    buffer[..4].copy_from_slice(&between);
    for (g, (kind, record)) in [(D3D12_BARRIER_TYPE_GLOBAL, between.as_ptr() as usize), (D3D12_BARRIER_TYPE_BUFFER, buffer.as_ptr() as usize)].into_iter().enumerate() {
        put(b + block::GROUPS + 16 * g, [kind.0 as u32, 1]);
        put(b + block::GROUPS + 16 * g + 8, record);
    }
    put(b + block::GROUP_COUNT, 2u32);
    let mut said = Vec::new();
    // SAFETY: a block of our own, as large as what is read of it, with records that live for the call.
    unsafe { waiting(b, &mut said) };
    assert_eq!(said, [Said::Memory; 2]);
}

/// Clears, copies of every kind and queries.
#[test]
fn clears_copies_and_queries_do_what_the_engine_asks() {
    let sources = [("vs_6_0", PLACES.to_owned()), ("ps_6_6", format!("{FINDS}{COLOURS}")), ("cs_6_0", READS_PICTURE.to_owned())];
    let code: Vec<_> = sources.iter().map_while(|(profile, source)| compiled(profile, source)).collect();
    let Ok([places, colours, picture]) = <[Vec<u8>; 3]>::try_from(code) else { return };
    let a = u32::from(TABLE_A);
    let programs = [
        (0x51, 1, 0, Data { words: vec![[0, u32::from(CONSTANTS), FROM_CONSTANTS, 1]], ..Data::of(VERTEX) }.written(), places),
        (0x52, 2, 0, Data { words: vec![[0, a, TABLE, 0]], roots: [vec![], vec![252, 253], vec![]], ..Data::of(PIXEL) }.written(), colours),
        (0x54, 3, 0, Data { srvs: vec![[0, a, 0, 2]], roots: [vec![], vec![], vec![ROOT_UAV]], ..Data::of(COMPUTE) }.written(), picture),
    ];
    // (Tested against the depth, which has a stencil here.)
    let mut tested = drawing(19, 0x52, false);
    tested.parts.iter_mut().filter(|p| p.0 == 16).for_each(|p| p.1 = words(&[20]));
    let objects = [tested, Object { programs: vec![(5, 0x54)], parts: vec![] }];
    let Some(mut d) = Desk::new("copies", &programs, &objects) else { return };
    const FAR: u64 = 0x7_0000_0000;
    d.r.space.hold(FAR, 6 << 20).expect("memory");

    let (colour, colour_api, colour_shape) = d.texture(28, TARGET, 1, false, 0);
    let (depth, depth_api, _) = d.texture(20, DEPTH, 1, false, 0);
    let (other, other_api, other_shape) = d.texture(28, 0, 2, false, 0x9_0000_0000);
    let (rows, ..) = d.texture(28, 0, 2, true, FAR + 65536);
    // The values the engine keeps for clears: the third of its tracker.
    let tracker = d.m.take(0x200);
    put(tracker + 0x80, 2u16);
    put(tracker + 0x84 + 0xc0, [0.2f32, 0.4, 0.6, 1.0]);
    let of_depth = d.m.take(0x200);
    put(of_depth + 0x84, 0.5f32);
    put(of_depth + 0x88, 7u8);
    let trackers = d.m.of([tracker, of_depth]);
    put(d.r.engine.trackers, trackers);
    put(depth + 0x12, 2u16);
    let (onto, deep) = (d.onto(colour, colour_api, false, None), d.onto(depth, depth_api, true, None));
    // (A view through which both planes are only tested.)
    let kept = d.onto(depth, depth_api, true, Some([20, 3, 3, 0, 0, 0]));
    d.set(at::TARGETS, [onto, 0]);
    d.set(at::TARGET_COUNT, 2u32);
    d.set(at::DEPTH, deep);
    // SAFETY: the context's thread, as all below.
    unsafe { d.rec.clear(3, true, true) };
    assert_eq!(d.count(|c| &c.clears), 1);
    // Through that one nothing is cleared: neither the depth nor the stencil the draws below are tested against.
    put(of_depth + 0x84, 1f32);
    put(of_depth + 0x88, 1u8);
    d.set(at::DEPTH, kept);
    d.raise(engine::TARGETS);
    // SAFETY: as above.
    unsafe { d.rec.clear(0, true, true) };
    assert_eq!((d.count(|c| &c.clears), d.count(|c| &c.kept)), (2, 1));
    d.set(at::DEPTH, deep);
    d.raise(engine::TARGETS);

    // The answers of the draws in front of and behind that depth, by a query object of the engine's: its answers' buffer, its heap, its
    // count and kind (how many pixels), its places with three of them in use.
    let q = d.m.take(0x70);
    let answers = api::buffer(FAR, 65536);
    let used = d.m.take(0x38);
    put(used + 0x30, 3u32);
    put(q + 8, 16u32);
    put(q + 0x40, used);
    put(q + 0x58, 0x77usize);
    put(q + 0x60, answers);
    let made = d.m.take(0x40);
    put(made + 0x1d, 0x80u8);
    put(made + 0x38, 1usize);
    let of_draws = d.layout(1, &[], &[], &[(1, 0)]);
    let layout = d.m.take(0x90);
    put(layout + 0x30, of_draws);
    put(layout + 0x50, [TABLE_A, 0xff, 0xff, 0xff]);
    put(layout + 0x56, [CONSTANTS, 2]);
    d.set(at::LAYOUT, layout);
    d.set(at::PIPELINE, made);
    d.set(at::TOPOLOGY, engine::RECTANGLES);
    d.set(at::VIEWPORT, [0f32, 0.0, 8.0, 8.0, 0.0, 1.0]);
    d.set(at::TARGET_COUNT, 1u32);
    d.write(HIGH, &[-1f32, 1.0, -1.0, -1.0, 1.0, 1.0].map(f32::to_bits));
    let corners = d.m.take(0x40);
    put(corners + 0x38, HIGH);
    put(corners + 8, 48u32);
    put(corners + 0xc, 1u16);
    d.set(at::VERTEX, [corners, corners]);
    d.set(at::VERTEX_COUNT, 2u32);
    d.set(at::VERTEX_PLACE, [8u64, 0]);
    d.arena_words(0x40, &[0]);
    d.constants(1, ARENA + 0x40, 16);
    // SAFETY: as above.
    unsafe {
        for (i, z, rows) in [(0, 0.6f32, 8), (1, 0.4, 8), (2, 0.7, 3)] {
            d.set(Pipe::Graphics.values().1, [0u32, z.to_bits()]);
            d.set(at::SCISSOR, [0i32, 0, 8, rows]);
            d.rec.begin_query(q, i);
            d.rec.draw(Work::Vertices { count: 3, instances: 1, first: 0 });
            d.rec.end_query(q, i);
            assert_eq!(get::<u32>(d.ctx + at::SEGMENT_ROOM), i + 100);
        }
        d.rec.resolve_queries(q);
    }
    assert_eq!(d.memory(FAR, 6), [24, 0, 0, 0, 64, 0], "{}", d.r.line());

    // Rows of the processor's into the target, all of it and a part.
    let first: Vec<u32> = (0..64).map(|i| 0xff00_0000 | i).collect();
    let from = d.end(1, first.as_ptr() as usize, [0, 32], [0; 6], 0);
    let to = d.end(0, colour, [0; 2], [0, 0, 0, 8, 8, 1], 0);
    d.copy(to, from);
    let patch = [0xff00_0001u32, 0xff00_0002, 0xff00_0003, 0xff00_0004];
    let (to, from) = (d.end(0, colour, [0; 2], [6, 2, 0, 8, 4, 1], 0), d.end(1, patch.as_ptr() as usize, [0, 8], [0; 6], 0));
    d.copy(to, from);
    let mut want = first.clone();
    (want[22], want[23], want[30], want[31]) = (patch[0], patch[1], patch[2], patch[3]);

    // One level of it into a texture of the files' kind (ours from then on), and a part of that beside.
    let (to, from) = (d.end(0, other, [0; 2], [0; 6], 0), d.end(0, colour, [0; 2], [0; 6], 0));
    d.copy(to, from);
    let (to, from) = (d.end(0, other, [0; 2], [1, 5, 0, 0, 0, 0], 0), d.end(0, colour, [0; 2], [4, 1, 0, 8, 3, 1], 0));
    d.copy(to, from);
    let mut there = want.clone();
    (0..2).for_each(|y| (0..4).for_each(|x| there[(5 + y) * 8 + 1 + x] = want[(1 + y) * 8 + 4 + x]));
    // Its second level from rows, then all of its levels into rows.
    let small: Vec<u32> = (0..16).map(|i| 0xff77_0000 | i).collect();
    let (to, from) = (d.end(0, other, [0; 2], [0, 0, 0, 4, 4, 1], 1), d.end(1, small.as_ptr() as usize, [0, 16], [0; 6], 0));
    d.copy(to, from);
    let (to, from) = (d.end(0, rows, [0; 2], [0; 6], u32::MAX), d.end(0, other, [0; 2], [0; 6], u32::MAX));
    d.copy(to, from);
    let said = d.memory(FAR + 65536, 2048);
    let read = |from: usize, side: usize| -> Vec<u32> { (0..side).flat_map(|y| said[from + 64 * y..from + 64 * y + side].to_vec()).collect() };
    assert_eq!(read(0, 8), there);
    assert_eq!(read(1024, 4), small);
    // From rows into the target; a program reads it there and in the other one.
    let (to, from) = (d.end(0, colour, [0; 2], [0; 6], 0), d.end(0, rows, [0; 2], [0; 6], 0));
    d.copy(to, from);
    d.r.views.own(40, colour_api, &colour_shape, None, false);
    d.r.views.own(41, other_api, &other_shape, None, false);
    let of_dispatches = d.layout(1, &[(6, 0)], &[], &[]);
    let p = d.m.take(0x130);
    put(p + 0xe8, of_dispatches);
    put(p + 0x108, [TABLE_A, 0xff, 0xff, 0xff]);
    put(p + 0x112, [ROOT_UAV, 1]);
    put(p + 0x120, 2usize);
    d.set(at::PROGRAM, p);
    d.set(Pipe::Compute.values().3, RESULTS);
    for slot in [40, 41] {
        d.bind(0, 6, d.record(slot));
        d.raise(engine::table_bits(0));
        // SAFETY: as above.
        unsafe { d.rec.dispatch([1, 1, 1], None) };
        assert_eq!(d.results(64), there, "slot {slot}");
    }
    // Between two textures alike, whole.
    let (twin, twin_api, twin_shape) = d.texture(28, TARGET, 1, false, 0);
    let (to, from) = (d.end(0, twin, [0; 2], [0; 6], u32::MAX), d.end(0, colour, [0; 2], [0; 6], u32::MAX));
    d.copy(to, from);
    d.r.views.own(42, twin_api, &twin_shape, None, false);
    d.bind(0, 6, d.record(42));
    d.raise(engine::table_bits(0));
    // SAFETY: as above.
    unsafe { d.rec.dispatch([1, 1, 1], None) };
    assert_eq!(d.results(64), there);

    // Bytes: of the processor's, few and many; between buffers, as many as said and as many as both have; one item of the engine's.
    let many: Vec<u32> = (0..5u32 << 18).map(|i| i.wrapping_mul(0x9e37_79b9)).collect();
    let (one, two) = (d.bytes_object(FAR + (1 << 17), 1 << 20, 4), d.bytes_object(HIGH + 0x1000, 8, 4));
    let (to, from) = (d.end(0, one, [0; 2], [0; 6], 0), d.end(1, many.as_ptr() as usize, [many.len() as u64 * 4, 0], [0; 6], 0));
    d.copy(to, from);
    let (to, from) = (d.end(0, one, [4, 0], [0; 6], 0), d.end(1, patch.as_ptr() as usize, [16, 0], [0; 6], 0));
    d.copy(to, from);
    let mut there = many.clone();
    there[1..5].copy_from_slice(&patch);
    assert!(d.memory(FAR + (1 << 17) + 16, many.len()) == there, "many bytes");
    for (words, bytes, count) in [([8u64, 0u64], [16u64, u64::MAX], 6), ([0, 0], [400, 8], 2)] {
        let (to, from) = (d.end(0, two, words, [0; 6], 0), d.end(0, one, bytes, [0; 6], 0));
        d.copy(to, from);
        let (to, from) = (HIGH + 0x1010 + words[0], (bytes[0] / 4) as usize);
        assert_eq!(d.memory(to, count), there[from..from + count]);
    }
    let item = d.m.take(0x58);
    put(item + 0x24, 12u32);
    put(item + 0x30, one);
    put(item + 0x50, RESULTS + 0x100);
    // SAFETY: as above.
    unsafe { d.rec.copy_item(item) };
    assert_eq!(d.memory(RESULTS + 0x100, 3), there[..3]);
    (0..=8).for_each(|_| d.r.frame());
    assert_eq!(d.count(|c| &c.copies), 13, "{}", d.r.line());
    d.rec.segment();
    d.quiet();
}

/// Frames of a loading screen go by while another thread fills a list: what that may read stays until the card is through with it.
#[test]
fn what_is_given_back_waits_for_lists_that_are_older() {
    let Some(d) = Desk::new("older", &[], &[]) else { return };
    const FAR: u64 = 0x7_0000_0000;
    const BYTES: u64 = 1 << 16;
    let r = &d.r;
    r.space.hold(FAR, BYTES).expect("memory");
    let open = r.lists.open(false).expect("a list");
    r.space.let_go(FAR, BYTES);
    let before = r.ends.all();
    (0..40).for_each(|_| r.frame());
    assert!(r.space.backed(FAR, BYTES), "memory went while there was a list that may read it");
    assert_eq!(r.ends.all(), before + 40);
    r.lists.waste(open);
    (0..8).for_each(|_| r.frame());
    assert!(!r.space.backed(FAR, BYTES), "it never goes");
    d.quiet();
}

/// The engine copies into a texture that came with a file: what it does not copy into stays. One it only copies out of stays the file's.
#[test]
fn a_texture_of_the_files_keeps_what_is_not_copied_over() {
    use super::super::handles::Loaded;
    let Some(mut d) = Desk::new("taken", &[], &[]) else { return };
    let files = d.r.views.files.clone();
    let port = files.clone();
    const FAR: u64 = 0x7_0000_0000;
    d.r.space.hold(FAR, 1 << 20).expect("memory");
    // (Row by row, as the title's own memory has it: 64 texels of four bytes and what fills a row of 256.)
    let shape = [3, 0, 0, 0, 8, 0, 8, 1 | 1 << 16, 28, 1, 0, 1, 0, 0u32];
    let texels: Vec<u32> = (0..64 * 8).map(|i| if i % 64 < 8 { 0xff00_0000 | i } else { 0 }).collect();
    let handle = port.hand_out_loaded(&Loaded { desc: shape, memory: texels.as_ptr() as usize, size: 4 * texels.len() as u64, row_prefix_len: 64 });
    files.settle();
    // (The engine's object at that name does not say how it lies in memory.)
    let (object, api, _) = d.texture(28, 0, 1, false, handle);
    let mut desc = [0u32; 16];
    (desc[0], desc[1], desc[2], desc[5], desc[10], desc[11]) = (28, 4, 0x1688, 1, handle as u32, (handle >> 32) as u32);
    d.r.views.describe(60, &Says::Placed { unordered: false, resource: shape, desc });
    let before = d.r.views.shown(60).expect("the file's");

    let (rows, ..) = d.texture(28, 0, 1, true, FAR);
    let into_rows = |d: &mut Desk| {
        let (to, from) = (d.end(0, rows, [0; 2], [0; 6], 0), d.end(0, object, [0; 2], [0; 6], 0));
        d.copy(to, from);
        let said = d.memory(FAR, 512);
        (0..8).flat_map(|y| said[64 * y..64 * y + 8].to_vec()).collect::<Vec<u32>>()
    };
    let mut want: Vec<u32> = (0..8).flat_map(|y| texels[64 * y..64 * y + 8].to_vec()).collect();
    assert_eq!(into_rows(&mut d), want);
    assert!(d.r.textures.get(api).is_none() && d.r.views.shown(60) == Some(before));

    let patch = [1u32, 2, 3, 4];
    let (to, from) = (d.end(0, object, [0; 2], [2, 3, 0, 4, 5, 1], 0), d.end(1, patch.as_ptr() as usize, [0, 8], [0; 6], 0));
    d.copy(to, from);
    (want[26], want[27], want[34], want[35]) = (1, 2, 3, 4);
    assert_eq!(into_rows(&mut d), want);
    // (Views of the handle find it by that from now on.)
    assert_eq!((d.r.textures.get(api).is_some(), d.r.textures.copied_at(handle)), (true, Some(api)));
    d.rec.segment();
    d.quiet();
}

/// The card is full: a picture that is over with lies in the PC's own memory from a frame's end on, with what is in it, and every view shows it
/// there. Once it is written again it is back on the card at that frame's end, and stays there for longer.
#[test]
fn a_picture_nobody_writes_lies_beside_a_full_card_until_it_is_written() {
    use super::super::stale::{OLD, TEST_ROOM};
    let Some(mut d) = Desk::new("beside", &[], &[]) else { return };
    let (picture, api, shape) = d.texture(28, TARGET | UNORDERED, 1, false, 0x9_0000_0000);
    let (_, depth, deep) = d.texture(20, DEPTH | UNORDERED, 1, false, 0x9_1000_0000);
    let onto = d.onto(picture, api, false, None);
    d.set(at::TARGETS, [onto, 0]);
    d.set(at::TARGET_COUNT, 1u32);
    let tracker = d.m.take(0x200);
    let trackers = d.m.of([tracker]);
    put(d.r.engine.trackers, trackers);
    let clear = |d: &mut Desk, colour: [f32; 4]| {
        put(tracker + 0x84, colour);
        // SAFETY: the context's thread, as below.
        unsafe { d.rec.clear(1, false, false) };
        d.rec.segment();
    };
    let ends = |d: &mut Desk, full: Option<u32>| {
        // SAFETY: as above.
        unsafe { d.rec.move_pictures(full) };
        d.rec.segment();
        d.r.textures.frame();
        d.r.views.frame();
    };
    // Where it lies, and its texels.
    let looks = |d: &Desk| {
        let t = d.r.textures.get(api).expect("the picture");
        let mut heap = D3D12_HEAP_PROPERTIES::default();
        // SAFETY: a plain question about a live texture.
        unsafe { t.resource.GetHeapProperties(Some(&mut heap), None) }.expect("its heap");
        let to = super::super::testgpu::committed(&d.gpu.device, D3D12_HEAP_TYPE_DEFAULT, 8 * 256, D3D12_RESOURCE_FLAG_NONE);
        d.gpu.copy_rows(&t.resource, &to, windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM, [8, 8], 256, false);
        let bytes = d.gpu.read_buffer(&to, 0, 8 * 256);
        let texels: Vec<u32> = (0..64).map(|i| u32::from_le_bytes(bytes[i / 8 * 256 + i % 8 * 4..][..4].try_into().unwrap())).collect();
        assert!(texels.iter().all(|&w| w == texels[0]), "{texels:x?}");
        assert_eq!((t.beside, d.r.views.shown(101), d.r.views.shown(102)), (heap.MemoryPoolPreference == D3D12_MEMORY_POOL_L0, Some(format!("tex{}", t.id)), Some(format!("tex{}", t.id))));
        (t.beside, texels[0])
    };
    clear(&mut d, [0.0, 1.0, 0.0, 1.0]);
    d.r.views.own(101, api, &shape, None, false);
    d.r.views.own(102, api, &shape, None, true);
    d.r.textures.of(depth, &deep).expect("a depth texture");
    let now = 40 * OLD;
    let old = |d: &Desk, frames: u32| [api, depth].map(|o| d.r.textures.get(o).expect("there").used.was(now - frames));
    // The same, and it is no part of the picture any more.
    let ago = |d: &Desk, frames: u32| {
        old(d, frames);
        [api, depth].map(|o| d.r.textures.get(o).expect("there").used.goes_first())
    };
    // One that may still be read stays, however full the card is.
    old(&d, 2 * OLD);
    ends(&mut d, Some(now));
    assert_eq!(looks(&d), (false, 0xff00_ff00));
    // With room on the card nothing goes, and nothing that was written lately.
    ago(&d, OLD);
    ends(&mut d, None);
    assert_eq!(looks(&d), (false, 0xff00_ff00));
    ago(&d, OLD - 1);
    ends(&mut d, Some(now));
    assert_eq!(looks(&d), (false, 0xff00_ff00));
    // Both go, and what they were on the card is gone when the frames are. (The log says how much of it went while the card had room yet.)
    ago(&d, OLD);
    let before = [api, depth].map(|o| Arc::downgrade(&d.r.textures.get(o).expect("there")));
    let bytes: u64 = before.iter().map(|t| t.upgrade().expect("there").bytes()).sum();
    TEST_ROOM.set(Some(true));
    ends(&mut d, Some(now));
    TEST_ROOM.set(Some(false));
    let sooner = |d: &Desk| d.r.textures.counts.switched_bytes[0].load(Relaxed);
    assert_eq!(sooner(&d), bytes);
    assert_eq!(looks(&d), (true, 0xff00_ff00), "{}", d.r.textures.line());
    assert!(d.r.textures.get(depth).is_some_and(|t| t.beside && t.twin(0).is_some()));
    assert!(d.r.textures.line().contains("; 2 with ") && d.r.textures.line().contains(" lie beside the card (2 went there, 0 came back"), "{}", d.r.textures.line());
    (0..8).for_each(|_| ends(&mut d, Some(now)));
    assert!(before.iter().all(|t| t.strong_count() == 0));
    assert!(looks(&d).0, "it stays there");
    // Written again: back at that frame's end, with what was written.
    clear(&mut d, [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(looks(&d), (true, 0xff00_00ff));
    ends(&mut d, None);
    assert_eq!(looks(&d), (false, 0xff00_00ff));
    assert!(d.r.textures.get(depth).is_some_and(|t| t.beside));
    // It stays for twice as long now.
    ago(&d, OLD);
    ends(&mut d, Some(now));
    assert!(!looks(&d).0);
    ago(&d, 2 * OLD);
    ends(&mut d, Some(now));
    assert_eq!((looks(&d), sooner(&d)), ((true, 0xff00_00ff), bytes));
    TEST_ROOM.set(None);
    d.quiet();
}

const WRITES_DEPTH: &str = "
    RWTexture2D<float> whole : register(u0, space2);
    RWTexture2D<float> corner : register(u1, space2);
    [numthreads(8, 8, 1)] void main(uint2 p : SV_DispatchThreadID) {
        whole[p] = (p.y * 8 + p.x) / 64.0;
        if (all(p < 4)) corner[p] = 0.5 + (p.y * 4 + p.x) / 64.0; }";
const READS_DEPTH: &str = "
    Texture2D<float> depth : register(t0, space2);
    RWByteAddressBuffer o : register(u4, space1);
    [numthreads(8, 8, 1)] void main(uint2 p : SV_DispatchThreadID) { o.Store(4 * (p.y * 8 + p.x), asuint(depth[p])); }";

/// Late twins (the switch): a depth texture has none until the engine says that shaders write it. From then on every view shows them: those from before,
/// those the open list has copied already, whichever thread made them, and a draw's own. A texture that is given another place begins without them again.
/// Where the card has no memory for them they lie in the PC's own until it has, and with none anywhere the texture goes on.
#[test]
fn depth_gets_its_twins_with_the_first_write() {
    use super::super::stale::{OLD, TEST_ROOM};
    use super::super::textures::{AGAIN, TEST_LATE, TEST_NO_TWINS};
    let (Some(writes), Some(reads)) = (compiled("cs_6_0", WRITES_DEPTH), compiled("cs_6_0", READS_DEPTH)) else { return };
    let a = u32::from(TABLE_A);
    let programs = [
        (0x56, 3, 0, Data { uavs: vec![[0, a, 0, 2], [1, a, 1, 2]], ..Data::of(COMPUTE) }.written(), writes),
        (0x57, 3, 0, Data { srvs: vec![[0, a, 0, 2]], roots: [vec![], vec![], vec![ROOT_UAV]], ..Data::of(COMPUTE) }.written(), reads),
    ];
    let objects = [0x56, 0x57].map(|hash| Object { programs: vec![(5, hash)], parts: vec![] });
    TEST_LATE.set(true);
    let desk = Desk::new("late-twins", &programs, &objects);
    TEST_LATE.set(false);
    let Some(mut d) = desk else { return };
    let layouts = [d.layout(2, &[], &[(2, 0), (3, 1)], &[]), d.layout(1, &[(6, 0)], &[], &[])];
    let [write, look] = [(layouts[0], 1usize), (layouts[1], 2)].map(|(layout, object)| {
        let p = d.m.take(0x130);
        put(p + 0xe8, layout);
        put(p + 0x108, [TABLE_A, 0xff, 0xff, 0xff]);
        put(p + 0x112, [ROOT_UAV, 1]);
        put(p + 0x120, object);
        p
    });
    d.set(Pipe::Compute.values().3, RESULTS);
    let run = |d: &mut Desk, program: usize| {
        d.set(at::PROGRAM, program);
        d.raise(engine::table_bits(0));
        // SAFETY: the context is as the engine leaves it before a dispatch, and this is its thread.
        unsafe { d.rec.dispatch([1, 1, 1], None) };
    };
    let writes_into = |d: &mut Desk, [whole, corner]: [u32; 2]| {
        d.bind(1, 2, d.record(whole));
        d.bind(1, 3, d.record(corner));
        run(d, write);
    };
    let texels = |d: &mut Desk, slot: u32| {
        d.bind(0, 6, d.record(slot));
        run(d, look);
        d.results(64).into_iter().map(f32::from_bits).collect::<Vec<_>>()
    };
    let written = |mip: u32| [41, 4, mip, 0, 0, 0, 0, 0, 0, 0u32];
    let read = |mip: u32| [41, 4, 0x1688, 0, mip, 1, 0, 0, 0, 0u32];
    let whole = |x: u32, y: u32| (y * 8 + x) as f32 / 64.0;
    let corner = |x: u32, y: u32, else_: f32| if x < 4 && y < 4 { 0.5 + (y * 4 + x) as f32 / 64.0 } else { else_ };
    let all = |of: &dyn Fn(u32, u32) -> f32| (0..64).map(|i| of(i % 8, i / 8)).collect::<Vec<_>>();
    // (The PC's own memory.)
    let beside = |r: &ID3D12Resource| {
        let mut heap = D3D12_HEAP_PROPERTIES::default();
        // SAFETY: a plain question about a live texture.
        unsafe { r.GetHeapProperties(Some(&mut heap), None) }.expect("its heap");
        heap.MemoryPoolPreference == D3D12_MEMORY_POOL_L0
    };
    const ALL: [u32; 6] = [u32::MAX, 0, 0, 0, 0, 0];

    // A view from before there is a texture, and one from after that: neither makes what shaders write.
    let (_, depth, shape) = d.texture(40, DEPTH | UNORDERED, 2, false, 0x9_0000_0000);
    d.r.views.own(40, depth, &shape, Some(&written(0)), true);
    let tex = d.r.textures.of(depth, &shape).expect("a depth texture");
    d.r.views.own(45, depth, &shape, Some(&written(1)), true);
    [50, 51].iter().zip(0..).for_each(|(&slot, mip)| d.r.views.own(slot, depth, &shape, Some(&read(mip)), false));
    let own = tex.bytes();
    assert!(tex.twin(0).is_none() && tex.twin_bytes != 0 && !tex.written());
    // A program runs before anybody says that it writes: the list has a copy of its views, which show nothing.
    writes_into(&mut d, [40, 45]);
    d.rec.tell();
    assert_eq!(d.count(|c| &c.runs), 1);
    // Two other threads are told at once that shaders write it: one makes the twins, and neither goes on before all views show them.
    let views = &d.r.views;
    std::thread::scope(|s| {
        for _ in 0..2 {
            s.spawn(|| {
                views.shaders_write(&tex);
                assert!(tex.twins_shown.load(Acquire));
            });
        }
    });
    assert_eq!((d.r.textures.counts.twins.load(Relaxed), tex.bytes()), (1, own + tex.twin_bytes));
    d.rec.first_use(depth, [0xffff; 3], true);
    run(&mut d, write);
    d.rec.tell();
    assert_eq!(d.count(|c| &c.runs), 2, "the copy from before is no good any more");
    d.rec.texture_barrier([3, 6], depth, ALL);
    assert_eq!(texels(&mut d, 50), all(&whole));
    assert_eq!(texels(&mut d, 51), all(&|x, y| corner(x, y, 0.0)));

    // It goes beside the card with what is in it, and without twins. They come again, there, when it is written: now each level by the other view.
    let now = 40 * OLD;
    tex.used.was(now - OLD);
    tex.used.goes_first();
    // SAFETY: the context's thread.
    unsafe { d.rec.move_pictures(Some(now)) };
    d.rec.segment();
    let moved = d.r.textures.get(depth).expect("there");
    assert!(moved.beside && moved.id != tex.id && moved.twin(0).is_none());
    assert_eq!(texels(&mut d, 50), all(&whole));
    d.rec.first_use(depth, [0xffff; 3], true);
    writes_into(&mut d, [45, 40]);
    d.rec.texture_barrier([3, 6], depth, ALL);
    assert_eq!(texels(&mut d, 50), all(&|x, y| corner(x, y, whole(x, y))));
    assert!(moved.twin(0).is_some_and(beside));

    // No memory for them anywhere: what is written is lost, nothing else happens, and they are not tried for with every barrier.
    let (_, poor, shape) = d.texture(40, DEPTH | UNORDERED, 1, false, 0x9_1000_0000);
    d.r.views.own(46, poor, &shape, Some(&written(0)), true);
    d.r.views.own(52, poor, &shape, Some(&read(0)), false);
    TEST_NO_TWINS.set(u32::MAX);
    d.rec.first_use(poor, [0xffff; 3], true);
    TEST_NO_TWINS.set(0);
    let before = texels(&mut d, 52);
    d.rec.first_use(poor, [0xffff; 3], true);
    writes_into(&mut d, [46, 46]);
    d.rec.texture_barrier([3, 6], poor, ALL);
    assert_eq!(texels(&mut d, 52), before);
    assert!(d.r.textures.get(poor).is_some_and(|t| t.twin(0).is_none() && !t.written()));
    assert_eq!(d.r.textures.counts.failed.load(Relaxed), 1);

    // A draw's own view says that the draw writes, though the engine does not. The card has no memory for them: the PC's own serves.
    let (_, last, shape) = d.texture(40, DEPTH | UNORDERED, 2, false, 0x9_2000_0000);
    let slot = d.rec.ring_slots(1);
    TEST_NO_TWINS.set(1);
    d.r.views.own(slot, last, &shape, Some(&written(0)), true);
    TEST_NO_TWINS.set(0);
    let apart = d.r.textures.get(last).expect("there");
    assert!(!apart.beside && apart.twin(0).is_some_and(beside));

    // They do their work there. Once the card has room the texture gets another place on it, with what is in it, and new twins with the next write.
    [47, 48].iter().zip(0..).for_each(|(&slot, mip)| d.r.views.own(slot, last, &shape, Some(&written(mip)), true));
    d.r.views.own(53, last, &shape, Some(&read(0)), false);
    let writes_last = |d: &mut Desk, slots: [u32; 2]| {
        d.rec.first_use(last, [0xffff; 3], true);
        writes_into(d, slots);
        d.rec.texture_barrier([3, 6], last, ALL);
    };
    writes_last(&mut d, [47, 48]);
    let later = |d: &mut Desk, room: bool| {
        (0..AGAIN).for_each(|_| _ = d.r.textures.frame());
        TEST_ROOM.set(Some(room));
        // SAFETY: the context's thread.
        unsafe { d.rec.move_pictures(None) };
        TEST_ROOM.set(None);
        d.rec.segment();
        d.r.textures.get(last).expect("there")
    };
    assert_eq!(later(&mut d, false).id, apart.id, "a full card");
    let back = later(&mut d, true);
    assert!(!back.beside && back.id != apart.id && back.twin(0).is_none());
    assert_eq!(texels(&mut d, 53), all(&whole));
    writes_last(&mut d, [48, 47]);
    assert_eq!(texels(&mut d, 53), all(&|x, y| corner(x, y, whole(x, y))));
    assert!(back.twin(0).is_some_and(|t| !beside(t)));
    assert_eq!(later(&mut d, true).id, back.id, "it stays");
    println!("{}", d.r.textures.line());
    d.rec.segment();
    d.r.frame();
    d.quiet();
}

/// What the card writes into a texture that the title lays out in plain rows is in the title's memory when the list has run, where its processor
/// reads it; so is a level of any texture for an item of the engine's.
#[test]
fn the_titles_processor_finds_what_the_card_wrote() {
    use windows::Win32::System::Memory::*;
    let Some(mut d) = Desk::new("in place", &[], &[]) else { return };
    // SAFETY: memory of our own, given back below.
    let own = unsafe { VirtualAlloc(None, 4 << 20, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as u64;
    assert_ne!(own, 0);
    // Eight rows of eight texels, so many bytes apart.
    let rows = |at: u64, pitch: u64| -> Vec<u32> {
        // SAFETY: inside that memory.
        (0..64).map(|i| unsafe { ((at + i / 8 * pitch + i % 8 * 4) as *const u32).read_volatile() }).collect()
    };
    let place = own + (1 << 20);
    let (plain, _, mut shape) = d.texture(28, TARGET, 1, false, place);
    shape[11] = 0x100;
    let api = api::plain(shape, place);
    put(plain + 0x20, api);
    let (other, ..) = d.texture(28, TARGET, 2, false, 0x9_0000_0000);
    let copied = |d: &Desk| d.r.textures.counts.rows.load(Relaxed);
    // The frame's end, on the context's thread.
    let frame = |d: &mut Desk| {
        // SAFETY: as above.
        unsafe { d.rec.rows_in_place() };
        d.rec.end();
    };
    // A buffer of the card's lay there and is gone, but its memory is not yet.
    assert_eq!(d.r.space.hold(place, 64), Ok(false), "nothing was shown there before");
    d.r.space.let_go(place, 64);
    // Cleared.
    let tracker = d.m.take(0x200);
    put(tracker + 0x84, [0f32, 1.0, 0.0, 1.0]);
    let trackers = d.m.of([tracker]);
    put(d.r.engine.trackers, trackers);
    let onto = d.onto(plain, api, false, None);
    d.set(at::TARGETS, [onto, 0]);
    d.set(at::TARGET_COUNT, 1u32);
    // SAFETY: the context's thread, as all below.
    unsafe { d.rec.clear(1, false, false) };
    d.rec.end();
    assert_eq!(copied(&d), 0, "it goes there at the frame's end");
    frame(&mut d);
    assert_eq!(copied(&d), 0, "the card has memory of its own there");
    // (Nobody writes the texture again: it goes there as soon as it can.)
    for _ in 0..8 {
        d.r.space.frame();
        frame(&mut d);
    }
    assert_eq!((rows(place, 256), copied(&d)), (vec![0xff00_ff00; 64], 1), "{}", d.r.line());
    // Copied into.
    let first: Vec<u32> = (0..64).map(|i| 0xff00_0000 | i).collect();
    let (to, from) = (d.end(0, plain, [0; 2], [0, 0, 0, 8, 8, 1], 0), d.end(1, first.as_ptr() as usize, [0, 32], [0; 6], 0));
    // (Twice in two lists: once is enough for both.)
    d.copy(to, from);
    d.rec.end();
    d.copy(to, from);
    frame(&mut d);
    assert_eq!((rows(place, 256), copied(&d)), (first.clone(), 2));
    // Only read: nothing is carried.
    let (to, from) = (d.end(0, other, [0; 2], [0; 6], 0), d.end(0, plain, [0; 2], [0; 6], 0));
    d.copy(to, from);
    frame(&mut d);
    assert_eq!(copied(&d), 2);
    // An item over a texture in tiles: its second level, four by four, in rows of 512 bytes. (What it had before stays the title's.)
    let small: Vec<u32> = (0..16).map(|i| 0xff77_0000 | i).collect();
    let (to, from) = (d.end(0, other, [0; 2], [0, 0, 0, 4, 4, 1], 1), d.end(1, small.as_ptr() as usize, [0, 16], [0; 6], 0));
    d.copy(to, from);
    let (item, block) = (d.m.take(0x60), own + (2 << 20) + 16);
    put(item + 0x18, block.next_multiple_of(512));
    put(item + 0x24, 2048u32);
    put(item + 0x30, other);
    put(item + 0x40, [1u32, 0]);
    put(item + 0x50, block);
    put(item + 0x58, 512u32);
    // SAFETY: as above.
    unsafe { d.rec.copy_item(item) };
    d.rec.end();
    let read = rows(block.next_multiple_of(512), 512);
    assert_eq!((0..4).flat_map(|y| read[8 * y..8 * y + 4].to_vec()).collect::<Vec<_>>(), small);
    assert_eq!(copied(&d), 3);
    // One nothing was drawn into so far leaves what is there.
    let (never, ..) = d.texture(28, TARGET, 1, false, 0x9_1000_0000);
    put(item + 0x30, never);
    put(item + 0x40, [0u32, 0]);
    // SAFETY: as above.
    unsafe { d.rec.copy_item(item) };
    d.rec.end();
    assert_eq!((rows(block.next_multiple_of(512), 512), copied(&d)), (read, 3));
    // A buffer of the card's in the same 64 KiB as those rows lies in the title's memory, for as long as the engine has the texture.
    let beside = place + (12 << 10);
    assert_eq!(d.r.space.hold(beside, 64), Ok(false));
    d.r.space.let_go(beside, 64);
    d.r.textures.let_go(api, place);
    assert_eq!(d.r.space.hold(beside, 64), Ok(true));
    d.rec.segment();
    d.quiet();
    drop(d);
    // SAFETY: our own allocation, which nothing uses any more.
    unsafe { VirtualFree(own as *mut _, 0, MEM_RELEASE) }.expect("freed");
}

/// What Ray Reconstruction finds of the frames before may be given up by then: it stays for as long as the card reads it.
#[test]
fn a_texture_that_was_given_up_stays_while_a_list_of_ours_reads_it() {
    let Some(mut d) = Desk::new("reads", &[], &[]) else { return };
    let shape = [3, 0, 0, 0, 64, 0, 64, 1 | 1 << 16, 28, 1, 0, 0, TARGET, 0];
    let told = Arc::downgrade(&d.r.textures.of(0xa000, &shape).expect("a texture"));
    d.r.textures.let_go(0xa000, 0);
    (0..5).for_each(|_| d.r.frame());
    let found = told.upgrade().expect("it waits for its frames");
    // The card is some frames behind with the list that reads it.
    d.ran.lock().unwrap().late = Some(Instant::now());
    // SAFETY: the context is as the engine leaves it, and this is its thread.
    assert!(unsafe { d.rec.aside(&[found], |_| ()) });
    d.rec.segment();
    (0..3).for_each(|_| d.r.frame());
    assert!(told.upgrade().is_some(), "it is gone, and the card still reads it");
    d.ran.lock().unwrap().late = None;
    d.r.frame();
    assert!(told.upgrade().is_none(), "nobody reads it any more");
    d.quiet();
}

#[path = "device_tests.rs"]
mod device;

#[path = "hooks_tests.rs"]
mod hooks;

#[path = "sheet_tests.rs"]
mod sheet;

#[path = "structures_tests.rs"]
mod structures;

#[path = "estimate_tests.rs"]
mod estimate;
#[path = "smooth_hook_tests.rs"]
mod smooth;

/// Where the converter sends an offset out of all bounds there are noughts too: the card copies them from there.
#[test]
fn what_nobody_bound_is_nought_wherever_a_program_looks() {
    let Some(gpu) = Gpu::get() else { return };
    let nothing = super::nothing(&gpu.device).expect("a buffer");
    assert_eq!((nothing.bytes, nothing.va != 0), (REACH, true));
    for at in [0, 0x0fff_fffc, 0x7fff_ffc0, 0xffff_fff0] {
        assert_eq!(gpu.read_buffer(&nothing.resource, at, 16), [0; 16], "{at:#x}");
    }
    // Radeons have memory there, as in 3.2.0.
    use crate::render::card::{Radeon, TEST_RADEON};
    for kind in [Radeon::Rdna2, Radeon::Rdna3, Radeon::Later] {
        TEST_RADEON.set(Some(kind));
        let nothing = super::nothing(&gpu.device).expect("a buffer");
        assert_eq!((nothing.bytes, nothing.cpu != 0), (NOTHING, true), "{kind:?}");
    }
    TEST_RADEON.set(None);
    assert_eq!(gpu.complaints(), Vec::<String>::new());
}

/// On a Radeon a compute program that works out where to read in its constants finds what is in them, and nought behind them, whatever lies there.
#[test]
fn a_search_of_constants_ends_with_them_on_a_card_of_amds() {
    use crate::render::card::{Radeon, TEST_RADEON};
    const LOOKS: &str = "
        cbuffer W : register(b0) { uint4 w; };
        cbuffer Taken : register(b128, space1) { uint4 rows[4096]; };
        RWByteAddressBuffer o : register(u4, space1);
        [numthreads(1, 1, 1)] void main() {
            o.Store(0, rows[w.x].y);
            o.Store(4, rows[w.y].y);
        }";
    let Some(code) = compiled("cs_6_6", LOOKS) else { return };
    let (table, constants) = (u32::from(TABLE_A), u32::from(CONSTANTS));
    let data = Data {
        words: vec![[0, constants, FROM_CONSTANTS, 0], [1, constants, FROM_CONSTANTS, 1]],
        roots: [vec![128], vec![], vec![ROOT_UAV]],
        constant_reads: vec![[table, 0, 0, 2]],
        cbvs: vec![[128, table, 0]],
        ..Data::of(COMPUTE)
    };
    TEST_RADEON.set(Some(Radeon::Later));
    let object = Object { programs: vec![(5, 0xe0d5)], parts: vec![] };
    let Some(mut d) = Desk::new("ends", &[(0xe0d5, 3, 0, data.written(), code)], &[object]) else { return };
    let layout = d.layout(1, &[], &[], &[(1, 0)]);
    let program = d.m.take(0x130);
    put(program + 0x108, [0xffu8, 0xff, TABLE_A, 0xff]);
    put(program + 0xe8 + 16, layout);
    put(program + 0x10e, [CONSTANTS, 2]);
    put(program + 0x112, [ROOT_UAV, 1]);
    put(program + 0x120, 1usize);
    d.set(at::PROGRAM, program);
    let (_, given, _, unordered) = Pipe::Compute.values();
    // The second row lies in 64 bytes of constants, the hundredth 1.5 KiB behind them, among other sevens.
    d.set(given, [1u32, 100]);
    d.set(unordered, RESULTS);
    d.write(HIGH + 0x1000, &[7; 0x300]);
    // The engine's own record for no constants.
    let none = [u32::from_le_bytes(*b"vVIE"), 0x17ae, 1, 0, 0, 0, 0, 0];
    let engines = d.m.of(none);
    put(d.r.engine.nulls[2], engines);
    put(d.record(25), none);
    // SAFETY: the record written above.
    unsafe { d.r.views.record(25, d.record(25) as u64) };
    // On 256 bytes, where the card takes them in place, and between two such places, where it reads a copy: a draw's own, and persistent ones.
    let [on, between] = [0x1000, 0x1250].map(|at| d.m.of(constant_record(HIGH + at, 64)));
    for (slot, at) in [(20, 0x1000), (23, 0x1250)] {
        d.r.views.describe(slot, &Says::Constant { address: HIGH + at, size: 64 });
        put(d.record(slot), constant_record(HIGH + at, 64));
    }
    // A view of bytes in their place.
    let bytes = super::super::records::of_object(false, Name::of(api::buffer(HIGH + 0x1000, 64)), None, super::super::records::NOWHERE);
    let bytes = d.m.of(bytes.expect("a record of the view"));
    for (record, want, slots) in [(on, [7, 0], 1), (d.record(20), [7, 0], 0), (between, [7, 0], 1), (d.record(23), [7, 0], 1), (d.record(25), [0, 0], 1), (bytes, [7, 0], 1)] {
        d.write(RESULTS, &[9; 2]);
        d.bind(2, 1, record);
        d.raise(engine::table_bits(2));
        let before = d.rec.ring.1 % BLOCK;
        // SAFETY: the context is as the engine leaves it before a dispatch, and this is its thread.
        unsafe { d.rec.dispatch([1, 1, 1], None) };
        assert_eq!(d.rec.ring.1 - before, slots, "a persistent view serves as it is");
        assert_eq!(d.results(2), want);
    }
    assert_eq!(d.r.whys.lock().unwrap().remove("a program looks for constants in what is none by its record"), Some(1));
    d.rec.segment();
    d.quiet();
    TEST_RADEON.set(None);
}

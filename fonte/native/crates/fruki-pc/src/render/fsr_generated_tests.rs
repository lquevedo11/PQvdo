//! What the library gets for a frame: one of our own keeps it. And AMD's, where a folder with it is named.
use std::sync::{Arc, Mutex};

use super::super::super::generate::{self, Copies, plain};
use super::super::super::testgpu::{Gpu, committed};
use super::*;

const OF: For = For { size: [128, 64], format: DXGI_FORMAT_R10G10B10A2_UNORM, render: [64, 32] };

/// What was called, in order: the kind, the frame's number, whether it begins anew.
static CALLS: Mutex<Vec<(u64, u64, bool)>> = Mutex::new(Vec::new());
/// The textures of a frame: which, its format and what it is at.
static TEXTURES: Mutex<Vec<(usize, u32, u32)>> = Mutex::new(Vec::new());
static GONE: AtomicU64 = AtomicU64::new(0);

unsafe extern "C" fn create(to: *mut *mut c_void, desc: *mut Header, _: *const c_void) -> u32 {
    // SAFETY: the chain under test, and the place for the answer.
    unsafe {
        let create = &*desc.cast::<Create>();
        assert_eq!((create.header.kind, create.display, create.render, create.format), (0x2_0001, OF.size, OF.render, 17));
        if create.flags & HDR != 0 {
            return 3;
        }
        let version = &*create.header.next.cast::<Version>();
        assert_eq!((version.header.kind, version.version), (0x2_000E, 0x100_0002));
        let backend = &*version.header.next.cast::<Backend>();
        assert!(backend.header.kind == BACKEND && !backend.device.is_null() && backend.header.next.is_null());
        to.write(0x55 as *mut c_void);
    }
    0
}

unsafe extern "C" fn destroy(context: *mut *mut c_void, _: *const c_void) -> u32 {
    // SAFETY: what was given out above.
    GONE.fetch_add(unsafe { *context } as u64, Relaxed);
    0
}

unsafe extern "C" fn query(_: *mut *mut c_void, _: *mut Header) -> u32 {
    2
}

unsafe extern "C" fn configure(context: *mut *mut c_void, desc: *const Header) -> u32 {
    // SAFETY: a description under test.
    let of = unsafe { &*desc.cast::<Configure>() };
    // SAFETY: what was given out above.
    assert_eq!(unsafe { *context } as usize, 0x55);
    assert!(of.enabled && !of.aside && !of.only_generated && of.without_interface == NONE && of.calls.iter().all(|c| c.is_null()));
    assert_eq!((of.swap_chain as usize, of.flags, of.part), (0x99, NO_SWAP_CHAIN, [0, 0, 128, 64]));
    CALLS.lock().unwrap().push((of.header.kind, of.frame, false));
    0
}

unsafe extern "C" fn dispatch(_: *mut *mut c_void, desc: *const Header) -> u32 {
    let named = |t: &Named| (t.resource as usize, t.format, t.state);
    // SAFETY: a description under test, by its kind.
    unsafe {
        match (*desc).kind {
            PREPARE => {
                let of = &*desc.cast::<Prepare>();
                assert_eq!((of.flags, of.render, of.jitter, of.vectors_scale), (NO_SWAP_CHAIN, OF.render, [0.25, -0.5], [1.0, 32.0]));
                assert_eq!((of.planes, of.fov, of.milliseconds, of.at, of.forward), ([900.0, 0.2], 1.0, 20.0, [3.0, 0.0, 0.0], [0.0, 0.0, -1.0]));
                TEXTURES.lock().unwrap().extend([named(&of.depth), named(&of.vectors)]);
                CALLS.lock().unwrap().push((PREPARE, of.frame, of.reset));
            }
            GENERATE => {
                let of = &*desc.cast::<Generate>();
                assert_eq!((of.count, of.colours, of.part), (1, SRGB, [0, 0, 128, 64]));
                assert!(of.into[1..].iter().all(|t| *t == NONE));
                TEXTURES.lock().unwrap().extend([named(&of.picture), named(&of.into[0])]);
                CALLS.lock().unwrap().push((GENERATE, of.frame, of.reset));
                // (The third frame's picture is refused.)
                return if of.frame == 2 { 7 } else { 0 };
            }
            kind => panic!("{kind:#x}"),
        }
    }
    0
}

fn said() -> Said {
    Said { render: OF.render, vectors_size: OF.render, vectors_scale: [0.0, 32.0], jitter: [0.25, -0.5], ..generate::tests::SAID_SMALL }
}

#[test]
fn a_context_is_marked_with_what_its_pictures_are_like() {
    let (sdr, hdr) = (DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT);
    assert_eq!(marks(&said(), sdr, false), DEPTH_INVERTED);
    assert_eq!(marks(&Said { vectors_size: OF.size, vectors_jittered: true, inverted: false, ..said() }, sdr, true), VECTORS_AT_OUTPUT | VECTORS_JITTERED | HDR);
    assert_eq!(marks(&said(), hdr, true), DEPTH_INVERTED | HDR);
    // Ten bits are PQ only on a screen in HDR; eight never are.
    assert_eq!(colours(sdr, true), (PQ, [0.0, 10_000.0]));
    assert_eq!(colours(sdr, false), (SRGB, [0.0; 2]));
    assert_eq!(colours(DXGI_FORMAT_R8G8B8A8_UNORM, true), (SRGB, [0.0; 2]));
    assert_eq!(colours(hdr, true), (SCRGB, [0.0, 80.0]));
}

#[test]
fn a_picture_with_bars_is_made_between_them() {
    let of = |said| between(said).map(|edges| rows(edges, [1920, 1080]));
    let whole = Some([0, 0, 1920, 1080]);
    assert_eq!(["", " OFF ", "0", "0,1080", "900,140"].map(of), [whole; 5]);
    assert_eq!(of("140,940"), Some([0, 140, 1920, 800]));
    assert_eq!(of("12.5%, 87.5%"), Some([0, 135, 1920, 810]));
    assert_eq!(["auto", "1,x", "10%,200%"].map(of), [None; 3]);
}

#[test]
fn a_frame_is_three_calls_of_one_number_and_a_refusal_says_which() {
    let Some(gpu) = Gpu::get() else { return };
    let library: &'static Library = Box::leak(Box::new(Library { create, destroy, query, dispatch, configure }));
    let why = Generation::of(library, &gpu.device, OF, HDR).err().unwrap();
    assert!(why.starts_with("FSR refuses") && why.ends_with("(3)"), "{why}");
    let made = Generation::of(library, &gpu.device, OF, marks(&said(), OF.format, false)).unwrap();
    let texture = |size, format, flags| generate::texture(&gpu.device, &plain(size, format, flags)).unwrap();
    let copies = Arc::new(Copies::for_tests(
        texture(OF.render, DXGI_FORMAT_R32_FLOAT, D3D12_RESOURCE_FLAG_NONE),
        texture(OF.render, DXGI_FORMAT_R16G16_FLOAT, D3D12_RESOURCE_FLAG_NONE),
    ));
    let picture = texture(OF.size, OF.format, D3D12_RESOURCE_FLAG_NONE);
    let into = [texture(OF.size, OF.format, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)];
    let view = generate::tests::view_at(3.0);
    let inputs = Inputs { copies: copies.clone(), said: said(), view: Some(view), consumed: Default::default() };
    let mut answers = Vec::new();
    for reset in [true, false, false] {
        let work = Work { swap_chain: 0x99 as *mut c_void, picture: &picture, into: &into, inputs: &inputs, view: &view, earlier: None, milliseconds: 20.0, reset, bright: false };
        // SAFETY: an open list; the library of ours records nothing.
        gpu.run(|list| answers.push(unsafe { made.record(list, &work) }));
    }
    assert_eq!(answers, [Ok(()), Ok(()), Err("FSR refuses a picture (7)".to_owned())]);
    let want: Vec<_> = [true, false, false].into_iter().zip(0..).flat_map(|(reset, n)| [(CONFIGURE, n, false), (PREPARE, n, reset), (GENERATE, n, reset)]).collect();
    assert_eq!(*CALLS.lock().unwrap(), want);
    let at = |t: &ID3D12Resource| t.as_raw() as usize;
    let one = [(at(&copies.depth), 28, READ), (at(&copies.vectors), 18, READ), (at(&picture), 17, READ), (at(&into[0]), 17, WRITTEN)];
    assert_eq!(*TEXTURES.lock().unwrap(), [one, one, one].concat());
    drop(made);
    assert_eq!(GONE.load(Relaxed), 0x55);
}

/// AMD's own library puts what moved in the middle of its way. Only where `FRUKI_MOTOR_FSR_PATH` names a folder that has it.
#[test]
fn the_library_makes_the_picture_between_two() {
    let Some(folder) = std::env::var_os("FRUKI_MOTOR_FSR_PATH").map(PathBuf::from).filter(|f| f.join(PART).is_file()) else { return };
    let Some(gpu) = Gpu::get() else { return };
    let library: &'static Library = Box::leak(Box::new(load(&folder).unwrap().0));
    println!("{:?}", versions(library, &gpu.device, CREATE));
    const SIZE: [u32; 2] = [1280, 720];
    const PITCH: u32 = SIZE[0] * 4;
    const BYTES: u64 = PITCH as u64 * SIZE[1] as u64;
    let format = DXGI_FORMAT_R10G10B10A2_UNORM;
    let texture = |format, flags| generate::texture(&gpu.device, &plain(SIZE, format, flags)).unwrap();
    let buffer = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, BYTES, D3D12_RESOURCE_FLAG_NONE);
    let filled = |t: &ID3D12Resource, format, value: &dyn Fn(u32, u32) -> u32| {
        let rows: Vec<u8> = (0..SIZE[1]).flat_map(|y| (0..SIZE[0]).map(move |x| (x, y))).flat_map(|(x, y)| value(x, y).to_le_bytes()).collect();
        gpu.write_buffer(&buffer, 0, &rows);
        gpu.copy_rows(t, &buffer, format, SIZE, PITCH, true);
        // (That copy leaves it where a copy writes.)
        // SAFETY: an open list, a texture that is there.
        gpu.run(|list| unsafe { old(list, &[t], D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON) });
    };
    let copies = Arc::new(Copies::for_tests(texture(DXGI_FORMAT_R32_FLOAT, D3D12_RESOURCE_FLAG_NONE), texture(DXGI_FORMAT_R16G16_FLOAT, D3D12_RESOURCE_FLAG_NONE)));
    let picture = texture(format, D3D12_RESOURCE_FLAG_NONE);
    let into = [texture(format, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)];
    // A light square of 160 before something dark, nearer than that; it goes 32 to the right with every frame.
    const STEP: u32 = 32;
    let inside = |x: u32, y: u32, left: u32| (left..left + 160).contains(&x) && (280..440).contains(&y);
    let view = generate::tests::view_at(0.0);
    let said = Said { render: SIZE, vectors_size: SIZE, ..generate::tests::SAID_LARGE };
    let made = Generation::of(library, &gpu.device, For { size: SIZE, format, render: SIZE }, marks(&said, format, false)).unwrap();
    let mut left = 400;
    for n in 0..6 {
        left += STEP;
        filled(&copies.depth, DXGI_FORMAT_R32_FLOAT, &|x, y| if inside(x, y, left) { 0.05f32 } else { 0.001 }.to_bits());
        // (To where it was: -32 as half a float.)
        filled(&copies.vectors, DXGI_FORMAT_R16G16_FLOAT, &|x, y| if inside(x, y, left) { 0xD000 } else { 0 });
        filled(&picture, format, &|x, y| if inside(x, y, left) { 900 | 900 << 10 | 900 << 20 | 3 << 30 } else { 100 | 100 << 10 | 100 << 20 | 3 << 30 });
        let inputs = Inputs { copies: copies.clone(), said, view: Some(view), consumed: Default::default() };
        let work = Work { swap_chain: std::ptr::null_mut(), picture: &picture, into: &into, inputs: &inputs, view: &view, earlier: None, milliseconds: 20.0, reset: n == 0, bright: false };
        let mut done = Ok(());
        // SAFETY: an open list; everything lives until it has run.
        gpu.run(|list| done = unsafe { made.record(list, &work) });
        done.unwrap();
    }
    gpu.copy_rows(&into[0], &buffer, format, SIZE, PITCH, false);
    let row = gpu.read_buffer(&buffer, u64::from(PITCH) * 360, PITCH.into());
    let light: Vec<usize> = row.chunks_exact(4).enumerate().filter(|(_, t)| u32::from_le_bytes([t[0], t[1], t[2], t[3]]) & 1023 > 500).map(|(x, _)| x).collect();
    let (from, to) = (light[0], light[light.len() - 1]);
    println!("the square was at {}, is at {left}, and lies from {from} to {to} between", left - STEP);
    let middle = (left - STEP / 2) as usize;
    assert!(from.abs_diff(middle) <= 4 && to.abs_diff(middle + 159) <= 4, "{from} to {to}, not {middle} to {}", middle + 159);
    drop(made);
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{}", complaints.join(" | "));
}

/// What stands still on the screen does not stay whole if it is in the picture the library gets, as the interface was at 3840x2160: it goes along with what is
/// behind it. (So it is laid over what comes out.) Only where `FRUKI_MOTOR_FSR_PATH` names AMD's folder.
#[test]
fn an_interface_in_the_picture_goes_along_with_the_scene() {
    let Some(folder) = std::env::var_os("FRUKI_MOTOR_FSR_PATH").map(PathBuf::from).filter(|f| f.join(PART).is_file()) else { return };
    let Some(gpu) = Gpu::get() else { return };
    let library: &'static Library = Box::leak(Box::new(load(&folder).unwrap().0));
    const SIZE: [u32; 2] = [1280, 720];
    let format = DXGI_FORMAT_R10G10B10A2_UNORM;
    let texture = |flags| generate::texture(&gpu.device, &plain(SIZE, format, flags)).unwrap();
    let (copies, picture, into) = (copies(&gpu, SIZE), texture(D3D12_RESOURCE_FLAG_NONE), [texture(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)]);
    let said = Said { render: SIZE, vectors_size: SIZE, ..generate::tests::SAID_LARGE };
    let view = generate::tests::view_at(0.0);
    // A scene of soft blocks goes 32 to the right with every frame; thin bright bars, as of letters, stand still before it.
    const STEP: u32 = 32;
    let bar = |x: u32, y: u32| (600..680).contains(&x) && (340..380).contains(&y) && x % 10 < 4;
    let wrong = |with: bool| {
        let made = Generation::of(library, &gpu.device, For { size: SIZE, format, render: SIZE }, marks(&said, format, false)).unwrap();
        let places = || (0..SIZE[1]).flat_map(|y| (0..SIZE[0]).map(move |x| (x, y)));
        fill(&gpu, &copies.depth, DXGI_FORMAT_R32_FLOAT, SIZE, &vec![0.01f32.to_bits(); (SIZE[0] * SIZE[1]) as usize]);
        fill(&gpu, &copies.vectors, DXGI_FORMAT_R16G16_FLOAT, SIZE, &vec![half(-(STEP as f32)); (SIZE[0] * SIZE[1]) as usize]);
        for n in 0..6 {
            let scene = |x: u32, y: u32| 150 + ((x + 4096 - n * STEP) / 40 * 7 + y / 40 * 5) % 16 * 12;
            let of = |(x, y): (u32, u32)| if with && bar(x, y) { 1000 } else { scene(x, y) } * 0x10_0401 | 3 << 30;
            fill(&gpu, &picture, format, SIZE, &places().map(of).collect::<Vec<_>>());
            let inputs = Inputs { copies: copies.clone(), said, view: Some(view), consumed: Default::default() };
            let work = Work { swap_chain: std::ptr::null_mut(), picture: &picture, into: &into, inputs: &inputs, view: &view, earlier: None, milliseconds: 20.0, reset: n == 0, bright: false };
            let mut done = Ok(());
            // SAFETY: an open list; everything lives until it has run.
            gpu.run(|list| done = unsafe { made.record(list, &work) });
            done.unwrap();
        }
        // Where a bar is or is not, though it should be the other way round.
        let got = words(&gpu, &into[0], format, SIZE);
        places().zip(got).filter(|&((x, y), t)| bar(x, y) != (t & 1023 > 675)).filter(|((x, y), _)| (540..740).contains(x) && (320..400).contains(y)).count()
    };
    let (alone, inside, all) = (wrong(false), wrong(true), 8 * 4 * 40);
    println!("of {all} places of the bars {} are lost without them, {inside} places are wrong with them in the picture", alone);
    assert!(alone == all && inside > all / 10, "{alone} {inside}");
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{}", complaints.join(" | "));
}

/// A road under a camera that drives on above it, 2 m with every frame, and the back of a car that stays where it is before it: as they are at a place
/// of the picture (parts of its size), how bright and how far away. The road has soft stripes across.
struct Road {
    /// How far the camera is, and how far it was the frame before.
    at: [f32; 2],
    /// How far to the right the car is, and how far it was.
    aside: [f32; 2],
    /// How far to the right the camera looks, and did (radians).
    turned: [f32; 2],
    /// Whether thin posts stand on the road before the shadow.
    posts: bool,
    /// Whether light stripes are painted along it, half a meter wide.
    painted: bool,
}

/// How far to the right each post stands, before the edges of the shadow, and how wide it is (meters).
const POSTS: [(f32, f32); 4] = [(-0.75, 0.02), (2.6, 0.01), (2.8, 0.02), (3.0, 0.03)];

const HIGH: f32 = 1.6;
const PLANES: [f32; 2] = [10_000.0, 0.05];
const DEGREES: f32 = 50.0;
const ASPECT: f32 = 16.0 / 9.0;

impl Road {
    const STILL: Road = Road { at: [0.0; 2], aside: [0.0; 2], turned: [0.0; 2], posts: false, painted: false };

    fn frame(n: u32) -> Road {
        Road { at: [n as f32 * 2.0, (n as f32 - 1.0) * 2.0], ..Road::STILL }
    }

    /// Where a place of the picture lies a meter ahead on the road: to the right, up, and how far that is for the camera.
    fn way(&self, x: f32, y: f32) -> [f32; 3] {
        let tan = (DEGREES.to_radians() / 2.0).tan();
        let ((sin, cos), right) = (self.turned[0].sin_cos(), (x * 2.0 - 1.0) * tan * ASPECT);
        let ahead = cos - right * sin;
        [(right * cos + sin) / ahead, (1.0 - y * 2.0) * tan / ahead, 1.0 / ahead]
    }

    fn sees(&self, x: f32, y: f32) -> (f32, f32, bool) {
        let [right, up, _] = self.way(x, y);
        if (right * 5.0 - self.aside[0]).abs() < 1.0 && (0.4..1.2).contains(&(HIGH + up * 5.0)) {
            return (0.9, 5.0, false);
        }
        if self.posts && HIGH + up * 4.5 < 1.0 && POSTS.iter().any(|(at, wide)| (right * 4.5 - at).abs() * 2.0 < *wide) && up > -HIGH / 4.5 {
            return (0.7, 4.5, false);
        }
        let far = -HIGH / up;
        let paint = if self.painted && (right * far).rem_euclid(1.0) < 0.5 { 0.4 } else { 0.0 };
        if up > -0.01 { (0.3, PLANES[0], false) } else { (0.2 + paint + 0.05 * ((far + self.at[0]) * 3.0).sin(), far, true) }
    }

    fn view(&self, which: usize) -> View {
        generate::tests::view_with([0.0, HIGH, -self.at[which]], PLANES[1], PLANES[0], DEGREES, ASPECT)
    }

    /// The depth and movement at every place, and the depth the camera before saw there.
    fn gives(&self, [wide, high]: [u32; 2]) -> [Vec<u32>; 3] {
        let depth = |far: f32| ((PLANES[1] * PLANES[0] / far - PLANES[1]) / (PLANES[0] - PLANES[1])).to_bits();
        let mut all = [Vec::new(), Vec::new(), Vec::new()];
        for (y, x) in (0..high).flat_map(|y| (0..wide).map(move |x| (y, x))) {
            let (x, y) = ((x as f32 + 0.5) / wide as f32, (y as f32 + 0.5) / high as f32);
            let ((_, far, road), [right, up, straight]) = (self.sees(x, y), self.way(x, y));
            let ahead = if road { far + self.at[0] - self.at[1] } else { far };
            let right = right * far + if far == 5.0 { self.aside[1] - self.aside[0] } else { 0.0 };
            let ((sin, cos), tan) = (self.turned[1].sin_cos(), (DEGREES.to_radians() / 2.0).tan());
            let was = right * sin + ahead * cos;
            let moved = [((right * cos - ahead * sin) / was / tan / ASPECT / 2.0 + 0.5 - x) * wide as f32, (0.5 - up * far / was / tan / 2.0 - y) * high as f32];
            let far = far * straight;
            all.iter_mut().zip([depth(far), half(moved[0]) | half(moved[1]) << 16, depth(was)]).for_each(|(all, v)| all.push(v));
        }
        all
    }
}

pub(in crate::render) fn half(v: f32) -> u32 {
    let bits = v.to_bits();
    let power = (bits >> 23 & 0xFF) as i32 - 112;
    (bits >> 16 & 0x8000) | if power > 0 { (power as u32) << 10 | bits >> 13 & 0x3FF } else { 0 }
}

/// Fills a texture of four bytes a place, which is at home before and behind it.
fn fill(gpu: &Gpu, texture: &ID3D12Resource, format: DXGI_FORMAT, size: [u32; 2], all: &[u32]) {
    fill_with(gpu, texture, format, size, &all.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>());
}

/// The same for one of any format. (Rows for a texture begin at multiples of 256.)
pub(in crate::render) fn fill_with(gpu: &Gpu, texture: &ID3D12Resource, format: DXGI_FORMAT, size: [u32; 2], bytes: &[u8]) {
    let buffer = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, bytes.len() as u64, D3D12_RESOURCE_FLAG_NONE);
    gpu.write_buffer(&buffer, 0, bytes);
    gpu.copy_rows(texture, &buffer, format, size, bytes.len() as u32 / size[1], true);
    // SAFETY: an open list, a texture that is there.
    gpu.run(|list| unsafe { old(list, &[texture], D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON) });
}

pub(in crate::render) fn words(gpu: &Gpu, texture: &ID3D12Resource, format: DXGI_FORMAT, size: [u32; 2]) -> Vec<u32> {
    let buffer = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, u64::from(size[0] * size[1] * 4), D3D12_RESOURCE_FLAG_NONE);
    gpu.copy_rows(texture, &buffer, format, size, size[0] * 4, false);
    gpu.read_buffer(&buffer, 0, u64::from(size[0] * size[1] * 4)).chunks_exact(4).map(|t| u32::from_le_bytes([t[0], t[1], t[2], t[3]])).collect()
}

/// What the library puts between the last two of so many frames; `each` draws one into the texture it is given and says what it is made of. None: no folder
/// with it is named.
pub(in crate::render) fn made_between(gpu: &Gpu, size: [u32; 2], frames: u32, mut each: impl FnMut(u32, &ID3D12Resource) -> Inputs) -> Option<Vec<u32>> {
    let folder = std::env::var_os("FRUKI_MOTOR_FSR_PATH").map(PathBuf::from).filter(|f| f.join(PART).is_file())?;
    let library: &'static Library = Box::leak(Box::new(load(&folder).unwrap().0));
    let format = DXGI_FORMAT_R10G10B10A2_UNORM;
    let texture = |flags| generate::texture(&gpu.device, &plain(size, format, flags)).unwrap();
    let (picture, into) = (texture(D3D12_RESOURCE_FLAG_NONE), [texture(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)]);
    let (mut made, mut last) = (None, None);
    for n in 0..frames {
        let inputs = each(n, &picture);
        let view = inputs.view.unwrap();
        let made = made.get_or_insert_with(|| Generation::of(library, &gpu.device, For { size, format, render: size }, marks(&inputs.said, format, false)).unwrap());
        let work = Work { swap_chain: std::ptr::null_mut(), picture: &picture, into: &into, inputs: &inputs, view: &view, earlier: last.as_ref(), milliseconds: 25.0, reset: n == 0, bright: false };
        let mut done = Ok(());
        // SAFETY: an open list; everything lives until it has run.
        gpu.run(|list| done = unsafe { made.record(list, &work) });
        done.unwrap();
        last = Some(view);
    }
    Some(words(gpu, &into[0], format, size))
}

fn copies(gpu: &Gpu, size: [u32; 2]) -> Arc<Copies> {
    let texture = |format| generate::texture(&gpu.device, &plain(size, format, D3D12_RESOURCE_FLAG_NONE)).unwrap();
    Arc::new(Copies::for_tests(texture(DXGI_FORMAT_R32_FLOAT), texture(DXGI_FORMAT_R16G16_FLOAT)))
}

#[test]
fn a_depth_is_what_the_camera_before_saw_of_what_stands_still() {
    let Some(gpu) = Gpu::get() else { return };
    const SIZE: [u32; 2] = [320, 180];
    let copies = copies(&gpu, SIZE);
    let picture = generate::texture(&gpu.device, &plain(SIZE, DXGI_FORMAT_R10G10B10A2_UNORM, D3D12_RESOURCE_FLAG_NONE)).unwrap();
    let road = Road::frame(3);
    let [now, moved, was] = road.gives(SIZE);
    fill(&gpu, &copies.depth, DXGI_FORMAT_R32_FLOAT, SIZE, &now);
    fill(&gpu, &copies.vectors, DXGI_FORMAT_R16G16_FLOAT, SIZE, &moved);
    let said = Said { render: SIZE, vectors_size: SIZE, ..generate::tests::SAID_LARGE };
    let mut distances = Distances::default();
    let mut made = Err(String::new());
    let words_of = |to: &View| distance_words(&said, &road.view(0), to).unwrap();
    gpu.run(|list| made = distances.record(list, &copies, &picture, Some(&words_of(&road.view(1))), &said, SRGB));
    let got = words(&gpu, &made.unwrap().unwrap()[0], DXGI_FORMAT_R32_FLOAT, SIZE);
    let off = |got: &[u32], want: &[u32]| got.iter().zip(want).filter(|(g, w)| (f32::from_bits(**g) - f32::from_bits(**w)).abs() > 2e-3 * f32::from_bits(**w).max(1e-4)).count();
    assert!(off(&now, &was) > 10_000, "the two are the same");
    // (In the middle of the picture nothing seems to move: there the car's back passes for something that stands still.)
    let few = off(&got, &was);
    assert!(few < 400, "{few} are others");
    // The same camera twice: nothing changes.
    let still = vec![0; now.len()];
    fill(&gpu, &copies.vectors, DXGI_FORMAT_R16G16_FLOAT, SIZE, &still);
    let mut made = Err(String::new());
    gpu.run(|list| made = distances.record(list, &copies, &picture, Some(&words_of(&road.view(0))), &said, SRGB));
    assert_eq!(off(&words(&gpu, &made.unwrap().unwrap()[0], DXGI_FORMAT_R32_FLOAT, SIZE), &now), 0);
    assert_eq!((distances.depths.len(), distances.ours.len()), (1, 1));
    // Without what shadows need there is the depth all the same.
    let (mut without, mut made) = (Distances { without_shadows: true, ..Default::default() }, Err(String::new()));
    fill(&gpu, &copies.vectors, DXGI_FORMAT_R16G16_FLOAT, SIZE, &moved);
    gpu.run(|list| made = without.record(list, &copies, &picture, Some(&words_of(&road.view(1))), &said, SRGB));
    let [depth, vectors] = made.unwrap().unwrap();
    assert_eq!(off(&words(&gpu, &depth, DXGI_FORMAT_R32_FLOAT, SIZE), &was), few);
    assert!(vectors == copies.vectors && without.ours.is_empty());
    // The engine's has a stencil too, and is made for drawing.
    let flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
    let engines = Arc::new(Copies::for_tests(generate::texture(&gpu.device, &plain(SIZE, DXGI_FORMAT_R32G8X24_TYPELESS, flags)).unwrap(), copies.vectors.clone()));
    let bytes: Vec<u8> = now.iter().flat_map(|v| v.to_le_bytes()).collect();
    // (Rows for a texture begin at multiples of 256: these do.)
    let buffer = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, bytes.len() as u64, D3D12_RESOURCE_FLAG_NONE);
    gpu.write_buffer(&buffer, 0, &bytes);
    // SAFETY: an open list, a texture that is there.
    gpu.run(|list| unsafe {
        generate::turn(list, &[&engines.depth], generate::Lie::Home, generate::Lie::CopiedInto);
        Gpu::records_rows(list, &engines.depth, &buffer, DXGI_FORMAT_R32_TYPELESS, SIZE, SIZE[0] * 4, true);
        generate::turn(list, &[&engines.depth], generate::Lie::CopiedInto, generate::Lie::Home);
    });
    fill(&gpu, &copies.vectors, DXGI_FORMAT_R16G16_FLOAT, SIZE, &moved);
    let mut made = Err(String::new());
    gpu.run(|list| made = distances.record(list, &engines, &picture, Some(&words_of(&road.view(1))), &said, SRGB));
    assert_eq!(off(&words(&gpu, &made.unwrap().unwrap()[0], DXGI_FORMAT_R32_FLOAT, SIZE), &was), few);
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{}", complaints.join(" | "));
}

/// The road that has just come out from under the car does not get the car's back. Only where `FRUKI_MOTOR_FSR_PATH` names AMD's folder.
#[test]
fn the_library_draws_no_second_car_on_the_road() {
    let Some(folder) = std::env::var_os("FRUKI_MOTOR_FSR_PATH").map(PathBuf::from).filter(|f| f.join(PART).is_file()) else { return };
    let Some(gpu) = Gpu::get() else { return };
    let library: &'static Library = Box::leak(Box::new(load(&folder).unwrap().0));
    const SIZE: [u32; 2] = [1280, 720];
    let format = DXGI_FORMAT_R10G10B10A2_UNORM;
    let texture = |flags| generate::texture(&gpu.device, &plain(SIZE, format, flags)).unwrap();
    let (copies, picture, into) = (copies(&gpu, SIZE), texture(D3D12_RESOURCE_FLAG_NONE), [texture(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)]);
    let said = Said { render: SIZE, vectors_size: SIZE, planes: PLANES, fov: DEGREES.to_radians(), ..generate::tests::SAID_LARGE };
    // How many places below the car are as bright as it.
    let bright = |with: bool| {
        let made = Generation::of(library, &gpu.device, For { size: SIZE, format, render: SIZE }, marks(&said, format, false)).unwrap();
        for n in 0..5 {
            let road = Road::frame(n);
            let [depth, moved, _] = road.gives(SIZE);
            fill(&gpu, &copies.depth, DXGI_FORMAT_R32_FLOAT, SIZE, &depth);
            fill(&gpu, &copies.vectors, DXGI_FORMAT_R16G16_FLOAT, SIZE, &moved);
            let grey = |i: u32| ((road.sees(((i % SIZE[0]) as f32 + 0.5) / SIZE[0] as f32, ((i / SIZE[0]) as f32 + 0.5) / SIZE[1] as f32).0 * 1023.0) as u32) * 0x10_0401 | 3 << 30;
            fill(&gpu, &picture, format, SIZE, &(0..SIZE[0] * SIZE[1]).map(grey).collect::<Vec<_>>());
            let (view, last) = (road.view(0), road.view(1));
            let inputs = Inputs { copies: copies.clone(), said, view: Some(view), consumed: Default::default() };
            let earlier = Some(&last).filter(|_| with);
            let work = Work { swap_chain: std::ptr::null_mut(), picture: &picture, into: &into, inputs: &inputs, view: &view, earlier, milliseconds: 25.0, reset: n == 0, bright: false };
            let mut done = Ok(());
            // SAFETY: an open list; everything lives until it has run.
            gpu.run(|list| done = unsafe { made.record(list, &work) });
            done.unwrap();
        }
        // (The car's back ends at row 545.)
        words(&gpu, &into[0], format, SIZE)[(560 * SIZE[0]) as usize..].iter().filter(|v| **v & 1023 > 400).count()
    };
    let (without, with) = (bright(false), bright(true));
    println!("bright below the car: {without}, and {with} with the depth the camera before saw");
    assert!(without > 5000, "the library needs no such depth any more: {without}");
    assert!(with < 100, "{with}");
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{}", complaints.join(" | "));
}

/// What the car throws on the road, besides what is under it: how far to the right, how wide its soft edge is (meters), how much of the light is left in it,
/// and how much the picture's noise adds or takes.
#[derive(Clone, Copy, Debug)]
struct Shadow {
    right: f32,
    soft: f32,
    left: f32,
    noise: f32,
    /// It is not the car's: it stays on the road.
    stands: bool,
}

impl Shadow {
    fn light(&self, road: &Road, x: f32, y: f32) -> f32 {
        let (light, far, on) = road.sees(x, y);
        if !on {
            return light;
        }
        let aside = road.way(x, y)[0] * far - road.aside[0];
        let on = if self.stands { far + road.at[0] } else { far };
        let inside = (aside + 1.1).min(self.right - aside).min(on - 4.0).min(6.7 - on);
        let part = if self.soft == 0.0 { f32::from(inside > 0.0) } else { (inside / self.soft + 0.5).clamp(0.0, 1.0) };
        let part = part * part * (3.0 - 2.0 * part);
        (light + 0.3) * (1.0 - part * (1.0 - self.left))
    }
}

/// The `n`th picture, by whose number the noise is; 0: without.
fn painted(road: &Road, shadow: &Shadow, n: u32, size: [u32; 2]) -> Vec<u32> {
    (0..size[0] * size[1])
        .map(|i| {
            let light = shadow.light(road, ((i % size[0]) as f32 + 0.5) / size[0] as f32, ((i / size[0]) as f32 + 0.5) / size[1] as f32);
            let noise = ((i ^ n.wrapping_mul(0x9E37_79B9)).wrapping_mul(0x85EB_CA6B) ^ i >> 7).wrapping_mul(0xC2B2_AE35) >> 16;
            let light = light + (noise as f32 / 32768.0 - 1.0) * if n == 0 { 0.0 } else { shadow.noise };
            ((light.clamp(0.0, 1.0) * 1023.0) as u32) * 0x10_0401 | 3 << 30
        })
        .collect()
}

/// A shadow stays with its car, wherever the car goes, and is not drawn again on the road behind it. Only where `FRUKI_MOTOR_FSR_PATH` names AMD's folder.
#[test]
fn the_library_leaves_a_cars_shadow_under_it() {
    let Some(folder) = std::env::var_os("FRUKI_MOTOR_FSR_PATH").map(PathBuf::from).filter(|f| f.join(PART).is_file()) else { return };
    let Some(gpu) = Gpu::get() else { return };
    let library: &'static Library = Box::leak(Box::new(load(&folder).unwrap().0));
    let format = DXGI_FORMAT_R10G10B10A2_UNORM;
    // Of each thousand places around the shadow, how many are far from the picture there would have been in between. The camera and the car go so many
    // meters with every frame.
    let off = |with: bool, size: [u32; 2], drives: f32, aside: f32, shadow: Shadow| {
        let texture = |flags| generate::texture(&gpu.device, &plain(size, format, flags)).unwrap();
        let (copies, picture, into) = (copies(&gpu, size), texture(D3D12_RESOURCE_FLAG_NONE), [texture(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)]);
        let said = Said { render: size, vectors_size: size, planes: PLANES, fov: DEGREES.to_radians(), ..generate::tests::SAID_LARGE };
        let made = Generation::of(library, &gpu.device, For { size, format, render: size }, marks(&said, format, false)).unwrap();
        for n in 0..5 {
            let of = |v: f32| [n as f32 * v, (n as f32 - 1.0) * v];
            let road = Road { at: of(drives), aside: of(aside), ..Road::STILL };
            let [depth, moved, _] = road.gives(size);
            fill(&gpu, &copies.depth, DXGI_FORMAT_R32_FLOAT, size, &depth);
            fill(&gpu, &copies.vectors, DXGI_FORMAT_R16G16_FLOAT, size, &moved);
            fill(&gpu, &picture, format, size, &painted(&road, &shadow, n + 1, size));
            let (view, last) = (road.view(0), road.view(1));
            let inputs = Inputs { copies: copies.clone(), said, view: Some(view), consumed: Default::default() };
            let earlier = Some(&last).filter(|_| with);
            let work = Work { swap_chain: std::ptr::null_mut(), picture: &picture, into: &into, inputs: &inputs, view: &view, earlier, milliseconds: 25.0, reset: n == 0, bright: false };
            let mut done = Ok(());
            // SAFETY: an open list; everything lives until it has run.
            gpu.run(|list| done = unsafe { made.record(list, &work) });
            done.unwrap();
        }
        let between = |v: f32| [3.5 * v, 2.5 * v];
        let real = painted(&Road { at: between(drives), aside: between(aside), ..Road::STILL }, &shadow, 0, size);
        let made = words(&gpu, &into[0], format, size);
        // (The car's back ends at three quarters of the height.)
        let [wide, high] = size;
        let around: Vec<usize> = (high * 3 / 4..high).flat_map(|y| (wide / 4..wide).map(move |x| (y * wide + x) as usize)).collect();
        let far = around.iter().filter(|&&i| (made[i] & 1023).abs_diff(real[i] & 1023) > 80).count() * 1000 / around.len();
        println!("{size:?}, {drives} m and {aside} m aside, the camera before {with}, {shadow:?}: {far} of 1000");
        far
    };
    let hard = Shadow { right: 1.1, soft: 0.0, left: 0.1, noise: 0.0, stands: false };
    let soft = Shadow { soft: 0.4, ..hard };
    // As low sun throws it, past the car's side, with a soft edge and noise.
    let wide = Shadow { right: 3.0, noise: 0.04, ..soft };
    let (small, large) = ([1280, 720], [1920, 1080]);
    assert!(off(false, small, 1.0, 0.0, hard) > 100, "the library sees to shadows itself by now");
    // (With each place looked at by itself, for what is right above it, they were 4, 7, 1, 18, 50, 60, 180, 82, 260, 55, 51 and 123 of a thousand.)
    for (size, drives, aside, shadow, most) in [
        (small, 0.05, 0.0, hard, 2),
        (small, 0.1, 0.0, hard, 2),
        (small, 0.2, 0.0, wide, 3),
        (small, 0.3, 0.0, hard, 3),
        (small, 0.3, 0.0, wide, 20),
        (small, 0.6, 0.0, soft, 15),
        (small, 0.6, 0.0, wide, 80),
        (small, 1.0, 0.0, hard, 15),
        (small, 1.0, 0.0, wide, 90),
        (small, 0.0, 0.25, hard, 25),
        (small, 0.5, 0.25, soft, 15),
        (large, 0.5, 0.25, wide, 30),
    ] {
        let far = off(true, size, drives, aside, shadow);
        assert!(far <= most, "{size:?}, {drives} m and {aside} m aside, {shadow:?}: {far} of 1000 are far off");
    }
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{}", complaints.join(" | "));
}

/// Where nothing goes over the road no movement changes: with a camera that stands, drives and turns, over a road with stripes and noise, or slowly behind
/// a car over the shadow of something that stands.
#[test]
fn movements_without_a_moving_shadow_stay_as_they_are() {
    let Some(gpu) = Gpu::get() else { return };
    const SIZE: [u32; 2] = [1280, 720];
    let (format, copies) = (DXGI_FORMAT_R10G10B10A2_UNORM, copies(&gpu, SIZE));
    let picture = generate::texture(&gpu.device, &plain(SIZE, format, D3D12_RESOURCE_FLAG_NONE)).unwrap();
    let said = Said { render: SIZE, vectors_size: SIZE, ..generate::tests::SAID_LARGE };
    let soft = Shadow { right: 3.0, soft: 0.4, left: 0.2, noise: 0.02, stands: false };
    let hard = Shadow { soft: 0.0, noise: 0.0, stands: true, ..soft };
    for (what, drives, turns, car, shadow) in [
        ("stands", 0.0, 0.0, 0.0, soft),
        ("turns", 0.0, 0.02, 0.0, soft),
        ("drives and turns, no car", 0.8, 0.01, 1000.0, soft),
        ("drives over a shadow", 0.05, 0.0, 0.0, hard),
        ("drives over a shadow", 0.1, 0.0, 0.0, hard),
        ("drives over a shadow", 0.2, 0.0, 0.0, hard),
    ] {
        let mut distances = Distances::default();
        for n in 1..4 {
            let of = |v: f32| [n as f32 * v, (n as f32 - 1.0) * v];
            let road = Road { at: of(drives), aside: [car; 2], turned: of(turns), ..Road::STILL };
            let [depth, moved, _] = road.gives(SIZE);
            fill(&gpu, &copies.depth, DXGI_FORMAT_R32_FLOAT, SIZE, &depth);
            fill(&gpu, &copies.vectors, DXGI_FORMAT_R16G16_FLOAT, SIZE, &moved);
            fill(&gpu, &picture, format, SIZE, &painted(&road, &shadow, n, SIZE));
            let words_of = distance_words(&said, &road.view(0), &road.view(1)).unwrap();
            let mut made = Err(String::new());
            gpu.run(|list| made = distances.record(list, &copies, &picture, Some(&words_of), &said, SRGB));
            let got = words(&gpu, &made.unwrap().unwrap()[1], DXGI_FORMAT_R16G16_FLOAT, SIZE);
            let others = got.iter().zip(&moved).filter(|(a, b)| a != b).count();
            assert!(others == 0, "{what}, {drives} m, frame {n}: {others} are others");
        }
    }
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{}", complaints.join(" | "));
}

#[test]
fn shadows_are_looked_for_in_about_as_many_rows_whatever_is_drawn() {
    assert_eq!([240, 360, 539, 540, 635, 720, 960, 1080, 1440, 2160].map(each), [1, 1, 1, 2, 2, 2, 3, 3, 4, 6]);
}

/// The camera stands, and so do thin posts before the shadow of a car that crosses: the shadow gets the car's movement from the first frame on that has
/// one before it, and the posts keep theirs. So does a road with paint on it, which would be torn.
#[test]
fn a_shadow_that_crosses_leaves_posts_and_paint_where_they_are() {
    let Some(gpu) = Gpu::get() else { return };
    const SIZE: [u32; 2] = [1920, 1080];
    let (format, copies) = (DXGI_FORMAT_R10G10B10A2_UNORM, copies(&gpu, SIZE));
    let picture = generate::texture(&gpu.device, &plain(SIZE, format, D3D12_RESOURCE_FLAG_NONE)).unwrap();
    let said = Said { render: SIZE, vectors_size: SIZE, ..generate::tests::SAID_LARGE };
    let library: &'static Library = Box::leak(Box::new(Library { create, destroy, query, dispatch, configure }));
    let shadow = Shadow { right: 3.0, soft: 0.4, left: 0.1, noise: 0.0, stands: false };
    let mut made = Generation { library, context: 0, format, size: SIZE, next: AtomicU64::new(0), distances: Mutex::default() };
    for (painted, reset) in [(false, true), (false, false), (true, true), (true, false)] {
        if reset {
            made.distances = Mutex::default();
        }
        let n = f32::from(!reset);
        let road = Road { aside: [n * 0.25, (n - 1.0) * 0.25], posts: true, painted, ..Road::STILL };
        let [depth, moved, _] = road.gives(SIZE);
        fill(&gpu, &copies.depth, DXGI_FORMAT_R32_FLOAT, SIZE, &depth);
        fill(&gpu, &copies.vectors, DXGI_FORMAT_R16G16_FLOAT, SIZE, &moved);
        fill(&gpu, &picture, format, SIZE, &self::painted(&road, &shadow, 0, SIZE));
        let view = road.view(0);
        let inputs = Inputs { copies: copies.clone(), said, view: Some(view), consumed: Default::default() };
        let work = Work { swap_chain: std::ptr::null_mut(), picture: &picture, into: &[], inputs: &inputs, view: &view, earlier: Some(&view), milliseconds: 25.0, reset, bright: false };
        let mut ours = None;
        gpu.run(|list| ours = made.distances(list, &work));
        assert_eq!(ours.is_none(), reset);
        let Some([_, vectors]) = ours else { continue };
        let got = words(&gpu, &vectors, DXGI_FORMAT_R16G16_FLOAT, SIZE);
        // (What stands nearer than the road, and what was the road's before.)
        let others = |on: bool| (0..got.len()).filter(|&i| got[i] != moved[i] && road.sees(((i as u32 % SIZE[0]) as f32 + 0.5) / SIZE[0] as f32, ((i as u32 / SIZE[0]) as f32 + 0.5) / SIZE[1] as f32).2 == on).count();
        let (road_moves, posts_move) = (others(true), others(false));
        println!("paint {painted}: {road_moves} places of the road go with the car, and {posts_move} of the posts");
        assert!(if painted { road_moves < 2000 } else { road_moves > 12_000 }, "paint {painted}: {road_moves} places of the road go with the car");
        assert!(posts_move < 20, "{posts_move} places of the posts go with the shadow");
    }
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{}", complaints.join(" | "));
}

/// What a frame's depth and movements take of the card's time.
#[test]
#[ignore = "a measurement"]
fn what_depth_and_movements_for_the_library_cost() {
    let Some(gpu) = Gpu::get() else { return };
    let format = DXGI_FORMAT_R10G10B10A2_UNORM;
    let shadow = Shadow { right: 3.0, soft: 0.4, left: 0.2, noise: 0.02, stands: false };
    // (Many in one list, so that the card does not rest in between.)
    const TIMES: u32 = 24;
    let mut queries: Option<ID3D12QueryHeap> = None;
    // SAFETY: plain creations and questions.
    let rate = unsafe {
        gpu.device.CreateQueryHeap(&D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: TIMES, NodeMask: 0 }, &mut queries).unwrap();
        gpu.queue.GetTimestampFrequency().unwrap() as f64
    };
    let (queries, times) = (queries.unwrap(), committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, u64::from(TIMES) * 8, D3D12_RESOURCE_FLAG_NONE));
    for size in [[1280, 720], [1920, 1080], [2560, 1440]] {
        let copies = copies(&gpu, size);
        let pictures = [0; 2].map(|_| generate::texture(&gpu.device, &plain(size, format, D3D12_RESOURCE_FLAG_NONE)).unwrap());
        let said = Said { render: size, vectors_size: size, ..generate::tests::SAID_LARGE };
        for (what, drives) in [("stands", 0.0), ("drives behind a car", 0.6)] {
            // (The two pictures in turn: what changes between them does so each time.)
            let road = Road { at: [drives, 0.0], ..Road::STILL };
            let [depth, moved, _] = road.gives(size);
            fill(&gpu, &copies.depth, DXGI_FORMAT_R32_FLOAT, size, &depth);
            fill(&gpu, &copies.vectors, DXGI_FORMAT_R16G16_FLOAT, size, &moved);
            for (n, picture) in (0..).zip(&pictures) {
                fill(&gpu, picture, format, size, &painted(&Road { at: [n as f32 * drives; 2], ..Road::STILL }, &shadow, n + 1, size));
            }
            let (words_of, mut distances) = (distance_words(&said, &road.view(0), &road.view(1)).unwrap(), Distances::default());
            let mut all = Vec::new();
            for round in 0..20 {
                // SAFETY: an open list; everything lives until it has run.
                gpu.run(|list| unsafe {
                    for n in 0..TIMES / 2 {
                        distances.record(list, &copies, &pictures[0], Some(&words_of), &said, SRGB).unwrap();
                        list.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, n * 2);
                        distances.record(list, &copies, &pictures[1], Some(&words_of), &said, SRGB).unwrap();
                        list.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, n * 2 + 1);
                    }
                    list.ResolveQueryData(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 0, TIMES, &times, 0);
                });
                let t: Vec<u64> = gpu.read_buffer(&times, 0, u64::from(TIMES) * 8).chunks(8).map(|b| u64::from_le_bytes(b.try_into().unwrap())).collect();
                if round > 4 {
                    all.extend(t.chunks(2).map(|t| (t[1] - t[0]) as f64 / rate * 1e3));
                }
            }
            all.sort_by(f64::total_cmp);
            println!("{size:?}, {what}: {:.3} ms, at least {:.3}", all[all.len() / 2], all[0]);
        }
    }
}

/// What programs may write to is handed over as a copy with the same in it; the copy is made once, and what is plain already stays itself.
#[test]
fn what_programs_may_write_to_goes_over_as_a_plain_copy() {
    let Some(gpu) = Gpu::get() else { return };
    const SIZE: [u32; 2] = [64, 32];
    let open = passes::texture(&gpu.device, SIZE, DXGI_FORMAT_R32_FLOAT).unwrap();
    let all: Vec<u32> = (0..SIZE[0] * SIZE[1]).map(|n| (n as f32).to_bits()).collect();
    fill(&gpu, &open, DXGI_FORMAT_R32_FLOAT, SIZE, &all);
    let mut distances = Distances::default();
    let mut given = Vec::new();
    for _ in 0..2 {
        gpu.run(|list| given.push(distances.plainly(&gpu.device, list, open.clone()).unwrap()));
    }
    // SAFETY: a plain question.
    let flags = unsafe { given[0].GetDesc() }.Flags;
    assert!(given[0] == given[1] && given[0] != open && !flags.contains(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS));
    gpu.run(|list| given.push(distances.plainly(&gpu.device, list, given[0].clone()).unwrap()));
    assert!(given[2] == given[0]);
    assert_eq!(words(&gpu, &given[0], DXGI_FORMAT_R32_FLOAT, SIZE), all);
    assert_eq!(gpu.complaints(), Vec::<String>::new());
}

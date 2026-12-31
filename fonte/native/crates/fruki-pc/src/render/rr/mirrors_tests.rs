//! What stands between two frames beside a mirror as the camera goes by, against the picture there would have been; and which places keep their movement.
use super::super::super::fsr::generated::tests::{fill_with, half, made_between, words};
use super::super::super::generate::{Copies, Said, plain, tests as generated};
use super::super::super::testgpu::{Gpu, committed};
use super::*;

const SIZE: [u32; 2] = [1280, 720];
const PLANES: [f32; 2] = [10_000.0, 0.05];
const DEGREES: f32 = 50.0;
const ASPECT: f32 = 16.0 / 9.0;

type V = [f32; 3];

fn along(o: V, d: V, far: f32) -> V {
    std::array::from_fn(|i| o[i] + d[i] * far)
}

fn dot(a: V, b: V) -> f32 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

fn unit(v: V) -> V {
    v.map(|x| x / dot(v, v).sqrt())
}

/// Soft patches, which are gone where they would be smaller than a place of the picture.
fn patches(a: f32, b: f32, wide: f32, far: f32) -> f32 {
    let left = (1.0 - far * 0.004 / wide).clamp(0.0, 1.0);
    0.5 + 0.5 * left * (a / wide * 6.283).sin() * (b / wide * 6.283).sin()
}

/// What lies before the camera, all of which mirrors in its way what is around.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Scene {
    /// A mirror in a wall 7 m ahead. What it shows is 8 m behind the camera, and a post nearer than that.
    Mirror,
    /// Dark windows along a street the camera drives down, 4 m beside it. Across the street stands another house.
    Windows,
    /// The mirror as glass, through which one sees.
    Pane,
    /// Standing water on a street, from 14 m on, with lamps and a house behind it.
    Puddle,
    /// A floor that mirrors half of the light and has as much colour.
    Polished,
    Matt,
    /// A street that is smooth here and rough there.
    Wet,
    /// A round thing as a car's side is, with paint or of bare metal.
    Paint,
    Chrome,
    /// The mirror on the back of a lorry the camera drives behind.
    Carried,
    /// Standing water all along a street, and a car driven behind on it, 20 m ahead.
    Behind,
}

/// A place: how far, the way it faces, its colour, how much of the light it mirrors head on, how rough it is.
struct Place {
    far: f32,
    faces: V,
    colour: f32,
    mirrors: f32,
    rough: f32,
    /// How light its colour is made by what falls on it.
    lit: f32,
}

impl Scene {
    /// What is around, without what mirrors: how far, and how light.
    fn around(self, o: V, d: V) -> (f32, f32) {
        let mut best = (1e4, 0.75 - 0.3 * d[1].clamp(0.0, 1.0));
        let mut see = |far: f32, light: &dyn Fn(V) -> Option<f32>| {
            if far > 1e-3 && far < best.0 && let Some(light) = light(along(o, d, far)) {
                best = (far, light);
            }
        };
        see(-o[1] / d[1], &|p| Some(0.15 + 0.35 * patches(p[0], p[2], 1.5, -o[1] / d[1])));
        if self == Scene::Windows {
            see((-12.0 - o[0]) / d[0], &|p| Some(0.1 + 0.8 * patches(p[1], p[2], 2.0, 20.0)));
        }
        see((8.0 - o[2]) / d[2], &|p| Some(0.1 + 0.8 * patches(p[0], p[1], 1.2, 8.0)));
        see((2.0 - o[2]) / d[2], &|p| (0.5..0.9).contains(&p[0]).then_some(0.95));
        see((-60.0 - o[2]) / d[2], &|p| (p[1] < 14.0).then(|| 0.1 + 0.8 * patches(p[0], p[1], 3.0, 60.0)));
        see((-35.0 - o[2]) / d[2], &|p| (p[1] < 9.0 && p[0].rem_euclid(5.0) < 0.4).then_some(0.95));
        best
    }

    /// What the camera at `o` sees that way. None: only what is around.
    fn place(self, o: V, d: V) -> Option<Place> {
        let (ground, wall) = (-o[1] / d[1], (-7.0 - o[2]) / d[2]);
        let matt = |far, faces, lit| Place { far, faces, colour: 0.3, mirrors: 0.04, rough: 0.8, lit };
        let floor = |rough: f32, colour: f32, mirrors: f32| {
            let [x, _, z] = along(o, d, ground);
            (ground > 0.0).then(|| Place { far: ground, faces: [0.0, 1.0, 0.0], colour, mirrors, rough, lit: 0.3 + 1.2 * patches(x, z, 1.0, ground) })
        };
        let street = || floor(0.8, 0.3, 0.04);
        match self {
            Scene::Mirror | Scene::Pane | Scene::Carried => {
                let wall = if self == Scene::Carried { -7.0 / d[2] } else { wall };
                if wall > ground && ground > 0.0 {
                    return street();
                }
                let [x, y, _] = along(o, d, wall);
                let within = x.abs() < 2.5 && (0.4..2.9).contains(&y);
                let faces = [0.0, 0.0, 1.0];
                Some(if within { Place { far: wall, faces, colour: 0.0, mirrors: 0.9, rough: 0.0, lit: 0.0 } } else { matt(wall, faces, 0.3 + 1.2 * patches(x, y, 0.8, 7.0)) })
            }
            Scene::Windows => {
                let side = (4.0 - o[0]) / d[0];
                if side < 0.0 || side > ground && ground > 0.0 {
                    return if ground > 0.0 && along(o, d, ground)[0] > -12.0 { street() } else { None };
                }
                let [_, y, z] = along(o, d, side);
                let faces = [-1.0, 0.0, 0.0];
                let within = (0.6..3.0).contains(&y) && z.rem_euclid(5.0) < 3.8;
                Some(if within { Place { far: side, faces, colour: 0.01, mirrors: 0.6, rough: 0.05, lit: 0.8 } } else { matt(side, faces, 0.3 + 1.2 * patches(y, z, 0.8, side)) })
            }
            Scene::Puddle => {
                let [x, _, z] = along(o, d, ground);
                if x.abs() < 4.0 && (-26.0..-14.0).contains(&z) { floor(0.03, 0.03, 0.04) } else { street() }
            }
            Scene::Behind => {
                let far = -20.0 / d[2];
                let [x, y, _] = along(o, d, far);
                if x.abs() < 1.0 && (0.0..1.4).contains(&y) {
                    return Some(Place { colour: 0.95, ..matt(far, [0.0, 0.0, 1.0], 1.0) });
                }
                if along(o, d, ground)[0].abs() < 4.0 { floor(0.03, 0.03, 0.04) } else { street() }
            }
            Scene::Polished => floor(0.03, 0.3, 0.45),
            Scene::Matt => street(),
            Scene::Wet => {
                let [x, _, z] = along(o, d, ground);
                floor(0.3 * patches(x, z, 2.5, 0.0), 0.05, 0.04)
            }
            Scene::Paint | Scene::Chrome => {
                let to = [-o[0], 1.0 - o[1], -6.0 - o[2]];
                let (near, away) = (dot(to, d), dot(to, to));
                let under = near * near - away + 1.0;
                if under < 0.0 {
                    return street();
                }
                let far = near - under.sqrt();
                let p = along(o, d, far);
                let faces = [p[0], p[1] - 1.0, p[2] + 6.0];
                let (colour, mirrors) = if self == Scene::Paint { (0.3, 0.05) } else { (0.0, 0.9) };
                Some(Place { far, faces, colour, mirrors, rough: 0.03, lit: 0.9 })
            }
        }
    }

    /// The camera of the picture at that time, in frames.
    fn eye(self, time: f32) -> V {
        let [x, z] = match self {
            Scene::Mirror | Scene::Pane => [0.15, -0.03],
            Scene::Paint | Scene::Chrome => [0.12, 0.0],
            Scene::Windows => [0.0, -0.3],
            Scene::Carried => [0.0, -0.5],
            Scene::Behind => [0.0, -0.7],
            _ => [0.3, -0.25],
        };
        [(time - 3.0) * x, 1.6, (time - 3.0) * z]
    }

    fn picture(self, time: f32, size: [u32; 2]) -> Drawn {
        let (eye, before) = (self.eye(time), self.eye(time - 1.0));
        let tan = (DEGREES.to_radians() / 2.0).tan();
        let mut all = Drawn::default();
        let put = |to: &mut Vec<u8>, v: &[f32]| v.iter().for_each(|&v| to.extend((half(v) as u16).to_le_bytes()));
        for (y, x) in (0..size[1]).flat_map(|y| (0..size[0]).map(move |x| (y, x))) {
            let at = [(x as f32 + 0.5) / size[0] as f32, (y as f32 + 0.5) / size[1] as f32];
            let d = unit([(at[0] * 2.0 - 1.0) * tan * ASPECT, (1.0 - at[1] * 2.0) * tan, -1.0]);
            let place = self.place(eye, d);
            let (far, light) = self.around(eye, d);
            let far = place.as_ref().map_or(far, |p| p.far);
            let (mut light, mut mirrors, mut went) = (light, 0.0, 65504.0);
            if let Some(p) = &place {
                let head_on = -dot(p.faces, d);
                mirrors = p.mirrors + (1.0 - p.mirrors) * (1.0 - head_on).clamp(0.0, 1.0).powi(5);
                let (gone, seen) = self.around(along(eye, d, far), std::array::from_fn(|i| d[i] + 2.0 * head_on * p.faces[i]));
                went = if gone < 1e4 { gone } else { 65504.0 };
                // (A rough one shows a mean of it.)
                light = p.colour * p.lit + mirrors * if p.rough > 0.4 { 0.45 } else { seen };
            }
            let p = along(eye, d, far);
            // (What is driven behind goes as the camera does.)
            let carried = matches!(self, Scene::Carried | Scene::Behind) && place.is_some() && p[1] > 0.01;
            let before = if carried { eye } else { before };
            let (ahead, was) = (eye[2] - p[2], before[2] - p[2]);
            let then = [(p[0] - before[0]) / was / tan / ASPECT / 2.0 + 0.5, 0.5 - (p[1] - before[1]) / was / tan / 2.0];
            all.depth.extend(((PLANES[1] * PLANES[0] / ahead - PLANES[1]) / (PLANES[0] - PLANES[1])).to_le_bytes());
            put(&mut all.vectors, &[(then[0] - at[0]) * size[0] as f32, (then[1] - at[1]) * size[1] as f32]);
            let (colour, rough, faces) = place.as_ref().map_or((0.0, 0.0, [0.0; 3]), |p| (p.colour, p.rough, p.faces));
            put(&mut all.guides[0], &[colour, colour, colour, 1.0]);
            put(&mut all.guides[1], &[mirrors, mirrors, mirrors, 1.0]);
            put(&mut all.guides[2], &[faces[0], faces[1], faces[2], rough]);
            put(&mut all.guides[3], &[went]);
            all.only_mirrors.push(place.is_some_and(|p| p.rough < 0.1 && mirrors > 0.5 && p.colour < 0.05));
            let grey = (light.clamp(0.0, 1.0) * 1023.0) as u32 * 0x10_0401 | 3 << 30;
            all.picture.push(grey);
        }
        all
    }
}

#[derive(Default)]
struct Drawn {
    picture: Vec<u32>,
    depth: Vec<u8>,
    vectors: Vec<u8>,
    guides: [Vec<u8>; 4],
    only_mirrors: Vec<bool>,
}

/// The same camera, as Ray Reconstruction knows it.
fn view(eye: V) -> View {
    let mut words = [0f32; VIEW / 4];
    for i in 0..4 {
        (words[5 * i], words[32 + 5 * i]) = (1.0, 1.0);
    }
    let (tan, [far, near]) = ((DEGREES.to_radians() / 2.0).tan(), PLANES);
    (words[16], words[21], words[26], words[27], words[30]) = (1.0 / tan / ASPECT, 1.0 / tan, near / (far - near), -1.0, near * far / (far - near));
    words[48..51].copy_from_slice(&eye.map(|v| -v));
    let mut bytes = [0; VIEW];
    bytes.chunks_exact_mut(4).zip(words).for_each(|(b, w)| b.copy_from_slice(&w.to_le_bytes()));
    View::of(&bytes).unwrap()
}

/// The textures of a frame, on the card.
struct Card {
    copies: Arc<Copies>,
    guides: Guides,
    motion: ID3D12Resource,
    glass: Option<ID3D12Resource>,
    size: [u32; 2],
}

impl Card {
    fn new(gpu: &Gpu, size: [u32; 2], glass: bool) -> Card {
        let own = |format| generate::texture(&gpu.device, &plain(size, format, D3D12_RESOURCE_FLAG_NONE)).unwrap();
        let of = [41, 34].map(|format| (u64::from(size[0]), size[1], format));
        let copies = Arc::new(Copies { depth: own(DXGI_FORMAT_R32_FLOAT), vectors: own(DXGI_FORMAT_R16G16_FLOAT), of });
        let guides = FORMATS.map(|f| texture(&gpu.device, size, f).unwrap());
        let layer = glass.then(|| own(DXGI_FORMAT_R32G32_UINT));
        Card { copies, guides, motion: texture(&gpu.device, size, motion::FORMAT).unwrap(), glass: layer, size }
    }

    fn said(&self) -> Said {
        Said { render: self.size, vectors_size: self.size, planes: PLANES, fov: DEGREES.to_radians(), ..generated::SAID_LARGE }
    }

    /// What generators get of the frame at that time. `with`: the movements for mirrors.
    fn gives(&self, gpu: &Gpu, scene: Scene, time: f32, drawn: &Drawn, with: bool) -> Inputs {
        fill_with(gpu, &self.copies.depth, DXGI_FORMAT_R32_FLOAT, self.size, &drawn.depth);
        fill_with(gpu, &self.copies.vectors, DXGI_FORMAT_R16G16_FLOAT, self.size, &drawn.vectors);
        self.guides.iter().zip(&drawn.guides).zip(FORMATS).for_each(|((to, bytes), format)| fill_with(gpu, to, format, self.size, bytes));
        if let Some(layer) = &self.glass {
            let words = drawn.depth.chunks_exact(4).zip(&drawn.only_mirrors).flat_map(|(near, &pane)| [if pane { 0x80_0800u32 } else { 0 }.to_le_bytes(), near.try_into().unwrap()]);
            fill_with(gpu, layer, DXGI_FORMAT_R32G32_UINT, self.size, &words.flatten().collect::<Vec<_>>());
        }
        let eye = scene.eye(time);
        let sees = generated::view_with(eye, PLANES[1], PLANES[0], DEGREES, ASPECT);
        let mut inputs = Inputs { copies: self.copies.clone(), said: self.said(), view: Some(sees), consumed: Default::default() };
        if with {
            gpu.run(|list| {
                let (now, before) = (view(eye), view(scene.eye(time - 1.0)));
                let depth = (&self.copies.depth, DXGI_FORMAT_R32_FLOAT);
                let from = motion::From { reflector: depth, depth, vectors: (&self.copies.vectors, DXGI_FORMAT_R16G16_FLOAT), guides: &self.guides, hits: 0 };
                turn(list, &self.motion, Is::Home, Is::Written);
                motion::record(&gpu.device, list, &from, &now, Some(&before), [1.0; 2], &self.motion, self.size).unwrap();
                turn(list, &self.motion, Is::Written, Is::Home);
                self.tells(list, &mut inputs, [now, before]);
            });
        }
        inputs
    }

    fn tells(&self, list: &ID3D12GraphicsCommandList7, inputs: &mut Inputs, [now, before]: [View; 2]) {
        let known = (self.guides.clone(), self.motion.clone(), before);
        let depth = (&self.copies.depth, DXGI_FORMAT_R32_FLOAT);
        generate::other_movements(list, inputs, |device, own, to| record(device, list, own, depth, (&known, &now), self.glass.as_ref(), (self.size, [1.0; 2]), to)).unwrap();
    }
}

/// Of each thousand places that only mirror, and of all others, how many are far from the picture there would have been in between; without and with the
/// movements for mirrors. None: AMD's library is not there.
fn off(gpu: &Gpu, scene: Scene) -> Option<[[usize; 2]; 2]> {
    let card = Card::new(gpu, SIZE, false);
    let frames: Vec<Drawn> = (0..5).map(|n| scene.picture(n as f32, SIZE)).collect();
    let real = scene.picture(3.5, SIZE);
    let mut all = [[0; 2]; 2];
    for (with, all) in [false, true].into_iter().zip(&mut all) {
        let made = made_between(gpu, SIZE, 5, |n, picture| {
            let drawn = &frames[n as usize];
            fill_with(gpu, picture, DXGI_FORMAT_R10G10B10A2_UNORM, SIZE, &drawn.picture.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>());
            card.gives(gpu, scene, n as f32, drawn, with)
        })?;
        let (mut sums, mut counts) = ([0; 2], [0; 2]);
        for ((a, b), &only) in made.iter().zip(&real.picture).zip(&real.only_mirrors) {
            let (apart, which) = ((a & 1023).abs_diff(b & 1023), usize::from(!only));
            counts[which] += 1;
            sums[which] += apart;
            all[which] += usize::from(apart > 80);
        }
        let mean = [0, 1].map(|i| f64::from(sums[i]) / f64::from(counts[i].max(1)) / 10.23);
        *all = [0, 1].map(|i| all[i] * 1000 / (counts[i].max(1) as usize));
        println!("{scene:?}, mirrors told {with}: of 1000 places that mirror {} are far off (mean {:.2} %), of 1000 others {} ({:.2} %)", all[0], mean[0], all[1], mean[1]);
        if scene == Scene::Behind {
            // (Its back ends at row 421, and as much as came out from under it since the last frame is 2 rows.)
            let under = (423..450).flat_map(|y| (602..678).map(move |x| y * SIZE[0] as usize + x));
            assert_eq!(under.filter(|&i| (made[i] & 1023).abs_diff(real.picture[i] & 1023) > 80).count(), 0, "the car is on the water below it once more");
        }
    }
    Some(all)
}

/// Only where `FRUKI_MOTOR_FSR_PATH` names AMD's folder.
#[test]
fn what_a_mirror_shows_is_where_it_belongs_in_between() {
    let Some(gpu) = Gpu::get() else { return };
    for (scene, least, most) in [(Scene::Mirror, 150, 30), (Scene::Windows, 300, 80), (Scene::Puddle, 110, 80), (Scene::Wet, 0, 0), (Scene::Behind, 0, 55)] {
        let Some([[before, beside], [now, beside_now]]) = off(&gpu, scene) else { return };
        assert!(before >= least, "{scene:?}: the library sees to mirrors itself by now: {before}");
        assert!(now <= most && beside_now <= beside + 1, "{scene:?}: {now} of 1000 are far off, and {beside_now} beside it, not {beside}");
    }
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{}", complaints.join(" | "));
}

/// What is matt, half mirrors, is wet, round, glass or moves itself keeps the engine's movement, bit for bit.
#[test]
fn only_flat_mirrors_get_another_movement() {
    let Some(gpu) = Gpu::get() else { return };
    let four = |bytes: &[u8]| -> Vec<u32> { bytes.chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect() };
    // Of a hundred that only mirror, how many get another at least. (Those at an edge do not, or where both movements are the same.)
    let mirrors = [(Scene::Mirror, 90), (Scene::Windows, 60), (Scene::Puddle, 75), (Scene::Behind, 50)];
    let others = [Scene::Wet, Scene::Pane, Scene::Polished, Scene::Matt, Scene::Paint, Scene::Chrome, Scene::Carried].map(|scene| (scene, 0));
    for (scene, least) in mirrors.into_iter().chain(others) {
        let (card, drawn) = (Card::new(&gpu, SIZE, scene == Scene::Pane), scene.picture(3.0, SIZE));
        let inputs = card.gives(&gpu, scene, 3.0, &drawn, true);
        let own = four(&drawn.vectors);
        assert_eq!(words(&gpu, &card.copies.vectors, DXGI_FORMAT_R16G16_FLOAT, SIZE), own, "the engine's copy is another");
        let got = words(&gpu, &inputs.copies.vectors, DXGI_FORMAT_R16G16_FLOAT, SIZE);
        let mut others = [0; 2];
        got.iter().zip(&own).zip(&drawn.only_mirrors).filter(|((a, b), _)| a != b).for_each(|(_, &only)| others[usize::from(only)] += 1);
        let mirrors = drawn.only_mirrors.iter().filter(|m| **m).count();
        println!("{scene:?}: {} of {mirrors} mirroring places and {} others have another movement", others[1], others[0]);
        assert!(others[1] * 100 >= mirrors * least && (least > 0 || others[1] == 0), "{scene:?}");
        // (A wet street may be a mirror in a place or two.)
        assert!(others[0] <= if scene == Scene::Wet { 20 } else { 0 }, "{scene:?}");
    }
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{}", complaints.join(" | "));
}

/// Movements of another size than the last do not take those from a list that may still write them.
#[test]
fn movements_left_for_others_stay_until_lists_have_run() {
    let Some(gpu) = Gpu::get() else { return };
    let gives = |size| {
        let (card, eye) = (Card::new(&gpu, size, false), view([0.0; 3]));
        let mut inputs = Inputs { copies: card.copies.clone(), said: card.said(), view: None, consumed: Default::default() };
        gpu.run(|list| card.tells(list, &mut inputs, [eye; 2]));
        Arc::downgrade(&inputs.copies)
    };
    let first = gives([320, 180]);
    gives([640, 360]);
    assert!(first.upgrade().is_some(), "they are gone at once");
}

/// What it takes of the card's time and memory.
#[test]
#[ignore = "a measurement"]
fn what_movements_for_mirrors_cost() {
    let Some(gpu) = Gpu::get() else { return };
    // (Many in one list, so that the card does not rest in between.)
    const TIMES: u32 = 32;
    let mut queries: Option<ID3D12QueryHeap> = None;
    // SAFETY: plain creations and questions.
    let rate = unsafe {
        gpu.device.CreateQueryHeap(&D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: TIMES, NodeMask: 0 }, &mut queries).unwrap();
        gpu.queue.GetTimestampFrequency().unwrap() as f64
    };
    let (queries, times) = (queries.unwrap(), committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, u64::from(TIMES) * 8, D3D12_RESOURCE_FLAG_NONE));
    for size in [[1920, 1080], [2560, 1440], [3840, 2160]] {
        for (scene, all_of_it) in [(Scene::Matt, false), (Scene::Puddle, false), (Scene::Windows, false), (Scene::Mirror, false), (Scene::Mirror, true)] {
            let (card, mut drawn) = (Card::new(&gpu, size, true), scene.picture(3.0, size));
            if all_of_it {
                // (As the place in the middle, all of them.)
                let middle = ((size[1] / 2 * size[0] + size[0] / 2) * 8) as usize;
                for guide in &mut drawn.guides[..3] {
                    *guide = guide[middle..middle + 8].repeat(guide.len() / 8);
                }
            }
            // (No glass before it: the layer is there and empty.)
            let mirrors = drawn.only_mirrors.iter().filter(|m| **m).count() * 100 / drawn.only_mirrors.len();
            drawn.only_mirrors.fill(false);
            let mut inputs = card.gives(&gpu, scene, 3.0, &drawn, true);
            let mut all = Vec::new();
            for round in 0..20 {
                // SAFETY: an open list; everything lives until it has run.
                gpu.run(|list| unsafe {
                    for n in 0..TIMES {
                        inputs.copies = card.copies.clone();
                        card.tells(list, &mut inputs, [3.0, 2.0].map(|time| view(scene.eye(time))));
                        list.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, n);
                    }
                    list.ResolveQueryData(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 0, TIMES, &times, 0);
                });
                let t: Vec<u64> = gpu.read_buffer(&times, 0, u64::from(TIMES) * 8).chunks(8).map(|b| u64::from_le_bytes(b.try_into().unwrap())).collect();
                if round > 4 {
                    all.extend(t.windows(2).map(|t| (t[1] - t[0]) as f64 / rate * 1e3));
                }
            }
            all.sort_by(f64::total_cmp);
            // SAFETY: plain questions.
            let bytes = unsafe { gpu.device.GetResourceAllocationInfo(0, &[inputs.copies.vectors.GetDesc()]) }.SizeInBytes;
            println!("{size:?}, {scene:?}, a mirror in {}: {:.3} ms, at least {:.3}, and {:.1} MB", if all_of_it { "all of it".into() } else { format!("{mirrors} % of it") }, all[all.len() / 2], all[0], bytes as f64 / f64::from(1 << 20));
        }
    }
}

mod lists;
mod transforms;
mod updates;

use crate::engine::fast_sim::{Call, Plan, same};
use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

#[repr(C)]
struct Dispatch {
    jobs: i32,
    group: *mut u8,
}

#[repr(C)]
struct Ranges {
    next: AtomicU32,
    pieces: u32,
}

const _: () = assert!(size_of::<Ranges>() == 8);

type Register = unsafe extern "win64" fn(*const [usize; 4], u32, usize) -> usize;
type Launch = unsafe extern "win64" fn(*const Dispatch) -> u8;
type Process = unsafe extern "win64" fn(u32, u32);
type Visit = unsafe extern "win64" fn(usize, *const u8);

struct Simulation {
    base: usize,
    register: Register,
    launch: Launch,
    process: Process,
    visit: Visit,
}

static TITLE: OnceLock<Simulation> = OnceLock::new();

unsafe extern "win64" fn visit(context: usize, node: *const u8) {
    let title = TITLE.get().unwrap();
    unsafe {
        for offset in [0x18, 0x1c] {
            let link = node.add(offset).cast::<u32>().read_unaligned();
            let index = link & 0x7fff_ffff;
            if index != 0 {
                let pool = if link >> 31 == 0 {
                    0x9fe_5f78
                } else {
                    0x9fe_64f0
                };
                let start = ((title.base + pool) as *const *const i8).read();
                _mm_prefetch::<_MM_HINT_T0>(start.wrapping_add(index as usize + 0x10));
            }
        }
        (title.visit)(context, node);
    }
}

unsafe extern "win64" fn register(descriptor: *const [usize; 4], id: u32, parent: usize) -> usize {
    let title = TITLE.get().unwrap();
    unsafe {
        if id == 0x2ec6_dc84 && (*descriptor)[1] == title.base + 0x21c_3b20 {
            let mut local = descriptor.read();
            local[1] = launch as *const () as usize;
            (title.register)(&local, id, parent)
        } else {
            (title.register)(descriptor, id, parent)
        }
    }
}

unsafe extern "win64" fn launch(dispatch: *const Dispatch) -> u8 {
    let title = TITLE.get().unwrap();
    unsafe {
        let jobs = (*dispatch).jobs;
        let group = (*dispatch).group;
        let capture = group.add(group.align_offset(16));
        let invoke = group.add(0x30).cast::<usize>();
        let run = drain as *const () as usize;
        let ours = invoke.read() == run;
        if !(8..=2040).contains(&jobs)
            || jobs % 8 != 0
            || capture.add(8).cast::<usize>().read() != title.base + 0x4200
            || (!ours && invoke.read() != title.base + 0x512_9810)
        {
            if ours {
                // An earlier launch left `drain` and its own ranges, all taken, in this group:
                // the jobs get one piece each now, as with the title's function.
                let jobs = jobs.max(0) as u32;
                capture.cast::<Ranges>().write(Ranges {
                    next: AtomicU32::new(jobs),
                    pieces: jobs,
                });
            }
            return (title.launch)(dispatch);
        }
        let objects = ((title.base + 0x898_2144) as *const i32).read().max(1) as u32;
        let workers = jobs as u32 / 8;
        let pieces = objects
            .div_ceil(32)
            .clamp(jobs as u32, jobs as u32 * 2)
            .min(objects);
        let populated = objects.div_ceil(128).min(8);
        let active = (workers * 2).max(populated).min(pieces);
        capture.cast::<Ranges>().write(Ranges {
            next: AtomicU32::new(active),
            pieces,
        });
        invoke.write(run);
        (title.launch)(&Dispatch {
            jobs: active as i32,
            group,
        })
    }
}

unsafe extern "win64" fn drain(ranges: *const Ranges, job: *const u8) {
    unsafe {
        let title = TITLE.get().unwrap();
        let process = title.process;
        let ranges = &*ranges;
        let mut part = job.add(0x20).cast::<u32>().read();
        let mut end = part + 1;
        while part < ranges.pieces {
            let start = std::arch::x86_64::_rdtsc();
            let first = part;
            while part < end {
                process(part, ranges.pieces);
                part += 1;
            }
            if ranges.next.load(Ordering::Relaxed) >= ranges.pieces {
                break;
            }
            let elapsed = std::arch::x86_64::_rdtsc().wrapping_sub(start);
            let width = if elapsed < 12_000 * u64::from(end - first) {
                4
            } else {
                1
            };
            part = ranges.next.fetch_add(width, Ordering::Relaxed);
            end = (part + width).min(ranges.pieces);
        }
    }
}

pub(super) unsafe fn prepare(base: usize, plan: &mut Plan) -> Result<(), String> {
    let same = |start, end, expected: &str| unsafe { same(base, start, end, expected) };
    let title = unsafe {
        Simulation {
            base,
            register: std::mem::transmute::<usize, Register>(base + 0x1c8_6590),
            launch: std::mem::transmute::<usize, Launch>(base + 0x21c_3b20),
            process: std::mem::transmute::<usize, Process>(base + 0x4d9_c460),
            visit: std::mem::transmute::<usize, Visit>(base + 0x4da_26c0),
        }
    };
    if TITLE.set(title).is_err() {
        return Err("fast simulation already prepared".into());
    }
    let calls = &mut plan.calls;
    if is_x86_feature_detected!("fma") && is_x86_feature_detected!("avx") {
        if !same(
            0x4da5ae0,
            0x4da5fca,
            "f7ba9666bdb1cc244c5e841c2093ab9c3d16b1926ce26a8939f883fe44f7fb8a",
        ) {
            return Err("simulation transforms: code differs".into());
        }
        transforms::calls(base, calls);
    }
    if same(
        0x26777b0,
        0x267787f,
        "ad7c4956a9a80ae0f45fc678564609a2fac6d16d8d01f37b397b49ddd33616f1",
    ) && same(
        0x4eea9a0,
        0x4eeaa6d,
        "45f47cb8dab55d69db4cbedb32a0707c35425df3fa9306bf026103bbe8940e01",
    ) {
        for (offset, displacement) in [(0x267_7814, 0x87), (0x267_7864, 0x37)] {
            calls.push(Call {
                name: "simulation_object_updates",
                at: base + offset,
                expected: [0xe8, displacement, 0x31, 0x87, 0x02],
                with: updates::drain as *const () as usize,
            });
        }
    } else {
        return Err("simulation updates: code differs".into());
    }
    if same(
        0x110ed0,
        0x111391,
        "fc2c8943d4a3751a6f90f0a35f9c371d1d7448d0210a005d3d3fa9db3791f121",
    ) {
        calls.push(Call {
            name: "simulation_links",
            at: base + 0x11103d,
            expected: [0xe8, 0x7e, 0x16, 0xc9, 0x04],
            with: visit as *const () as usize,
        });
    } else {
        return Err("simulation links: code differs".into());
    }
    if same(
        0x21c3a50,
        0x21c3b5e,
        "7e0ec1b1e3977c09a816b1b0a519507b7491bc5bb42fc5c43d3de95bf418c71c",
    ) && same(
        0x1f41c4c,
        0x1f41cb3,
        "a1b5aff0a50ad1c4aa471fb975f7ffd79bbc243264fee53fda642e890440111d",
    ) && same(
        0x4200,
        0x4211,
        "b436e5d5802744fa92f9396712d70b448d62b66b87b8579789771dac142a17d7",
    ) && same(
        0x4d9c460,
        0x4d9d6f2,
        "0c7c49233d6b6d45e281aeed60c73fa50a16d2dcf40da11765d05a7197844372",
    ) && same(
        0x5129810,
        0x512982a,
        "a1d6be6ab139bf4cad1f494657ae30c683bc1c1bf9c438de3767d8e362203b43",
    ) {
        calls.push(Call {
            name: "simulation_ranges",
            at: base + 0x21c3a9a,
            expected: [0xe8, 0xf1, 0x2a, 0xac, 0xff],
            with: register as *const () as usize,
        });
    } else {
        return Err("simulation ranges: code differs".into());
    }
    lists::paths(base, same, calls, &mut plan.entries)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    static DONE: [AtomicU32; 4096] = [const { AtomicU32::new(0) }; 4096];

    unsafe extern "win64" fn counted(piece: u32, _: u32) {
        DONE[piece as usize].fetch_add(1, Ordering::Relaxed);
    }
    unsafe extern "win64" fn no_register(_: *const [usize; 4], _: u32, _: usize) -> usize {
        0
    }
    unsafe extern "win64" fn no_launch(_: *const Dispatch) -> u8 {
        0
    }
    unsafe extern "win64" fn no_visit(_: usize, _: *const u8) {}

    #[repr(C, align(16))]
    struct Group([u32; 16]);

    #[test]
    fn every_piece_is_done_once_however_the_objects_are_cut() {
        let title = Simulation {
            base: 0,
            register: no_register,
            launch: no_launch,
            process: counted,
            visit: no_visit,
        };
        assert!(TITLE.set(title).is_ok());
        // The last is a launch that is not cut: as many pieces as jobs.
        for (active, pieces) in [(1, 1), (16, 40), (16, 64), (26, 157), (510, 4080), (12, 12)] {
            let ranges = Ranges {
                next: AtomicU32::new(active),
                pieces,
            };
            std::thread::scope(|scope| {
                for worker in 0..8 {
                    let ranges = &ranges;
                    scope.spawn(move || {
                        for number in (worker..active).step_by(8) {
                            // A job has its number at 0x20.
                            let mut job = [0u32; 9];
                            job[8] = number;
                            // SAFETY: ranges and a job of ours, and a function that only counts.
                            unsafe { drain(ranges, job.as_ptr().cast()) };
                        }
                    });
                }
            });
            for (piece, done) in DONE.iter().enumerate() {
                let times = u32::from((piece as u32) < pieces);
                assert_eq!(done.swap(0, Ordering::Relaxed), times, "{piece} of {pieces}");
            }
        }
        // A launch that is not cut, in a group where an earlier one left `drain` and 16 pieces,
        // all taken: as many pieces as jobs again.
        let mut group = Group([16; 16]);
        let at = group.0.as_mut_ptr().cast::<u8>();
        // SAFETY: a group of ours, with all that `launch` touches in one it does not cut.
        unsafe {
            at.add(0x30)
                .cast::<usize>()
                .write(drain as *const () as usize);
            launch(&Dispatch {
                jobs: 12,
                group: at,
            });
            assert_eq!(at.cast::<[u32; 2]>().read(), [12, 12]);
        }
    }
}

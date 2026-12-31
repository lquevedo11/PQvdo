use super::*;
use crate::emit::shader::USER_FRAMES;

const TURN: u32 = 8;
const STEPS: [u32; 2] = [0xc13f_a9a9, 0x91e1_0da5];
const SEED: u32 = 0x3c6e_f35f;
const PLACES: u32 = 64;
const ROUND: u32 = 16;

const TURNS: [[f32; 2]; 3] = [[64.0, 128.0], [128.0, 64.0], [192.0, 192.0]];

type Made = (usize, u8);

#[derive(Clone, Copy)]
pub(super) enum Edit {
    Moved,
    Begun(Reg),
    Walked(Reg, Count),
    Turned(&'static Cones),
    Shared(&'static Probes, &'static Gloss),
}

#[derive(Clone, Copy)]
pub(super) enum Count {
    Read(usize, Reg),
    Loaded { like: usize, byte: i32 },
}

pub(super) struct Cones {
    numbers: [Made; 2],
    sums: [Made; 4],
    after: [usize; 2],
}

pub(super) struct Probes {
    probes: [Made; 4],
    weights: [Made; 4],
}

pub(super) struct Gloss {
    first: usize,
    probe: u8,
    light: [u8; 3],
}

struct Program {
    hash: u64,
    edits: &'static [(usize, Edit)],
}

static CONES: Cones = Cones {
    numbers: [(0x41c, 12), (0x3b4, 13)],
    sums: [(0x11bc, 15), (0x11d8, 17), (0x11e8, 12), (0x1208, 13)],
    after: [0x11f4, 0x1204],
};

static PROBES: Probes = Probes {
    probes: [(0x1754, 21), (0x1908, 20), (0x1754, 19), (0x1760, 18)],
    weights: [(0x173c, 27), (0x18e8, 25), (0x18e8, 24), (0x18f4, 23)],
};
static GLOSS: [Gloss; 2] = [
    Gloss { first: 0x2068, probe: 28, light: [11, 12, 13] },
    Gloss { first: 0x24cc, probe: 28, light: [3, 4, 5] },
];

static THIN_PROBES: Probes = Probes {
    probes: [(0x21c4, 30), (0x2370, 27), (0x21c4, 24), (0x21d0, 23)],
    weights: [(0x21ac, 51), (0x2350, 31), (0x2350, 28), (0x235c, 25)],
};
static THIN_GLOSS: [Gloss; 2] = [
    Gloss { first: 0x2e70, probe: 33, light: [12, 13, 14] },
    Gloss { first: 0x31d4, probe: 33, light: [3, 4, 5] },
];

const COUNT: Count = Count::Read(0xf0, Reg::S(2));
const EXTRA_COUNT: Count = Count::Loaded { like: 0x70, byte: 0x28 };

static PROGRAMS: [Program; 21] = [
    Program { hash: 0x1171_43a2_78e9_a631, edits: &[(0x230, Edit::Moved), (0x1210, Edit::Turned(&CONES))] },
    Program { hash: 0x1990_de5f_0da4_0d2e, edits: &[(0x1078, Edit::Moved)] },
    Program { hash: 0x20b2_9129_b7ef_19a1, edits: &[(0x1070, Edit::Moved)] },
    Program { hash: 0x280c_a1bc_1c66_1b09, edits: &[(0x3b4, Edit::Moved)] },
    Program {
        hash: 0x2dc3_64df_5d32_78b8,
        edits: &[
            (0x3b0, Edit::Moved),
            (0x24b0, Edit::Shared(&PROBES, &GLOSS[0])),
            (0x27f0, Edit::Shared(&PROBES, &GLOSS[1])),
        ],
    },
    Program {
        hash: 0x39f0_e9ae_b156_a61c,
        edits: &[
            (0x10a0, Edit::Begun(Reg::S(67))),
            (0x1100, Edit::Walked(Reg::S(12), EXTRA_COUNT)),
            (0x2a15c, Edit::Walked(Reg::S(7), EXTRA_COUNT)),
        ],
    },
    Program { hash: 0x4ffb_e3ba_14ce_55f2, edits: &[(0x3a4, Edit::Moved)] },
    Program { hash: 0x50d8_d611_c254_e5ed, edits: &[(0x3c0, Edit::Moved)] },
    Program { hash: 0x6a6b_a6d6_4dfa_b671, edits: &[(0x3c0, Edit::Moved)] },
    Program { hash: 0x6edb_bef1_8c70_bf09, edits: &[(0x448, Edit::Moved)] },
    Program { hash: 0x6f21_79fb_967a_d15a, edits: &[(0x3bc, Edit::Moved)] },
    Program { hash: 0x6f62_5801_5564_a908, edits: &[(0xd30, Edit::Moved)] },
    Program { hash: 0x743d_2704_6a43_14fb, edits: &[(0xd44, Edit::Moved)] },
    Program {
        hash: 0x940c_2635_dc13_12f4,
        edits: &[
            (0x1090, Edit::Moved),
            (0x31b8, Edit::Shared(&THIN_PROBES, &THIN_GLOSS[0])),
            (0x34f8, Edit::Shared(&THIN_PROBES, &THIN_GLOSS[1])),
        ],
    },
    Program {
        hash: 0xb538_852f_58c9_9307,
        edits: &[
            (0x1d0, Edit::Begun(Reg::S(45))),
            (0x270, Edit::Walked(Reg::V(6), COUNT)),
            (0x788, Edit::Walked(Reg::V(16), COUNT)),
        ],
    },
    Program { hash: 0xc940_b98b_5601_d7a8, edits: &[(0x1078, Edit::Moved)] },
    Program { hash: 0xd0e2_a82c_01b3_fdf1, edits: &[(0x3a8, Edit::Moved)] },
    Program { hash: 0xd19c_3feb_e49c_9d35, edits: &[(0x3c4, Edit::Moved)] },
    Program { hash: 0xdcfe_cfae_48dc_eed5, edits: &[(0xd30, Edit::Moved)] },
    Program { hash: 0xfbfc_d5cf_080a_1ed0, edits: &[(0xd00, Edit::Moved)] },
    Program { hash: 0xfd6b_ee80_8eca_9976, edits: &[(0x210, Edit::Moved)] },
];

pub(super) fn edits(hash: u64) -> &'static [(usize, Edit)] {
    #[cfg(test)]
    if hash == tests::PLANTED {
        return tests::PLANTS.get();
    }
    PROGRAMS.iter().find(|program| program.hash == hash).map_or(&[], |program| program.edits)
}

pub(super) fn walks(hash: u64) -> &'static [(usize, Edit)] {
    let edits = edits(hash);
    if matches!(edits.first(), Some((_, Edit::Begun(_)))) { edits } else { &[] }
}

enum With<W> {
    Word(W),
    Number(u32),
}

fn moved<W: Copy>(place: W, frames: W, mut op: impl FnMut(Bin, W, With<W>) -> W) -> W {
    use With::{Number, Word};
    let turn = op(Bin::LShr, frames, Number(TURN.ilog2()));
    let [right, down] = STEPS.map(|step| {
        let far = op(Bin::Mul, turn, Number(step));
        op(Bin::LShr, far, Number(25))
    });
    let x = op(Bin::Add, place, Word(right));
    let x = op(Bin::And, x, Number(0x7f));
    let down = op(Bin::Shl, down, Number(7));
    let y = op(Bin::Add, place, Word(down));
    let y = op(Bin::And, y, Number(0x3f80));
    let texel = op(Bin::Or, x, Word(y));
    let layer = op(Bin::And, place, Number(!0x3fff));
    op(Bin::Or, texel, Word(layer))
}

fn walked<W: Copy>(place: W, count: W, mut op: impl FnMut(Bin, W, With<W>) -> W) -> W {
    use With::{Number, Word};
    let step = op(Bin::And, count, Number(ROUND - 1));
    let place = op(Bin::Add, place, Word(step));
    op(Bin::And, place, Number(PLACES - 1))
}

impl Lower<'_> {
    pub(super) fn light_before(&mut self, b: usize, i: usize) -> Result<(), Stop> {
        let at = self.x.p.blocks[b].insts[i].machine.offset;
        let Some((which, edit)) = self.raw.edit_at(at) else { return Ok(()) };
        self.close_span();
        let done = match edit {
            Edit::Moved => return Ok(()),
            Edit::Begun(seed) => self.light_begun(at, seed).map_err(|why| unsupported(at, why)),
            Edit::Walked(place, count) => self.light_walked(at, place, count).map_err(|why| unsupported(at, why)),
            Edit::Turned(cones) => self.light_turned(b, i, cones),
            Edit::Shared(probes, gloss) => self.light_shared(b, i, probes, gloss),
        };
        done?;
        self.raw.met |= 1 << which;
        Ok(())
    }

    pub(super) fn light_after(&mut self, b: usize, i: usize) -> Result<(), Stop> {
        let at = self.x.p.blocks[b].insts[i].machine.offset;
        let Some((which, Edit::Moved)) = self.raw.edit_at(at) else { return Ok(()) };
        self.light_moved(b, i).map_err(|why| unsupported(at, why))?;
        self.raw.met |= 1 << which;
        Ok(())
    }

    fn light_begun(&mut self, at: usize, seed: Reg) -> Result<(), Why> {
        let seed = self.raw_value(at, seed)?;
        let same = self.s.m.i32(SEED);
        self.light_put(seed, same);
        Ok(())
    }

    fn light_walked(&mut self, at: usize, place: Reg, count: Count) -> Result<(), Why> {
        let place = self.raw_value(at, place)?;
        let own = self.i32_of(place)?;
        let count = match count {
            Count::Read(at, reg) => self.raw_read(at, reg)?,
            Count::Loaded { like, byte } => self.raw_constant(like, byte)?,
        };
        let walked = walked(own, count, |op, a, b| self.light_op(op, a, b));
        self.light_put(place, walked);
        if self.i32_of(place)? == walked { Ok(()) } else { Err("the place of a light's walk") }
    }

    fn light_moved(&mut self, b: usize, i: usize) -> Result<(), Why> {
        const MISSING: Why = "the place of a light's random numbers";
        let inst = &self.x.p.blocks[b].insts[i];
        let written = inst.writes.iter().find(|write| matches!(write.0, Reg::V(_))).filter(|_| inst.name() == "v_or3_b32");
        let place = written.ok_or(MISSING)?.1;
        let own = self.i32_of(place)?;
        let frames = self.host_word(RootType::Other(USER_FRAMES), 0, 0);
        let moved = moved(own, frames, |op, a, b| self.light_op(op, a, b));
        let live = self.guard(b, i)?;
        let kept = live.map_or(moved, |live| self.s.m.select(self.cur, live, moved, own));
        self.light_put(place, kept);
        Ok(())
    }

    fn light_turned(&mut self, b: usize, i: usize, cones: &Cones) -> Result<(), Stop> {
        let insts = &self.x.p.blocks[b].insts;
        let missing = |why| unsupported(insts[i].machine.offset, why);
        let place = |at: usize| {
            let found = insts[..i].iter().position(|inst| inst.machine.offset == at);
            found.ok_or_else(|| missing("a cone's place"))
        };
        let made = |(at, reg): Made| {
            insts[place(at)?].write(Reg::V(reg)).ok_or_else(|| missing("a cone's number"))
        };
        (self.cur_inst, self.cur_site) = (i, (b, i));
        let [turn, tilt] = cones.numbers;
        let first = place(turn.0)?.min(place(tilt.0)?);
        let numbers = [made(turn)?, made(tilt)?];
        let sums = cones.sums.into_iter().map(made).collect::<Result<Vec<Value>, Stop>>()?;
        let own = self.light_floats(&sums).map_err(missing)?;
        let mut all = own.clone();
        for turned in TURNS {
            let mut seeds = Vec::new();
            for (number, step) in numbers.into_iter().zip(turned) {
                let drawn = self.float_of(number).map_err(missing)?;
                let step = self.s.m.f32(step.to_bits());
                let next = self.s.m.bin(self.cur, Bin::Add, drawn, step);
                seeds.push((number, self.as_int(next)));
            }
            let again = self.light_again(b, first..i, &seeds, &sums)?;
            for (all, again) in all.iter_mut().zip(again) {
                *all = self.s.m.bin(self.cur, Bin::Add, *all, again);
            }
        }
        let live = self.guard(b, i).map_err(missing)?;
        let share = self.s.m.f32((1.0 / (TURNS.len() + 1) as f32).to_bits());
        for ((sum, all), own) in sums.into_iter().zip(all).zip(own) {
            let mean = self.s.m.bin(self.cur, Bin::Mul, all, share);
            let kept = live.map_or(mean, |live| self.s.m.select(self.cur, live, mean, own));
            self.light_put_float(sum, kept);
        }
        for at in cones.after {
            self.inst(b, place(at)?)?;
        }
        self.close_span();
        Ok(())
    }

    fn light_shared(&mut self, b: usize, i: usize, probes: &Probes, gloss: &Gloss) -> Result<(), Stop> {
        let insts = &self.x.p.blocks[b].insts;
        let missing = |why| unsupported(insts[i].machine.offset, why);
        let first = insts[..i].iter().position(|inst| inst.machine.offset == gloss.first);
        let first = first.ok_or_else(|| missing("the glossy light's place"))?;
        let probe = insts[first].read(Reg::V(gloss.probe)).ok_or_else(|| missing("the glossy light's probe"))?;
        let light = gloss.light.iter().map(|&reg| insts[i].read(Reg::V(reg))).collect::<Option<Vec<Value>>>();
        let light = light.ok_or_else(|| missing("the glossy light"))?;
        (self.cur_inst, self.cur_site) = (i, (b, i));
        if self.guard(b, i).map_err(missing)?.is_some() {
            return Err(missing("a glossy light that not every lane has"));
        }
        let drawn = self.i32_of(probe).map_err(missing)?;
        let shares = self.light_shares(probes, drawn).map_err(missing)?;
        let none = self.s.m.f32(0);
        let (mut all, mut whole) = (vec![none; light.len()], none);
        for (probe_there, weight) in shares {
            let again = self.light_again(b, first..i, &[(probe, probe_there)], &light)?;
            let c = self.cur;
            let m = &mut self.s.m;
            for (all, again) in all.iter_mut().zip(again) {
                let part = m.bin(c, Bin::Mul, again, weight);
                *all = m.bin(c, Bin::Add, *all, part);
            }
            whole = m.bin(c, Bin::Add, whole, weight);
        }
        for (value, all) in light.into_iter().zip(all) {
            let mean = self.s.m.bin(self.cur, Bin::SDiv, all, whole);
            self.light_put_float(value, mean);
        }
        Ok(())
    }

    fn light_shares(&mut self, probes: &Probes, drawn: V) -> Result<Vec<(V, V)>, Why> {
        let mut there = Vec::new();
        for (slot, (probe, weight)) in probes.probes.into_iter().zip(probes.weights).enumerate() {
            let probe = self.raw_read(probe.0, Reg::V(probe.1))?;
            let weight = self.raw_value(weight.0, Reg::V(weight.1))?;
            let weight = if slot == 0 { self.light_entering(weight)? } else { weight };
            let weight = self.float_of(weight)?;
            let c = self.cur;
            let m = &mut self.s.m;
            let (none, nothing) = (m.i32(!0), m.f32(0));
            let heavy = m.cmp(c, pred::OGT, weight, nothing);
            let known = m.cmp(c, pred::NE, probe, none);
            there.push((m.bin(c, Bin::And, heavy, known), probe, weight));
        }
        let c = self.cur;
        let m = &mut self.s.m;
        let (nothing, whole) = (m.f32(0), m.f32(1.0f32.to_bits()));
        let some = there[1..].iter().fold(there[0].0, |some, slot| m.bin(c, Bin::Or, some, slot.0));
        let alone = m.select(c, some, nothing, whole);
        let others = [alone, nothing, nothing, nothing];
        let share = |((counts, probe, weight), other)| (m.select(c, counts, probe, drawn), m.select(c, counts, weight, other));
        Ok(there.into_iter().zip(others).map(share).collect())
    }

    fn light_entering(&self, value: Value) -> Result<Value, Why> {
        const MISSING: Why = "the loop over a light's probes";
        let blocks = &self.x.p.blocks;
        let joins = |block: &crate::ir::Block| block.phis.iter().position(|phi| phi.value == value);
        let (b, phi) = blocks.iter().enumerate().find_map(|(b, block)| Some((b, joins(block)?))).ok_or(MISSING)?;
        let entry = blocks[b].preds.iter().position(|&before| self.rpo[before] < self.rpo[b]).ok_or(MISSING)?;
        Ok(blocks[b].phis[phi].args[entry])
    }

    fn light_again(&mut self, b: usize, span: std::ops::Range<usize>, seeds: &[(Value, V)], results: &[Value]) -> Result<Vec<V>, Stop> {
        let insts = &self.x.p.blocks[b].insts;
        let mut touched: Vec<Value> = seeds.iter().map(|seed| seed.0).collect();
        let mut again = Vec::new();
        for j in span {
            if insts[j].reads.iter().any(|read| touched.contains(&read.1)) {
                touched.extend(insts[j].writes.iter().map(|write| write.1));
                again.push(j);
            }
        }
        let place = (self.cur_inst, self.cur_site);
        let maps = (self.vals.clone(), self.floats.clone(), self.lane_bits.clone(), self.free.clone(), self.made.clone());
        self.bools.clear();
        for &(value, bits) in seeds {
            self.light_put(value, bits);
        }
        for j in again {
            self.inst(b, j)?;
        }
        self.close_span();
        let results = self.light_floats(results).map_err(|why| unsupported(insts[place.0].machine.offset, why))?;
        (self.vals, self.floats, self.lane_bits, self.free, self.made) = maps;
        self.bools.clear();
        (self.cur_inst, self.cur_site) = place;
        Ok(results)
    }

    fn light_floats(&mut self, values: &[Value]) -> Result<Vec<V>, Why> {
        values.iter().map(|&value| self.float_of(value)).collect()
    }

    fn light_op(&mut self, op: Bin, a: V, b: With<V>) -> V {
        let b = match b {
            With::Word(word) => word,
            With::Number(number) => self.s.m.i32(number),
        };
        self.s.m.bin(self.cur, op, a, b)
    }

    fn light_put_float(&mut self, value: Value, x: V) {
        let bits = self.as_int(x);
        self.light_put(value, bits);
        self.floats.insert(value, x);
    }

    fn light_put(&mut self, value: Value, bits: V) {
        self.vals.insert(value, Val::I32(bits));
        self.floats.remove(&value);
        self.lane_bits.remove(&value);
        self.free.remove(&value);
        self.made.remove(&value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) const PLANTED: u64 = 2;

    thread_local! {
        pub(super) static PLANTS: std::cell::Cell<&'static [(usize, Edit)]> = const { std::cell::Cell::new(&[]) };
    }

    fn number(op: Bin, a: u32, b: With<u32>) -> u32 {
        let (With::Word(b) | With::Number(b)) = b;
        match op {
            Bin::Add => a.wrapping_add(b),
            Bin::Mul => a.wrapping_mul(b),
            Bin::And => a & b,
            Bin::Or => a | b,
            Bin::Shl => a << b,
            Bin::LShr => a >> b,
            _ => unreachable!(),
        }
    }

    fn texel(place: u32) -> [u32; 2] {
        [place & 0x7f, place >> 7 & 0x7f]
    }

    #[test]
    fn a_moved_table_is_read_whole_and_in_the_layer_of_the_frame() {
        for frames in [0, 7, 8, 100, 4095, u32::MAX] {
            let [right, down] = texel(moved(0, frames, number));
            for place in 0..1 << 17 {
                let there = moved(place, frames, number);
                let [x, y] = texel(place);
                assert_eq!(texel(there), [(x + right) & 0x7f, (y + down) & 0x7f], "{place:#x} in frame {frames}");
                assert_eq!(there >> 14, place >> 14, "{place:#x} in frame {frames}");
            }
        }
    }

    #[test]
    fn the_table_stays_for_a_turn_of_its_layers_and_then_lands_far_from_its_latest_places() {
        let place = |turn: u32| texel(moved(0, turn * TURN, number));
        let apart = |a: u32, b: u32| a.abs_diff(b).min(128 - a.abs_diff(b));
        assert_eq!(place(0), [0, 0]);
        for turn in (0..4096).chain(u32::MAX / TURN - 64..=u32::MAX / TURN) {
            for frame in turn * TURN..=turn * TURN + (TURN - 1) {
                assert_eq!(texel(moved(0, frame, number)), place(turn), "frame {frame}");
            }
            for before in turn.saturating_sub(8)..turn {
                let ([x, y], [u, v]) = (place(turn), place(before));
                assert!(apart(x, u).max(apart(y, v)) >= 16, "turns {before} and {turn}");
            }
        }
    }

    #[test]
    fn a_round_of_the_walk_looks_from_every_part_of_the_tile() {
        let spot = |place: u32| {
            [0x3f41_3fa9, 0x3f11_e10d].map(|step| (0.5 + place as f32 * f32::from_bits(step)).fract())
        };
        for own in 0..PLACES {
            assert_eq!(walked(own, 0, number), own);
            for start in 0..2 * ROUND {
                let mut parts = [0; 4];
                for count in start..start + ROUND {
                    let [x, y] = spot(walked(own, count, number));
                    parts[usize::from(x >= 0.5) + 2 * usize::from(y >= 0.5)] += 1;
                }
                assert!(parts.iter().all(|looks| (2..=6).contains(looks)), "{own} from {start}: {parts:?}");
                assert_eq!(walked(own, start, number), walked(own, start + ROUND, number), "{own} from {start}");
            }
        }
    }

    #[test]
    fn each_program_is_named_once_and_each_place_in_it() {
        for (n, program) in PROGRAMS.iter().enumerate() {
            assert!(PROGRAMS[..n].iter().all(|before| before.hash < program.hash), "{:016x}", program.hash);
            assert!((1..=8).contains(&program.edits.len()), "{:016x}", program.hash);
            for (n, edit) in program.edits.iter().enumerate() {
                assert!(program.edits[..n].iter().all(|before| before.0 != edit.0), "{:016x} {:#x}", program.hash, edit.0);
            }
        }
        assert!(edits(1).is_empty());
    }

    #[test]
    fn the_programs_that_walk_through_their_numbers_are_two() {
        let walking: Vec<_> = PROGRAMS.iter().filter(|program| !walks(program.hash).is_empty()).map(|program| program.hash).collect();
        assert_eq!(walking, [0x39f0_e9ae_b156_a61c, 0xb538_852f_58c9_9307]);
        for hash in walking {
            assert!(walks(hash)[1..].iter().all(|edit| matches!(edit.1, Edit::Walked(..))), "{hash:016x}");
        }
        assert!(walks(1).is_empty());
    }

    #[test]
    fn the_turns_of_a_cone_share_its_round_evenly_whatever_it_draws() {
        for drawn in 0..256 {
            for which in 0..2 {
                let turned = TURNS.iter().map(|turn| (drawn + turn[which] as u32) % 256);
                let mut places: Vec<u32> = turned.chain([drawn]).collect();
                places.sort_unstable();
                assert!(places.windows(2).all(|pair| pair[1] - pair[0] == 64), "{drawn} {which}: {places:?}");
            }
        }
    }

    #[cfg(windows)]
    mod gpu {
        use super::*;
        use crate::emit::HostShader;
        use crate::emit::buffer_tests::gpu::{build_valu_cs, run_cases};

        const ONE: u32 = 242;
        const TWO: u32 = 244;
        const VCC: u32 = 106;
        const EXEC: u32 = 126;
        const NONE: u32 = 193;

        const fn whole(n: u32) -> u32 {
            128 + n
        }

        const fn v(n: u32) -> u32 {
            256 + n
        }

        const fn vop2(op: u32, to: u32, a: u32, b: u32) -> u32 {
            op << 25 | to << 17 | b << 9 | a
        }

        const fn add(to: u32, a: u32, b: u32) -> u32 {
            vop2(0x03, to, v(a), b)
        }

        const fn mul(to: u32, a: u32, b: u32) -> u32 {
            vop2(0x08, to, v(a), b)
        }

        const fn read_whole(to: u32, a: u32) -> u32 {
            vop2(0x25, to, v(a), a)
        }

        const fn mov(to: u32, from: u32) -> u32 {
            0x7E00_0000 | to << 17 | 0x01 << 9 | from
        }

        const fn as_float(to: u32, from: u32) -> u32 {
            0x7E00_0000 | to << 17 | 0x06 << 9 | v(from)
        }

        const fn fused(to: u32, a: u32, b: u32, c: u32) -> [u32; 2] {
            [0x35 << 26 | 0x14B << 16 | to, v(a) | v(b) << 9 | v(c) << 18]
        }

        const fn only_where_nought(a: u32) -> [u32; 2] {
            [0x7C00_0000 | 0xC2 << 17 | a << 9 | whole(0), 0xBE80_0000 | 20 << 16 | 0x3C << 8 | VCC]
        }

        const EVERYWHERE: u32 = 0x8000_0000 | 0x10 << 23 | EXEC << 16 | 20 << 8 | EXEC;

        fn edited(body: &[u32], edits: &'static [(usize, Edit)]) -> HostShader {
            let _hash = crate::emit::by_hash::enter_hash(PLANTED);
            PLANTS.set(edits);
            raw_rays::with_raw_rays(|| build_valu_cs(body))
        }

        fn near(got: u32, want: f32, about: &str) {
            let got = f32::from_bits(got);
            assert!((got - want).abs() <= want.abs() * 1e-5, "{about}: {got}, not {want}");
        }

        #[test]
        fn a_cone_is_the_mean_of_its_four_turns_where_it_runs() {
            static CONES: Cones = Cones {
                numbers: [(0x34, 5), (0x38, 6)],
                sums: [(0x3c, 7), (0x40, 0), (0x44, 1), (0x48, 2)],
                after: [0x4c, 0x50],
            };
            static EDITS: [(usize, Edit); 1] = [(0x54, Edit::Turned(&CONES))];
            let [nought, enter] = only_where_nought(4);
            let body = [
                mov(7, v(3)),
                mov(0, TWO),
                nought,
                enter,
                mov(4, ONE),
                mov(4, TWO),
                mov(5, v(1)),
                mov(6, v(2)),
                mul(7, 5, 5),
                mul(0, 5, 6),
                mul(1, 6, 6),
                add(2, 5, 6),
                add(7, 7, 0),
                mul(0, 1, 3),
                add(7, 7, 0),
                EVERYWHERE,
                add(0, 7, 2),
            ];
            let shader = edited(&body, &EDITS);
            let numbers = [(0.0, 0.0, 1.0), (3.0, 200.0, 0.0), (130.0, 7.0, 2.0)];
            const FOUR_OF_IT_ARE_TOO_MANY: f32 = 2e38;
            let cases: Vec<[u32; 4]> = numbers
                .iter()
                .flat_map(|&(a, b, c): &(f32, f32, f32)| [0, 1].map(|skipped| [a.to_bits(), b.to_bits(), c.to_bits(), skipped]))
                .chain([[0, 0, FOUR_OF_IT_ARE_TOO_MANY.to_bits(), 1]])
                .collect();
            run_cases(&shader, &cases, |backend, case, got| {
                let [a, b, c] = [case[0], case[1], case[2]].map(f32::from_bits);
                let cone = |turn: [f32; 2]| {
                    let (x, y) = (a + turn[0], b + turn[1]);
                    x * x + x * y + c * y * y + x + y
                };
                let mean = [[0.0; 2]].into_iter().chain(TURNS).map(cone).sum::<f32>() / 4.0;
                near(got, if case[3] == 0 { mean } else { c + b }, &format!("{backend} {a} {b} {c} {}", case[3]));
            });
        }

        #[test]
        fn a_glossy_light_is_shared_by_the_weights_of_the_probes_there() {
            static PROBES: Probes = Probes {
                probes: [(0x3c, 6), (0x44, 6), (0x4c, 6), (0x54, 6)],
                weights: [(0x24, 5), (0x58, 2), (0x58, 3), (0x5c, 4)],
            };
            static GLOSS: Gloss = Gloss { first: 0x64, probe: 6, light: [5, 0, 7] };
            static EDITS: [(usize, Edit); 1] = [(0x74, Edit::Shared(&PROBES, &GLOSS))];
            const DRAWN: u32 = 7;
            const PLACES: [u32; 3] = [1, 2, 3];
            let [one, two, three] = PLACES.map(whole);
            let [all, more] = fused(0, 5, 0, 7);
            let body = [
                mov(5, v(1)),
                0xBE80_0000 | 24 << 16 | 0x03 << 8 | whole(0),
                add(7, 5, 5),
                mov(5, v(2)),
                0x8000_0000 | 0x02 << 23 | 24 << 16 | whole(1) << 8 | 24,
                0xBF00_0000 | 0x08 << 16 | whole(1) << 8 | 24,
                0xBF84_0000 | (-5i32 as u32 & 0xFFFF),
                mov(6, one),
                read_whole(7, 6),
                mov(6, two),
                read_whole(7, 6),
                mov(6, three),
                read_whole(7, 6),
                mov(6, NONE),
                read_whole(7, 6),
                add(7, 2, 3),
                add(7, 7, 4),
                mov(6, whole(DRAWN)),
                as_float(7, 6),
                mul(5, 7, 7),
                add(0, 7, 7),
                mul(7, 5, 7),
                all,
                more,
            ];
            let shader = edited(&body, &EDITS);
            let weights: [[f32; 4]; 6] = [
                [0.0; 4],
                [0.0, 0.0, 0.0, 5.0],
                [2.0, 0.0, 0.0, 0.0],
                [1.0, 3.0, 0.0, 0.0],
                [3.0, 1.0, 4.0, 9.0],
                [0.25, 0.0, 0.5, 0.0],
            ];
            let cases = weights.map(|weights| weights.map(f32::to_bits));
            run_cases(&shader, &cases, |backend, case, got| {
                let there = PLACES.iter().zip(case.map(f32::from_bits)).filter(|probe| probe.1 > 0.0);
                let mut there: Vec<(f32, f32)> = there.map(|(&place, weight)| (place as f32, weight)).collect();
                if there.is_empty() {
                    there.push((DRAWN as f32, 1.0));
                }
                let whole: f32 = there.iter().map(|probe| probe.1).sum();
                let mean = |light: fn(f32) -> f32| there.iter().map(|&(place, weight)| light(place) * weight).sum::<f32>() / whole;
                let want = mean(|p| p * p) * mean(|p| p + p) + mean(|p| p * p * p);
                near(got, want, &format!("{backend} {:?}", case.map(f32::from_bits)));
            });
        }
    }
}

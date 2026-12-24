//! The game's picture on a screen in HDR, tone mapped and graded as the player wishes (`shaders/hdr/join.hlsl`: RenoDX's RenoDRT and grading by
//! clshortfuse, MIT, and others): our function goes into the game's own program behind its last grade, and its settings come as words of the
//! host's ([`super::super::USER_HDR`]). Where the game makes an ordinary picture nothing of it counts.
use super::super::USER_HDR;
use super::{Attr, Bin, Lower, Reg, RootType, V, Val, Value, Why, pred};

/// Which mapper; the strength of the vignette; whether any of it counts.
const MAPPER: u32 = 0;
const VIGNETTE: u32 = 14;
const FLAGS: u32 = 15;

impl Lower<'_> {
    /// One of the player's settings, as a float.
    fn hdr_setting(&mut self, which: u32) -> V {
        let word = self.host_word(RootType::Other(USER_HDR + which), 0, 0);
        self.as_float(word)
    }

    fn hdr_above(&mut self, which: u32) -> V {
        let v = self.hdr_setting(which);
        let half = self.s.m.f32(0.5f32.to_bits());
        self.s.m.cmp(self.cur, pred::OGT, v, half)
    }

    /// What an instruction made is changed where the settings say so.
    pub(super) fn hdr_after(&mut self, b: usize, i: usize) {
        self.hdr_blit(b, i);
        self.hdr_vignette(b, i);
    }

    /// Nothing but numbers goes into the grade: `x`, an operand of the additions before it.
    pub(super) fn hdr_finite(&mut self, x: V) -> V {
        if !self.hdr_sites.finite_adds.is_some_and(|adds| adds.contains(&self.cur_site)) {
            return x;
        }
        let finite = self.s.op(self.cur, "isSpecialFloat.f32", Attr::ReadNone, self.s.t.i1, 10, &[x]);
        let zero = self.s.m.f32(0);
        self.s.m.select(self.cur, finite, x, zero)
    }

    /// What a sample gave, as the program goes on with it.
    pub(super) fn hdr_sampled(&mut self, site: (usize, usize), texture: V, sampler: Option<V>, mut xs: Vec<V>) -> Result<Vec<V>, Why> {
        if self.hdr_sites.bloom == Some(site) {
            for x in xs.iter_mut().take(3) {
                *x = self.finite_bloom(*x);
            }
        }
        match self.hdr_sites.lut.filter(|at| at.sample == site) {
            Some(at) => self.hdr_join(&at, texture, sampler, &xs),
            None => Ok(xs),
        }
    }

    /// The composite's HDR flag as its own instruction (block, place) loads it, made where the
    /// join needs it: a dword, not 0 where the title outputs HDR.
    fn hdr_flag(&mut self, (fb, fi): (usize, usize)) -> Result<V, Why> {
        let x = self.x;
        let flag_inst = &x.p.blocks[fb].insts[fi];
        let before = self.capture.replace(Vec::new());
        let loaded = self.smem_lowered(flag_inst, (fb, fi));
        let taken = std::mem::replace(&mut self.capture, before).unwrap_or_default();
        loaded?;
        match taken[..] {
            [flag] => Ok(flag),
            _ => Err("the HDR join: the composite's HDR flag is not one dword"),
        }
    }

    /// The strength of a vignette, times the player's for HDR.
    fn hdr_vignette(&mut self, b: usize, i: usize) {
        let Some(reg) = self.hdr_sites.masks.iter().flatten().find_map(|&(sb, si, reg)| ((sb, si) == (b, i)).then_some(reg)) else { return };
        let Some(new) = self.x.p.blocks[b].insts[i].write(Reg::V(reg)) else { return };
        let Ok(strength) = self.float_of(new) else { return };
        let Some(flag) = self.hdr_sites.hdr_flag.and_then(|flag| self.hdr_flag(flag).ok()) else { return };
        let setting = self.hdr_setting(VIGNETTE);
        let on = self.hdr_above(FLAGS);
        let c = self.cur;
        let zero = self.s.m.i32(0);
        let hdr = self.s.m.cmp(c, pred::NE, flag, zero);
        let on = self.s.m.bin(c, Bin::And, on, hdr);
        let scaled = self.s.m.bin(c, Bin::Mul, strength, setting);
        let passed = self.s.m.select(c, on, scaled, strength);
        let dword = self.as_int(passed);
        self.vals.insert(new, Val::I32(dword));
        self.floats.insert(new, passed);
    }

    fn hdr_blit(&mut self, b: usize, i: usize) {
        let Some(site) = self.hdr_sites.blit.filter(|site| site.shoulder == (b, i)) else { return };
        let (reg, mode) = (site.reg, site.mode);
        let hash = super::super::by_hash::current_hash();
        let x = self.x;
        let Some(new) = x.p.blocks[b].insts[i].write(Reg::V(reg)) else { return };
        let (Ok(factor), Ok(mode)) = (self.i32_of(new), self.i32_of(mode)) else {
            eprintln!("HDR-JOIN {hash:016x}: not joined: the shoulder's factor or the transfer mode has no value");
            return;
        };
        let c = self.cur;
        let mapper = self.hdr_above(MAPPER);
        let flags = self.hdr_above(FLAGS);
        let one = self.s.m.i32(1);
        let hdr = self.s.m.cmp(c, 34, mode, one);
        let on = self.s.m.bin(c, Bin::And, mapper, flags);
        let on = self.s.m.bin(c, Bin::And, on, hdr);
        let unit = self.s.m.i32(1.0f32.to_bits());
        let passed = self.s.m.select(c, on, unit, factor);
        self.vals.insert(new, Val::I32(passed));
        self.floats.remove(&new);
    }

    /// [`super::super::hdr_join`]: emits our function after the LUT's sample (its result `lut`, as
    /// dwords) and gives the dwords the composite goes on with.
    fn hdr_join(&mut self, at: &super::super::hdr_join::Site, texture: V, sampler: Option<V>, lut: &[V]) -> Result<Vec<V>, Why> {
        let joined = self.try_hdr_join(at, texture, sampler, lut);
        Ok(super::super::join::or_lut(joined, lut, super::super::by_hash::current_hash()))
    }

    fn try_hdr_join(&mut self, at: &super::super::hdr_join::Site, texture: V, sampler: Option<V>, lut: &[V]) -> Result<Vec<V>, String> {
        let sampler = sampler.ok_or("the HDR join: the LUT is sampled with a sampler a branch chooses")?;
        if lut.len() != 3 {
            return Err("the grading LUT does not have three channels".into());
        }
        let floats = |me: &mut Self, vs: &[Value]| vs.iter().map(|&v| me.float_of(v)).collect::<Result<Vec<V>, Why>>();
        let lut_f: Vec<V> = lut.iter().map(|&x| self.as_float(x)).collect();
        let ungraded = floats(self, &at.ungraded)?;
        let grade_log = floats(self, &at.grade_log)?;
        let scale = floats(self, &[at.lut_scale, at.lut_offset])?;
        let flag = self.hdr_flag(at.hdr_flag.ok_or("missing HDR flag")?)?;
        // The pixel's position (the marker of the calibration shots' two frames, tone map
        // types 10 and 11): the program's own SV_Position.
        let position = match self.s.inputs.iter().position(|e| e.kind == 3) {
            Some(id) => {
                let mut xy = Vec::new();
                for col in 0..2 {
                    xy.push(match self.load_any_input(id, col) {
                        Val::I32(v) | Val::Bit(v) => {
                            if self.s.m.type_of(v) == self.s.t.f32 { v } else { self.as_float(v) }
                        }
                        Val::Missing(why) => return Err(why.into()),
                    });
                }
                xy
            }
            None => return Err("missing SV_Position".into()),
        };
        let constants = super::super::join::constants(super::super::join::HDR)?.into_iter().map(|k| (k, self.hdr_setting(k))).collect();
        let args = super::super::join::Args {
            inputs: vec![position, lut_f, ungraded, grade_log, scale, vec![flag]],
            texture,
            sampler,
            constants,
        };
        let (exit, out) = super::super::join::emit(&mut self.s, self.cur, super::super::join::HDR, &args)?;
        self.cur = exit;
        Ok(out[..3].iter().map(|&x| self.as_int(x)).collect())
    }

    /// Preserve the finite bloom policy before any blend, including the SDR path.
    fn finite_bloom(&mut self, dword: V) -> V {
        let c = self.cur;
        let x = self.as_float(dword);
        let finite = self.s.op(c, "isSpecialFloat.f32", Attr::ReadNone, self.s.t.i1, 10, &[x]);
        let zero = self.s.m.f32(0);
        let hi = self.s.m.f32(65504.0f32.to_bits());
        let nonnegative = self.s.op(c, "binary.f32", Attr::ReadNone, self.s.t.f32, 35, &[x, zero]);
        let bounded = self.s.op(c, "binary.f32", Attr::ReadNone, self.s.t.f32, 36, &[nonnegative, hi]);
        let result = self.s.m.select(c, finite, bounded, zero);
        self.as_int(result)
    }
}

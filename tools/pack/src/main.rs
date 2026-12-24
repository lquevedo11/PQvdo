//! Makes `render.pack` and `render.pipelines` from the player's own copy of the game, so that nobody has to hand the game's programs around.
//!
//! `larp-pack <the game's folder> <render.pack> [--pipelines <created-pipelines.bin>] [--wave <lanes>] [--jobs <threads>] [--again <a render.pack>]`
//!
//! Every shader of the game goes through the translator (`larp-shader`), or is taken from `shaders/replace` (compiled, in the folder
//! `LARP_SHADER_REPLACE` names) where that has one written by hand. What comes out is read back with the renderer's own reader before it
//! is written. The format: `crates/hustler-pc/src/render/pack.rs`.
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

use anyhow::{Context, Result, bail, ensure};
use hustler_pc::render::bindings::Bindings;
use hustler_pc::render::plan::Source;
use larp_game::sgd5;
use larp_gpu::pack_piece::{self, Piece};
use larp_shader::{Container, HwStage};

/// The engine's heap of views ends in this slot (`render/views.rs`).
const LAST_VIEW: u32 = 999_999;
const LAST_OF_TITLE: u32 = 606_782;

/// A stage's number in the pack.
const QUAD: u8 = 0;
const PIXEL: u8 = 2;
const MESH: u8 = 4;
fn number(stage: HwStage) -> Option<u8> {
    Some(match stage {
        HwStage::Vs => 1,
        HwStage::Ps => PIXEL,
        HwStage::Cs => 3,
        HwStage::Ms => MESH,
        _ => return None,
    })
}
const USUAL: u8 = 0;
const JOINED: u8 = 2;

/// Every pipeline the engine was seen to create, as `render/created.rs` lists them, behind a zlib header: hashes and fixed states, none of the
/// game's programs. It is part of this program because a pack made without it lacks the joined mesh programs, and the launcher asks for the pack
/// again and again.
static PIPELINES: &[u8] = include_bytes!("../pipelines.z");
const PIPELINES_LEN: usize = 59_870_603;

fn built_in_list() -> Result<Vec<u8>> {
    let mut list = vec![0; PIPELINES_LEN];
    let len = larp_deflate::Decompressor::new().context("no room to unpack the list of pipelines")?.zlib(PIPELINES, &mut list);
    ensure!(len.is_ok_and(|len| len == PIPELINES_LEN), "the list of pipelines in this program does not unpack");
    Ok(list)
}

/// The list to go by: the one that was named if it knows more than ours. (One that cannot be read is no reason to have no pack.)
fn list_of_pipelines(named: Option<&Path>) -> Result<Vec<u8>> {
    let ours = built_in_list()?;
    let Some(path) = named else { return Ok(ours) };
    match std::fs::read(path).map_err(anyhow::Error::from).and_then(|list| Ok((listed(&list)?.len(), list))) {
        Ok((many, list)) if many > listed(&ours)?.len() => Ok(list),
        Ok(_) => Ok(ours),
        Err(why) => {
            println!("the list {} is passed over: {why:#}", path.display());
            Ok(ours)
        }
    }
}

struct Args {
    game: PathBuf,
    out: PathBuf,
    pipelines: Option<PathBuf>,
    wave: u32,
    jobs: usize,
    /// Only the programs written by hand are made, and those of [`CHANGED`]; the others are taken from this pack.
    again: Option<PathBuf>,
}

/// Programs the translator makes something else of than it did for the first packs players have: those that leave the reflections as their rays
/// came for ray reconstruction. (And those that draw windows, `WINDOW_PROGRAMS`, and those the player's HDR settings
/// go into, `hdr_join::ALL`.)
const CHANGED: [(u64, u32, bool); 10] = hustler_pc::render::upscaler::rays::PROGRAMS;

const _: () = assert!(larp_shader::emit::USER_WINDOW_NIGHT == hustler_pc::render::night::ROOMS && larp_shader::emit::USER_WINDOW_CAMERA == hustler_pc::render::night::CAMERA);
const _: () = assert!(larp_shader::emit::USER_HDR == hustler_pc::render::hdr::FIRST);

fn args() -> Result<Args> {
    let mut all = std::env::args_os().skip(1);
    let mut plain = Vec::new();
    let (mut pipelines, mut wave, mut again) = (None, 32, None);
    let mut jobs = std::thread::available_parallelism().map_or(4, |n| n.get()).saturating_sub(2).max(1);
    while let Some(a) = all.next() {
        let mut next = || all.next().with_context(|| format!("{} wants a value", a.to_string_lossy()));
        match a.to_str() {
            Some("--pipelines") => pipelines = Some(next()?.into()),
            Some("--again") => again = Some(next()?.into()),
            Some("--wave") => wave = next()?.to_string_lossy().parse()?,
            Some("--jobs") => jobs = next()?.to_string_lossy().parse()?,
            _ => plain.push(PathBuf::from(a)),
        }
    }
    let [game, out] = <[PathBuf; 2]>::try_from(plain).map_err(|_| anyhow::anyhow!("larp-pack <the game's folder> <render.pack>"))?;
    Ok(Args { game, out, pipelines, wave, jobs, again })
}

fn name(hash: u64) -> String {
    format!("{hash:016x}")
}

/// Every container of a file, by its name.
fn containers(path: &Path, into: &mut HashMap<u64, Vec<u8>>) -> Result<()> {
    let data = std::fs::read(path).with_context(|| path.display().to_string())?;
    let mut take = |bytes: &[u8]| {
        if let Ok(c) = Container::parse(bytes) {
            let raw = c.raw;
            let hash = u64::from_be_bytes(*blake3::hash(raw).as_bytes().first_chunk().expect("eight of 32"));
            into.entry(hash).or_insert_with(|| raw.to_vec());
        }
    };
    if sgd5::is_sgd5(&data) {
        for record in sgd5::records(&data) {
            if let Some(bytes) = record.unpack() {
                take(&bytes);
            }
        }
    }
    for at in memchr::memmem::find_iter(&data, b"DXBC") {
        take(&data[at..]);
    }
    Ok(())
}

/// The programs of each pipeline in a list of what the engine creates (`render/created.rs`): the stage's number there, and the hash.
fn listed(list: &[u8]) -> Result<Vec<Vec<(u8, u64)>>> {
    ensure!(list.starts_with(b"VICPSOS1"), "not a list of pipelines");
    let mut out = Vec::new();
    let mut at = 8;
    while let Some(len) = list.get(at..at + 4) {
        let len = u32::from_le_bytes(len.try_into()?) as usize;
        // (A run may have ended while it wrote the last.)
        let Some(one) = list.get(at + 4..at + 4 + len) else { break };
        at += 4 + len;
        let count = usize::from(*one.first().context("an empty pipeline")?);
        let programs = one.get(1..1 + 9 * count).context("a pipeline that ends early")?;
        out.push(programs.chunks_exact(9).map(|p| (p[0], u64::from_le_bytes(p[1..].try_into().expect("eight")))).collect());
    }
    Ok(out)
}

/// Runs `each` for all of `work` on `jobs` threads and says now and then how far it is.
fn on_all<T: Sync>(what: &str, jobs: usize, work: &[T], each: impl Fn(&T) + Sync) {
    let (next, done, began) = (AtomicUsize::new(0), AtomicUsize::new(0), Instant::now());
    std::thread::scope(|s| {
        for _ in 0..jobs.min(work.len()) {
            // (Large programs are deep.)
            let run = || {
                while let Some(one) = work.get(next.fetch_add(1, Relaxed)) {
                    each(one);
                    let n = done.fetch_add(1, Relaxed) + 1;
                    if n % 2000 == 0 || n == work.len() {
                        println!("{what}: {n} of {}, {:.0} s", work.len(), began.elapsed().as_secs_f32());
                    }
                }
            };
            std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(s, run).expect("a thread");
        }
    });
}

#[derive(Default)]
struct Made {
    pieces: BTreeMap<(u64, u8, u8), Piece>,
    ours: usize,
    refused: BTreeMap<String, Vec<String>>,
}

impl Made {
    fn put(&mut self, key: (u64, u8, u8), who: &str, piece: Result<Piece, String>) {
        let read = piece.and_then(|p| Bindings::read(&p.face).map(|_| p).map_err(|e| format!("the renderer does not take its bindings: {e}")));
        match read {
            Ok(p) => {
                self.ours += usize::from(p.ours);
                self.pieces.insert(key, p);
            }
            Err(why) => self.refused.entry(why).or_default().push(who.to_owned()),
        }
    }
}

fn caught<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err("the translator failed on it".to_owned()))
}

fn main() -> Result<()> {
    let a = args()?;
    larp_gpu::descriptor::translate_as_host(LAST_VIEW);
    ensure!(
        larp_shader::emit::view_title_limit() == LAST_OF_TITLE,
        "the translator ends the title's views at {}, the renderer at {LAST_OF_TITLE}",
        larp_shader::emit::view_title_limit()
    );
    larp_shader::emit::set_host_max_wave(a.wave);
    larp_shader::emit::set_host_nvidia(a.wave == 32);
    larp_shader::emit::set_host_amd(a.wave != 32);
    larp_gpu::shader_replace::open().map_err(anyhow::Error::msg)?;

    let began = Instant::now();
    let mut all = HashMap::new();
    for file in ["shaders.rpf", "game_scarlett_master.exe"] {
        containers(&a.game.join(file), &mut all)?;
        println!("{file}: {} shaders so far", all.len());
    }
    if all.is_empty() {
        bail!("no shaders in {}", a.game.display());
    }
    // The longest first, or one thread is left with them at the end.
    let mut work: Vec<(u64, &[u8])> = all.iter().map(|(&h, c)| (h, &c[..])).collect();
    work.sort_by_key(|w| (std::cmp::Reverse(w.1.len()), w.0));
    let mut before = Made::default();
    // (A pack that cannot be gone on with is made from the start: whoever asked for an update wants a pack that works.)
    let old = a.again.as_ref().and_then(|old| {
        let read = std::fs::read(old).map_err(anyhow::Error::from).and_then(|pack| pieces(&pack));
        read.inspect_err(|why| println!("the old pack cannot be used ({why:#}): all of it is made anew")).ok()
    });
    if let Some((old, damaged)) = old {
        before.pieces = old;
        if !damaged.is_empty() {
            println!("the old pack: {} programs are damaged and made anew", damaged.len());
        }
        let folder = std::env::var_os("LARP_SHADER_REPLACE").context("LARP_SHADER_REPLACE names no folder")?;
        let by_hand: HashSet<u64> = std::fs::read_dir(folder)?
            .filter_map(|f| u64::from_str_radix(f.ok()?.file_name().to_str()?.get(..16)?, 16).ok())
            .chain(CHANGED.map(|p| p.0))
            .chain(larp_shader::emit::WINDOW_PROGRAMS)
            .chain(larp_shader::emit::hdr_join::ALL)
            .chain(larp_shader::emit::TILED_SHADOW_PAIRS.iter().copied())
            .chain(pack_piece::SUN_TILES)
            .chain(pack_piece::ATLAS_FILTERS)
            .chain(damaged)
            .collect();
        work.retain(|w| by_hand.contains(&w.0));
        before.pieces.retain(|key, _| !by_hand.contains(&key.0) || key.2 == JOINED);
    }
    let made = Mutex::new(before);
    std::panic::set_hook(Box::new(|_| {}));
    on_all("programs", a.jobs, &work, |&(hash, container)| {
        let hex = name(hash);
        let piece = caught(|| pack_piece::usual(container, &hex, false));
        let stage = piece.as_ref().ok().map(|p| p.stage);
        let quad = (stage == Some(HwStage::Ps)).then(|| caught(|| pack_piece::usual(container, &hex, true)));
        let mut made = made.lock().expect("nobody fails here");
        match stage.map(number) {
            Some(Some(n)) => made.put((hash, n, USUAL), &hex, piece),
            Some(None) => made.put((hash, 0xff, USUAL), &hex, Err("a stage no PC program has".to_owned())),
            None => made.put((hash, 0xff, USUAL), &hex, piece),
        }
        if let Some(quad) = quad {
            made.put((hash, QUAD, USUAL), &format!("{hex}.quad"), quad);
        }
    });

    // Mesh programs that hand on more than one may: a form of each for the pixel programs behind it.
    let mut wanted = HashSet::new();
    {
        let bytes = list_of_pipelines(a.pipelines.as_deref())?;
        let pipelines = listed(&bytes)?;
        let mut missing = HashSet::new();
        let mut whole = 0;
        {
            let made = made.lock().expect("as above");
            for programs in &pipelines {
                let mut has = true;
                for &(stage, hash) in programs {
                    let n = [1, PIXEL, 0xff, 0xff, 0xff, 3, 0xff, MESH].get(usize::from(stage)).copied().unwrap_or(0xff);
                    if !made.pieces.contains_key(&(hash, n, USUAL)) {
                        has = false;
                        missing.insert((n, hash));
                    }
                }
                whole += usize::from(has);
                let of = |stage: u8| programs.iter().find(|p| p.0 == stage).map(|p| p.1);
                if let (Some(mesh), Some(pixel)) = (of(7), of(1)) {
                    wanted.insert((mesh, pixel));
                }
            }
        }
        println!("pipelines: {whole} of {} have all their programs; {} programs are missing", pipelines.len(), missing.len());
        for (n, hash) in missing.iter().take(40) {
            println!("  missing: {} (stage {n}), {}", name(*hash), if all.contains_key(hash) { "refused" } else { "not in the game's files" });
        }
        let beside = a.out.with_extension("pipelines");
        std::fs::write(&beside, &bytes).with_context(|| beside.display().to_string())?;
    }
    let pairs: Vec<(u64, u64)> = wanted.into_iter().filter(|(m, p)| all.contains_key(m) && all.contains_key(p)).collect();
    let usual: HashMap<u64, Vec<u8>> = {
        let made = made.lock().expect("as above");
        pairs.iter().filter_map(|&(m, _)| made.pieces.get(&(m, MESH, USUAL)).filter(|p| !p.ours).map(|p| (m, p.code.clone()))).collect()
    };
    let (seen, pixels) = (Mutex::new(HashSet::new()), Mutex::new(HashSet::new()));
    on_all("pairs", a.jobs, &pairs, |&(m, p)| {
        let Some(code) = usual.get(&m) else { return };
        let (mesh, pixel) = (&all[&m][..], &all[&p][..]);
        // (A key names the values handed on: many pixel programs share one.)
        let Ok(key) = larp_shader::emit::link_key(mesh, pixel) else { return };
        let first = seen.lock().expect("as above").insert((m, key));
        let half = if first { caught(|| pack_piece::joined_mesh(mesh, code, pixel)) } else { Ok(None) };
        match half {
            Ok(Some((key, piece))) => {
                made.lock().expect("as above").put((m ^ key, MESH, JOINED), &format!("{}+{}", name(m), name(p)), Ok(piece));
                pixels.lock().expect("as above").insert((m, key));
            }
            Ok(None) => {}
            Err(why) => made.lock().expect("as above").put((m, MESH, JOINED), &format!("{}+{}", name(m), name(p)), Err(why)),
        }
    });
    let joined = pixels.into_inner().expect("as above");
    let behind: HashSet<u64> = pairs
        .iter()
        .filter(|&&(m, p)| larp_shader::emit::link_key(&all[&m], &all[&p]).is_ok_and(|key| joined.contains(&(m, key))))
        .map(|p| p.1)
        .collect();
    let behind: Vec<u64> = behind.into_iter().collect();
    on_all("their pixel programs", a.jobs, &behind, |&p| {
        for (quad, n) in [(false, PIXEL), (true, QUAD)] {
            let piece = caught(|| pack_piece::joined_pixel(&all[&p], quad));
            made.lock().expect("as above").put((p, n, JOINED), &format!("{}.joined", name(p)), piece);
        }
    });

    let made = made.into_inner().expect("as above");
    write(&a.out, &made.pieces)?;
    println!(
        "{}: {} programs of {} shaders, {} written by hand, {} joined mesh programs, {:.0} MB, {:.0} s",
        a.out.display(),
        made.pieces.len(),
        all.len(),
        made.ours,
        joined.len(),
        std::fs::metadata(&a.out)?.len() as f64 / 1e6,
        began.elapsed().as_secs_f32()
    );
    let refused: usize = made.refused.values().map(Vec::len).sum();
    // Every build of the game has some of these: nothing a PC draws with, and nothing is missing without them.
    let empty = |why: &str| why.contains("a container without a vertex, pixel, compute or mesh program");
    let skipped: usize = made.refused.iter().filter(|(why, _)| empty(why)).map(|(_, who)| who.len()).sum();
    if skipped > 0 {
        println!("skipped: {skipped} entries of the game that hold no program for a PC (expected, not an error)");
    }
    println!("refused: {}", refused - skipped);
    for (why, who) in made.refused.iter().filter(|(why, _)| !empty(why)) {
        println!("  {:5} {why}: {}", who.len(), who.iter().take(6).cloned().collect::<Vec<_>>().join(" "));
    }
    let pack = hustler_pc::render::pack::Pack::open(&a.out).map_err(anyhow::Error::msg)?;
    let (mut good, mut bad) = (0, 0);
    for (hash, stage) in pack.programs() {
        match pack.program(hash, stage) {
            Ok(_) => good += 1,
            Err(why) => {
                bad += 1;
                if bad < 10 {
                    println!("  read back: {why}");
                }
            }
        }
    }
    println!("read back by the renderer: {good} good, {bad} bad");
    let hdr = larp_shader::emit::hdr_join::ALL.iter().filter(|&&hash| {
        let made = made.pieces.get(&(hash, PIXEL, USUAL)).and_then(|p| Bindings::read(&p.face).ok());
        made.is_some_and(|b| b.words.iter().any(|w| w.1 == Source::Other(hustler_pc::render::hdr::FIRST)))
    });
    println!("HDR settings: {} of {} programs take them", hdr.count(), larp_shader::emit::hdr_join::ALL.len());
    Ok(())
}

/// What a pack holds, as [`write`] put it there, but for programs that are not what they were; and the hashes of those.
fn pieces(pack: &[u8]) -> Result<(BTreeMap<(u64, u8, u8), Piece>, HashSet<u64>)> {
    ensure!(pack.len() >= 16 && pack.starts_with(b"HUSTLER2"), "not a pack");
    let count = u32::from_le_bytes(pack[8..12].try_into()?) as usize;
    let list = pack.get(16..16 + 56 * count).context("a pack that ends early")?;
    let (mut all, mut damaged) = (BTreeMap::new(), HashSet::new());
    for e in list.chunks_exact(56) {
        let word = |at: usize| u32::from_le_bytes(e[at..at + 4].try_into().expect("four")) as usize;
        let (hash, at) = (u64::from_le_bytes(e[..8].try_into()?), u64::from_le_bytes(e[16..24].try_into()?) as usize);
        let (code, face) = (word(12), word(48));
        let bytes = at.checked_add(face + code).and_then(|end| pack.get(at..end));
        let whole = |b: &&[u8]| blake3::hash(&b[face..]).as_bytes()[..8] == e[40..48] && blake3::hash(&b[..face]).as_bytes()[..16] == e[24..40];
        let Some(bytes) = bytes.filter(whole) else {
            damaged.insert(hash);
            continue;
        };
        let stage = match e[8] {
            1 => HwStage::Vs,
            3 => HwStage::Cs,
            MESH => HwStage::Ms,
            _ => HwStage::Ps,
        };
        all.insert((hash, e[8], e[9]), Piece { stage, code: bytes[face..].to_vec(), face: bytes[..face].to_vec(), ours: false });
    }
    Ok((all, damaged))
}

fn write(out: &Path, pieces: &BTreeMap<(u64, u8, u8), Piece>) -> Result<()> {
    let part = out.with_extension("part");
    let mut file = BufWriter::with_capacity(1 << 20, std::fs::File::create(&part).with_context(|| part.display().to_string())?);
    file.write_all(b"HUSTLER2")?;
    file.write_all(&u32::try_from(pieces.len())?.to_le_bytes())?;
    file.write_all(&[0; 4])?;
    let mut at = 16 + 56 * pieces.len() as u64;
    for (&(hash, stage, form), p) in pieces {
        let mark = blake3::hash(&p.face);
        file.write_all(&hash.to_le_bytes())?;
        file.write_all(&[stage, form, 0, 0])?;
        file.write_all(&u32::try_from(p.code.len())?.to_le_bytes())?;
        file.write_all(&at.to_le_bytes())?;
        file.write_all(&mark.as_bytes()[..16])?;
        file.write_all(&blake3::hash(&p.code).as_bytes()[..8])?;
        file.write_all(&u32::try_from(p.face.len())?.to_le_bytes())?;
        file.write_all(&[0; 4])?;
        at += (p.face.len() + p.code.len()) as u64;
    }
    for p in pieces.values() {
        file.write_all(&p.face)?;
        file.write_all(&p.code)?;
    }
    ensure!(file.seek(SeekFrom::Current(0))? == at, "the file has another length than its list says");
    file.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    std::fs::rename(&part, out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_in_this_program_is_whole() {
        assert_eq!(listed(&built_in_list().unwrap()).unwrap().len(), 98_840);
    }

    #[test]
    fn a_list_that_is_none_or_knows_less_is_passed_over() {
        let path = std::env::temp_dir().join(format!("larp-pack-list-{}", std::process::id()));
        for bytes in [&b"VICPSOS1"[..], b"something else"] {
            std::fs::write(&path, bytes).unwrap();
            assert_eq!(list_of_pipelines(Some(&path)).unwrap().len(), PIPELINES_LEN);
        }
        std::fs::remove_file(&path).unwrap();
        assert_eq!(list_of_pipelines(Some(&path)).unwrap().len(), PIPELINES_LEN);
    }

    #[test]
    fn a_damaged_program_is_named_and_the_others_are_kept() {
        let piece = |code: &[u8]| Piece { stage: HwStage::Cs, code: code.to_vec(), face: b"face".to_vec(), ours: false };
        let of = BTreeMap::from([((1, 3, USUAL), piece(b"first")), ((2, 3, USUAL), piece(b"second")), ((3, 3, USUAL), piece(b"third"))]);
        let path = std::env::temp_dir().join(format!("larp-pack-damaged-{}.pack", std::process::id()));
        write(&path, &of).unwrap();
        let mut pack = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!((pieces(&pack).unwrap().0.len(), pieces(&pack).unwrap().1.len()), (3, 0));
        // One byte of the second's code; and the end is missing, which is the third's.
        let at = memchr::memmem::find(&pack, b"second").unwrap();
        pack[at] ^= 1;
        pack.pop();
        let (kept, damaged) = pieces(&pack).unwrap();
        assert_eq!((kept.into_keys().map(|k| k.0).collect::<Vec<_>>(), damaged), (vec![1], HashSet::from([2, 3])));
        assert!(pieces(b"HUSTLER2").is_err() && pieces(&pack[..40]).is_err());
    }
}

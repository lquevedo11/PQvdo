//! The photos taken with the game's phone, as pictures any program shows (F1 > Folders).
//!
//! The game keeps each in a file of its own (`GA...`, no ending) among what it stores besides the saves: something of its own in front, the picture
//! as a JPEG, and what it knows of it behind that. The JPEG is written out as it is: nothing is lost to another round of packing. That it lies there so,
//! and under which names, is known from Coroq's launcher (`PhonePhotos.cs`, GPL-3.0-or-later).
use std::io;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// A file of these is not larger, and there are not more of them.
const MOST_BYTES: u64 = 16 << 20;
const MOST: usize = 4096;

/// The first whole JPEG in there.
fn jpeg(b: &[u8]) -> Option<&[u8]> {
    let starts = b.windows(3).enumerate().filter(|(_, w)| *w == [0xff, 0xd8, 0xff]).map(|(at, _)| at);
    starts.take(8).find_map(|at| whole(&b[at..]).map(|size| &b[at..at + size]))
}

/// How long the JPEG at the start of `b` is, if it is one with a picture and an end.
fn whole(b: &[u8]) -> Option<usize> {
    let (mut at, mut sized) = (2, false);
    loop {
        let (0xff, kind) = (*b.get(at)?, *b.get(at + 1)?) else { return None };
        match kind {
            // (Filling.)
            0xff => {
                at += 1;
                continue;
            }
            0xd9 => return sized.then_some(at + 2),
            _ => {}
        }
        let long = usize::from(u16::from_be_bytes([*b.get(at + 2)?, *b.get(at + 3)?]));
        if long < 2 {
            return None;
        }
        // (The kinds that say how large the picture is: height and width behind its depth.)
        if matches!(kind, 0xc0..=0xcf) && !matches!(kind, 0xc4 | 0xc8 | 0xcc) {
            sized = b.get(at + 5..at + 9)? != [0; 4];
        }
        at += 2 + long;
        if kind == 0xda {
            // The packed picture, to the next marker that is none of its own.
            while !(*b.get(at)? == 0xff && !matches!(*b.get(at + 1)?, 0 | 0xd0..=0xd7)) {
                at += 1;
            }
        }
    }
}

/// Year, month, day, hour, minute, second of so many seconds after 1970.
fn date(seconds: i64) -> [i64; 6] {
    let (days, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    [yoe + era * 400 + i64::from(month <= 2), month, doy - (153 * mp + 2) / 5 + 1, rest / 3600, rest / 60 % 60, rest % 60]
}

/// The name for a photo that was kept at `when`, with the clock `ahead` seconds.
fn name(slot: &str, when: SystemTime, ahead: i64) -> String {
    let seconds = when.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let [y, m, d, h, min, s] = date(seconds + ahead);
    format!("Phone_{y:04}-{m:02}-{d:02}_{h:02}-{min:02}-{s:02}_{slot}.jpg")
}

/// How many of the photos in `from` are new in `to`, how many were there already, and how many have no picture that can be read.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Written {
    pub new: usize,
    pub there: usize,
    pub unread: usize,
}

/// Writes the photos of `from` into `to`, each once.
pub(crate) fn write_out(from: &Path, to: &Path, ahead: i64) -> io::Result<Written> {
    let mut done = Written::default();
    let files = match std::fs::read_dir(from) {
        Ok(files) => files,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(done),
        Err(e) => return Err(e),
    };
    for file in files.flatten().take(MOST) {
        let slot = file.file_name().to_string_lossy().into_owned();
        let Ok(about) = file.metadata() else { continue };
        if !about.is_file() || !slot.starts_with("GA") || slot.len() > 16 || !slot.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
            continue;
        }
        let when = about.modified().unwrap_or(UNIX_EPOCH);
        let path = to.join(name(&slot, when, ahead));
        if path.exists() {
            done.there += 1;
            continue;
        }
        let bytes = if about.len() <= MOST_BYTES { std::fs::read(file.path()).unwrap_or_default() } else { Vec::new() };
        let Some(picture) = jpeg(&bytes) else {
            done.unread += 1;
            continue;
        };
        std::fs::create_dir_all(to)?;
        // (Whole or not at all: a half one would count as there the next time.)
        let half = path.with_extension("part");
        std::fs::write(&half, picture).and_then(|()| std::fs::rename(&half, &path)).inspect_err(|_| _ = std::fs::remove_file(&half))?;
        if let Ok(file) = std::fs::File::options().write(true).open(&path) {
            _ = file.set_modified(when);
        }
        done.new += 1;
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// The least that has the shape of one: a table, how large it is, a scan with a `ff 00` and a restart in it.
    fn picture(mark: u8) -> Vec<u8> {
        let mut b = vec![0xff, 0xd8, 0xff, 0xdb, 0, 4, mark, 2];
        b.extend([0xff, 0xc0, 0, 11, 8, 0, 90, 0, 160, 1, 1, 0x11, 0]);
        b.extend([0xff, 0xda, 0, 8, 1, 1, 0, 0, 63, 0, 7, 0xff, 0, 9, 0xff, 0xd3, 5, 0xff, 0xd9]);
        b
    }

    #[test]
    fn the_picture_is_found_between_what_the_game_puts_around_it() {
        let own = picture(1);
        assert_eq!(whole(&own), Some(own.len()));
        let file = [&[1, 0, 0, 0, 0xff, 0xd8, 0xff, 7][..], &own, b"JSON{\"at\":1}", &[0xff, 0xd9]].concat();
        assert_eq!(jpeg(&file), Some(&own[..]));
        // One that breaks off, one without a size, none.
        assert_eq!(jpeg(&own[..own.len() - 2]), None);
        assert_eq!(jpeg(&[0xff, 0xd8, 0xff, 0xd9]), None);
        assert_eq!((jpeg(&[]), jpeg(&[0; 500])), (None, None));
        // However it is broken, nothing is read past its end.
        for cut in 0..file.len() {
            _ = jpeg(&file[..cut]);
        }
    }

    #[test]
    fn the_time_in_a_name_is_the_clocks() {
        assert_eq!(date(0), [1970, 1, 1, 0, 0, 0]);
        assert_eq!(date(1_709_210_096), [2024, 2, 29, 12, 34, 56]);
        let at = UNIX_EPOCH + Duration::from_secs(1_798_761_599);
        assert_eq!(name("GA411_3", at, 0), "Phone_2026-12-31_23-59-59_GA411_3.jpg");
        assert_eq!(name("GA411_3", at, 3600), "Phone_2027-01-01_00-59-59_GA411_3.jpg");
    }

    #[test]
    fn each_is_written_once_and_the_games_own_files_stay_as_they_are() {
        let top = std::env::temp_dir().join(format!("fruki-photos-{}", std::process::id()));
        let (from, to) = (top.join("storage"), top.join("phone"));
        assert_eq!(write_out(&from, &to, 0).unwrap(), Written::default());
        std::fs::create_dir_all(&from).unwrap();
        let kept = [&[9, 9][..], &picture(3), b"rest"].concat();
        std::fs::write(from.join("GA411_1"), &kept).unwrap();
        std::fs::write(from.join("GA812_22"), b"no picture").unwrap();
        std::fs::write(from.join("settings.xml"), picture(4)).unwrap();
        assert_eq!(write_out(&from, &to, 0).unwrap(), Written { new: 1, there: 0, unread: 1 });
        assert_eq!(write_out(&from, &to, 0).unwrap(), Written { new: 0, there: 1, unread: 1 });
        let made: Vec<_> = std::fs::read_dir(&to).unwrap().flatten().map(|f| f.path()).collect();
        assert_eq!(made.len(), 1);
        assert_eq!((std::fs::read(&made[0]).unwrap(), std::fs::read(from.join("GA411_1")).unwrap()), (picture(3), kept));
        // Another photo in the same place of the game's later on is another picture.
        std::fs::write(from.join("GA411_1"), picture(5)).unwrap();
        std::fs::File::options().write(true).open(from.join("GA411_1")).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(5)).unwrap();
        assert_eq!(write_out(&from, &to, 0).unwrap().new, 1);
        assert_eq!(std::fs::read_dir(&to).unwrap().count(), 2);
        std::fs::remove_dir_all(&top).unwrap();
    }
}

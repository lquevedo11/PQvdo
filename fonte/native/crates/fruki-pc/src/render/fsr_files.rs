//! Where AMD's files for FSR are looked for, which the player has: this program brings none.
//!
//! In this order: the folder `FRUKI_MOTOR_FSR_PATH` names; `fsr` beside this program; `fsr` beside `fruki-motor.exe`, which is one folder above `native`,
//! where it puts this program; and the folder `fruki-motor get-fsr` fills, once every file of that is there. The first with what it takes to make a
//! picture larger is it; where that one has no frame generation, that file comes from the first with all three ([`super::folder`]).
use std::path::{Path, PathBuf};

use super::{LIBRARY, UPSCALER, generated::PART};

/// What it takes to make a picture larger.
const USED: [&str; 2] = [LIBRARY, UPSCALER];
/// What `fruki-motor get-fsr` fetches: only with all of them did it come to its end.
const FETCHED: [&str; 3] = [LIBRARY, UPSCALER, PART];

/// Where Intel's for its frame generation are looked for: the same places, by other names.
pub(in super::super) fn places_of_intels(home: Option<&Path>) -> Vec<Place> {
    use super::super::xess::{LATENCY, PART};
    const FILES: [&str; 2] = [PART, LATENCY];
    let program = std::env::current_exe().ok().and_then(|exe| exe.parent().map(PathBuf::from));
    let fetched = Place { what: "what fruki-motor.exe get-xess fetches", folder: home.map(|h| h.join("intel-xess")), files: &FILES };
    beside(Place { what: "FRUKI_MOTOR_XESS_PATH", folder: of("FRUKI_MOTOR_XESS_PATH"), files: &FILES }, "xess", program.as_deref(), fetched)
}

/// A folder to look in, what it is, and the files it has to have.
#[derive(Clone)]
pub(in super::super) struct Place {
    what: &'static str,
    folder: Option<PathBuf>,
    files: &'static [&'static str],
}

fn of(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The Fruki folder: `fruki-motor.exe` sets `FRUKI_MOTOR_HOME` where the player has moved it.
pub(in super::super) fn home() -> Option<PathBuf> {
    of("FRUKI_MOTOR_HOME").or_else(|| Some(of("LOCALAPPDATA")?.join("fruki-motor")))
}

pub(super) fn places(home: Option<&Path>) -> Vec<Place> {
    let program = std::env::current_exe().ok().and_then(|exe| exe.parent().map(PathBuf::from));
    all(of("FRUKI_MOTOR_FSR_PATH"), program.as_deref(), home)
}

fn all(named: Option<PathBuf>, program: Option<&Path>, home: Option<&Path>) -> Vec<Place> {
    let fetched = Place { what: "what fruki-motor.exe get-fsr fetches", folder: home.map(|h| h.join("amd-fidelityfx")), files: &FETCHED };
    beside(Place { what: "FRUKI_MOTOR_FSR_PATH", folder: named, files: &USED }, "fsr", program, fetched)
}

/// The folder that is `named`, those called `folder` beside the program and beside `fruki-motor.exe`, and the one with what was `fetched`.
fn beside(named: Place, folder: &str, program: Option<&Path>, fetched: Place) -> Vec<Place> {
    let files = named.files;
    let above = program.filter(|p| p.file_name().is_some_and(|name| name.eq_ignore_ascii_case("native"))).and_then(Path::parent);
    let mut all = vec![named, Place { what: "beside the program", folder: program.map(|p| p.join(folder)), files }];
    if let Some(above) = above {
        all.push(Place { what: "beside fruki-motor.exe", folder: Some(above.join(folder)), files });
    }
    all.push(fetched);
    all
}

/// The first folder with all three of AMD's: also what makes the pictures between.
pub(super) fn whole(places: &[Place]) -> Result<(PathBuf, String), String> {
    first(&places.iter().map(|place| Place { files: &FETCHED, ..place.clone() }).collect::<Vec<_>>())
}

/// The first folder with its files, and in words those before it that are there without them; or in words where it was looked for.
pub(in super::super) fn first(places: &[Place]) -> Result<(PathBuf, String), String> {
    let (mut looked, mut passed) = (Vec::new(), Vec::new());
    for Place { what, folder, files } in places {
        let Some(folder) = folder else {
            looked.push(format!("{what} (not set)"));
            continue;
        };
        let lacks: Vec<_> = files.iter().copied().filter(|file| !folder.join(file).is_file()).collect();
        if lacks.is_empty() {
            return Ok((folder.clone(), passed.join(", ")));
        }
        if folder.is_dir() {
            passed.push(format!("{} ({what}: lacks {})", folder.display(), lacks.join(" and ")));
            looked.extend(passed.last().cloned());
        } else {
            looked.push(format!("{} ({what}: no such folder)", folder.display()));
        }
    }
    Err(looked.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(folder: &Path, files: &[&str]) {
        std::fs::create_dir_all(folder).unwrap();
        files.iter().for_each(|f| std::fs::write(folder.join(f), b"x").unwrap());
    }

    #[test]
    fn the_first_folder_with_all_it_takes_is_it() {
        let root = std::env::temp_dir().join(format!("hustler-fsr-files-{}", std::process::id()));
        let (program, home, named) = (root.join("fruki-motor").join("native"), root.join("home"), root.join("named"));
        let (beside, above, fetched) = (program.join("fsr"), root.join("fruki-motor").join("fsr"), home.join("amd-fidelityfx"));
        let look = |named: Option<&PathBuf>| first(&all(named.cloned(), Some(&program), Some(&home)));
        // Nowhere: it says every place.
        let said = look(None).unwrap_err();
        assert!(said.starts_with("FRUKI_MOTOR_FSR_PATH (not set)"), "{said}");
        for folder in [&beside, &above, &fetched] {
            assert!(said.contains(&format!("{} (", folder.display())), "{said}");
        }
        // Half a fetch is none, also with what the upscaler takes.
        put(&fetched, &USED);
        let said = look(None).unwrap_err();
        assert!(said.contains("lacks amd_fidelityfx_framegeneration_dx12.dll"), "{said}");
        put(&fetched, &FETCHED);
        assert_eq!(look(None), Ok((fetched.clone(), String::new())));
        // From the last to the first; one with the loader alone is passed by, and named.
        for (folder, next) in [(&above, &fetched), (&beside, &above), (&named, &beside)] {
            let given = (folder == &named).then_some(&named);
            put(folder, &[LIBRARY]);
            let (found, passed) = look(given).unwrap();
            assert_eq!(&found, next);
            assert!(passed.contains(&folder.display().to_string()) && passed.contains(UPSCALER), "{passed}");
            put(folder, &USED);
            assert_eq!(look(given), Ok((folder.clone(), String::new())));
        }
        // The player's own upscaler stays, and AMD's frame generation comes to it from further back, if it is there.
        let folder = || super::super::folder(Some(&home), &all(Some(named.clone()), Some(&program), Some(&home))).unwrap().0;
        std::fs::write(named.join(UPSCALER), "the player's").unwrap();
        let made = folder();
        assert_eq!(made, home.join(super::super::JOINED));
        assert_eq!([LIBRARY, UPSCALER, PART].map(|f| std::fs::read_to_string(made.join(f)).unwrap()), ["x", "the player's", "x"]);
        std::fs::remove_file(fetched.join(PART)).unwrap();
        assert_eq!(folder(), named);
        put(&named, &[PART]);
        assert_eq!(folder(), named);
        // Only `native` has fruki-motor.exe above it.
        assert_eq!(all(None, Some(&root), None).len(), 3);
        assert_eq!(all(None, Some(&program), None).len(), 4);
        std::fs::remove_dir_all(&root).unwrap();
    }
}

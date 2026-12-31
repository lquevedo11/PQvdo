//! The files the game is made of, by the list that lies among them (`layout_*.xml`, which the game's makers put there): without one of them the engine
//! stops soon after the start, at a stop that names none. Some copies have such a file under another name, or in a folder too deep.

use std::collections::HashSet;
use std::path::Path;

use fruki_core::i18n::{format as tr_format, text as tr};

/// One that is not where the list has it, and where one lies that may be it.
#[derive(Debug, PartialEq)]
struct Missing {
    file: String,
    instead: Option<String>,
}

/// Those the engine opens; the rest of the list is the console's own.
const KINDS: [&str; 2] = [".rpf", ".ttpf"];
/// So many are named to the player; the log has all.
const NAMED: usize = 8;
/// The files the player went on without, so that the same ones are asked about once.
const WENT_ON: &str = "went-on-without.txt";

/// Whether to start. The player is asked if files are missing.
pub(super) fn go_on(game: &Path, native: &Path) -> bool {
    let Some(folder) = game.parent() else { return true };
    let missing = missing(folder);
    if missing.is_empty() {
        return true;
    }
    for m in &missing {
        println!("native         the game's file {} is missing{}", m.file, m.instead.as_ref().map_or_else(String::new, |i| format!("; there is {i}")));
    }
    let all = missing.iter().map(|m| m.file.as_str()).collect::<Vec<_>>().join("\n");
    let kept = native.join(WENT_ON);
    if std::fs::read_to_string(&kept).is_ok_and(|before| before == all) {
        return true;
    }
    if !crate::sdk_offer::yes_in_box(&told(&missing)) {
        println!("native         the player did not start without them");
        return false;
    }
    // (Where that cannot be kept the next start asks again.)
    let _ = std::fs::create_dir_all(native).and_then(|()| std::fs::write(&kept, all));
    true
}

fn told(missing: &[Missing]) -> String {
    let mut lines: Vec<String> = missing
        .iter()
        .take(NAMED)
        .map(|m| match &m.instead {
            Some(instead) => tr_format("native.files.instead", &[&m.file, instead]),
            None => m.file.clone(),
        })
        .collect();
    if missing.len() > NAMED {
        lines.push(tr_format("native.files.more", &[&(missing.len() - NAMED)]));
    }
    format!("{}\n\n{}\n\n{}", tr("native.files.missing"), lines.join("\n"), tr("native.files.ask"))
}

/// None if there is no list, or more than one.
fn missing(folder: &Path) -> Vec<Missing> {
    let Ok(all) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut lists = all.flatten().filter(|f| {
        let name = f.file_name().to_string_lossy().to_ascii_lowercase();
        name.starts_with("layout_") && name.ends_with(".xml")
    });
    let (Some(list), None) = (lists.next(), lists.next()) else { return Vec::new() };
    let files = listed(&std::fs::read_to_string(list.path()).unwrap_or_default());
    let known: HashSet<String> = files.iter().map(|f| f.to_ascii_lowercase()).collect();
    // (An empty one was begun and never copied.)
    let there = |file: &str| std::fs::metadata(folder.join(file)).is_ok_and(|m| m.is_file() && m.len() > 0);
    files.into_iter().filter(|file| !there(file)).map(|file| Missing { instead: instead(folder, &file, &known, there), file }).collect()
}

/// The files of the kinds above in the list's text, from the game's folder on.
fn listed(text: &str) -> Vec<String> {
    fn value<'a>(line: &'a str, name: &str) -> Option<&'a str> {
        let from = line.find(name)? + name.len();
        line[from..].split('"').next()
    }
    text.lines()
        .filter_map(|line| Some((value(line, "DestinationPath=\"")?, value(line, "Include=\"")?)))
        .filter(|(_, name)| KINDS.iter().any(|kind| name.to_ascii_lowercase().ends_with(kind)))
        .map(|(folder, name)| format!("{}{name}", folder.trim_start_matches('\\')))
        // (A path that leads out of the folder is none of the game's.)
        .filter(|file| !file.contains("..") && !file.contains(':'))
        .collect()
}

/// Where `file` may be: beside its place with something added to its name, or in a folder that lies in one of the same name.
fn instead(folder: &Path, file: &str, known: &HashSet<String>, there: impl Fn(&str) -> bool) -> Option<String> {
    if let Some((first, _)) = file.split_once('\\') {
        let deeper = format!("{first}\\{file}");
        if there(&deeper) {
            return Some(deeper);
        }
    }
    let (at, name) = file.rsplit_once('\\').map_or(("", file), |(at, name)| (at, name));
    let stem = name.rsplit_once('.')?.0.to_ascii_lowercase();
    let mut like: Vec<String> = std::fs::read_dir(folder.join(at))
        .ok()?
        .flatten()
        .map(|f| f.file_name().to_string_lossy().into_owned())
        .filter(|f| f.to_ascii_lowercase().starts_with(&stem))
        .map(|f| if at.is_empty() { f } else { format!("{at}\\{f}") })
        .filter(|f| !known.contains(&f.to_ascii_lowercase()) && there(f))
        .collect();
    // (The nearest name.)
    like.sort_by_key(String::len);
    like.into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::super::tests::Scratch;
    use super::*;

    const LIST: &str = r#"<Package>
  <Chunk Id="1000">
    <FileGroup SourcePath=".\" DestinationPath="\" Include="logo.png" />
    <FileGroup SourcePath=".\..\content\" DestinationPath="\" Include="levels.rpf" />
    <FileGroup SourcePath=".\..\content\data\ttdb\terrain\" DestinationPath="\data\ttdb\terrain\" Include="terrain_0_1.ttpf" />
    <FileGroup SourcePath=".\..\content\data\ttdb\terrain\" DestinationPath="\data\ttdb\terrain\" Include="terrain_0_1_far.ttpf" />
    <FileGroup SourcePath=".\..\packs\one\content\" DestinationPath="\pack\one\" Include="one.rpf" />
    <FileGroup SourcePath=".\" DestinationPath="\..\" Include="outside.rpf" />
  </Chunk>
</Package>"#;

    fn put(folder: &Path, file: &str, text: &str) {
        let at = folder.join(file);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }

    #[test]
    fn files_the_games_own_list_has_are_missed_and_likely_ones_named() {
        let scratch = Scratch::new("files");
        let folder = &scratch.0;
        assert!(missing(folder).is_empty(), "no list, no question");
        put(folder, "layout_1_xs.xml", LIST);
        for file in ["levels.rpf", r"data\ttdb\terrain\terrain_0_1.ttpf", r"data\ttdb\terrain\terrain_0_1_far.ttpf", r"pack\one\one.rpf"] {
            put(folder, file, "x");
        }
        assert!(missing(folder).is_empty());
        // One with something added to its name; the other that begins like it is itself in the list.
        std::fs::rename(folder.join(r"data\ttdb\terrain\terrain_0_1.ttpf"), folder.join(r"data\ttdb\terrain\terrain_0_1-012.ttpf")).unwrap();
        // A folder too deep, and one that is empty.
        put(folder, r"pack\pack\one\one.rpf", "x");
        std::fs::remove_dir_all(folder.join(r"pack\one")).unwrap();
        put(folder, "levels.rpf", "");
        let expected = [
            ("levels.rpf", None),
            (r"data\ttdb\terrain\terrain_0_1.ttpf", Some(r"data\ttdb\terrain\terrain_0_1-012.ttpf")),
            (r"pack\one\one.rpf", Some(r"pack\pack\one\one.rpf")),
        ];
        let found = missing(folder);
        assert_eq!(found, expected.map(|(file, instead)| Missing { file: file.into(), instead: instead.map(Into::into) }));
        let told = told(&found);
        assert!(told.contains("levels.rpf") && told.contains("terrain_0_1-012.ttpf") && !told.contains("native.files"), "{told}");
        // With two lists nobody knows which one is this copy's.
        put(folder, "layout_2_xs.xml", LIST);
        assert!(missing(folder).is_empty());
    }

    #[test]
    fn a_start_goes_on_without_files_the_player_went_on_without() {
        let scratch = Scratch::new("files-went-on");
        let folder = &scratch.0;
        put(folder, "layout_1_xs.xml", LIST);
        let native = folder.join("native");
        put(&native, WENT_ON, &missing(folder).iter().map(|m| m.file.as_str()).collect::<Vec<_>>().join("\n"));
        assert!(go_on(&folder.join("game.exe"), &native));
    }

    #[test]
    #[ignore = "needs the game's folder in FRUKI_MOTOR_TEST_GAME"]
    fn a_whole_copy_of_the_game_misses_nothing() {
        let folder = std::env::var_os("FRUKI_MOTOR_TEST_GAME").expect("FRUKI_MOTOR_TEST_GAME");
        assert_eq!(missing(Path::new(&folder)), []);
    }

    #[test]
    fn many_missing_files_are_counted() {
        let of = |n: usize| (0..n).map(|i| Missing { file: format!("file{i}.rpf"), instead: None }).collect::<Vec<_>>();
        assert!(told(&of(NAMED)).contains("file7.rpf"));
        let many = told(&of(NAMED + 5));
        assert!(many.contains("file7.rpf") && !many.contains("file8.rpf") && many.contains('5'), "{many}");
    }
}

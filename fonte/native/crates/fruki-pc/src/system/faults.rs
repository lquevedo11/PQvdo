//! What the card's driver, and the PC itself, wrote into Windows' own list of events lately.
//!
//! A lost card says "hung" to a program and no more. The driver writes down what it was (a read of memory that is not there, an instruction it does
//! not know, a card that does not answer) with the place, and a player rarely finds that list. So each start puts the last days' lines into the log:
//! the start after a lost card has the reason beside it. Only read, on a thread of its own; without such a list (Wine) nothing is said.

use windows_sys::Win32::System::EventLog::{
    EVT_HANDLE, EvtClose, EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryReverseDirection, EvtRender, EvtRenderEventXml,
};

/// Who writes about cards (NVIDIA's, AMD's and Intel's drivers, and Windows for a driver that did not answer), and about faults of the PC.
const WRITERS: [&str; 9] =
    ["nvlddmkm", "Display", "amdkmdag", "amdwddmg", "igfx", "igfxn", "igfxnd", "igfxnds", "Microsoft-Windows-WHEA-Logger"];
/// How far back: three days.
const BACK_MS: u64 = 3 * 24 * 60 * 60 * 1000;
/// So many events are looked at, and so many lines are written.
const LOOKED_AT: usize = 200;
const LINES: usize = 16;

/// One of them: when, by whom, its number, and what it says (empty: nothing in words).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Fault {
    when: String,
    writer: String,
    id: u32,
    says: String,
}

/// Begins to look; the lines come when they are there.
pub(crate) fn begins() {
    let look = || {
        let all = lately();
        for (fault, times) in together(all).into_iter().take(LINES) {
            let Fault { when, writer, id, says } = fault;
            let more = if times > 1 { format!(" ({times} times in that minute)") } else { String::new() };
            tracing::info!("Windows' list of events: {when} {writer} {id}: {says}{more}");
        }
    };
    if let Err(e) = std::thread::Builder::new().name("fruki-faults".into()).spawn(look) {
        tracing::debug!("Windows' list of events: not looked at ({e})");
    }
}

/// What to ask the list for.
fn question() -> String {
    let writers = WRITERS.map(|w| format!("@Name='{w}'")).join(" or ");
    format!("*[System[Provider[{writers}] and (Level=1 or Level=2 or Level=3) and TimeCreated[timediff(@SystemTime) <= {BACK_MS}]]]")
}

/// What makes two of them the same: the minute, the writer, its number and the words, but not which part of the card said it (a program that goes
/// wrong does so in dozens of them at once). Of the registers it names, the place of the instruction stays.
fn alike(fault: &Fault) -> (String, String, u32, String) {
    let mut says = fault.says.clone();
    if let (Some(from), Some(to)) = (says.find("(GPC"), says.find(')')) {
        if from < to {
            says.replace_range(from..=to, "");
        }
    }
    if says.contains("ESR ") {
        says = says.split_whitespace().filter_map(|word| word.split_once('=')).map(|(_, value)| value).skip(1).collect::<Vec<_>>().join(" ");
    }
    (fault.when.chars().take(16).collect(), fault.writer.clone(), fault.id, says)
}

/// Those are one line, with how often: in the order of the newest.
fn together(all: Vec<Fault>) -> Vec<(Fault, usize)> {
    let mut out: Vec<(Fault, usize)> = Vec::new();
    for fault in all {
        match out.iter_mut().find(|(f, _)| alike(f) == alike(&fault)) {
            Some((_, times)) => *times += 1,
            None => out.push((fault, 1)),
        }
    }
    out
}

/// What stands between two texts.
fn between<'a>(text: &'a str, from: &str, to: &str) -> Option<&'a str> {
    let rest = &text[text.find(from)? + from.len()..];
    rest.find(to).map(|end| &rest[..end])
}

/// An event as Windows writes it out. The PC's name, which is in there too, is left where it is.
fn read(xml: &str) -> Option<Fault> {
    let quoted = |from: &str| between(xml, &format!("{from}'"), "'").or_else(|| between(xml, &format!("{from}\""), "\""));
    let writer = quoted("<Provider Name=")?.to_owned();
    let when = quoted("<TimeCreated SystemTime=")?;
    let id = between(xml, "<EventID", "</EventID>")?.rsplit('>').next()?.trim().parse().ok()?;
    // (The first says which device of Windows' it was, a number of its own at each start.)
    let says = if writer.contains("WHEA") {
        "a fault of the PC's own parts (processor, memory or a slot)".to_owned()
    } else {
        xml.split("<Data>").skip(1).filter_map(|d| d.split("</Data>").next()).map(str::trim).find(|d| !d.is_empty() && !d.starts_with('\\')).unwrap_or("").to_owned()
    };
    // (That a program asked Windows to look for the screens again is no fault, and comes with every start of some.)
    if writer == "Display" && matches!(id, 4106 | 4107) {
        return None;
    }
    Some(Fault { when: when.split('.').next().unwrap_or(when).to_owned() + "Z", writer, id, says })
}

/// The newest first.
fn lately() -> Vec<Fault> {
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (list, question) = (wide("System"), wide(&question()));
    // SAFETY: two texts with an end.
    let found = unsafe { EvtQuery(0, list.as_ptr(), question.as_ptr(), EvtQueryChannelPath | EvtQueryReverseDirection) };
    if found == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    while out.len() < LOOKED_AT {
        let mut events: [EVT_HANDLE; 16] = [0; 16];
        let mut n = 0;
        // SAFETY: room for as many as are asked for.
        if unsafe { EvtNext(found, events.len() as u32, events.as_mut_ptr(), 2000, 0, &mut n) } == 0 {
            break;
        }
        for &event in &events[..n as usize] {
            out.extend(written(event).as_deref().and_then(read));
            // SAFETY: ours, and not used again.
            unsafe { EvtClose(event) };
        }
    }
    // SAFETY: as above.
    unsafe { EvtClose(found) };
    out
}

fn written(event: EVT_HANDLE) -> Option<String> {
    let mut text = vec![0_u16; 8192];
    let (mut used, mut parts) = (0, 0);
    // SAFETY: room of the size said, in bytes.
    let good = unsafe { EvtRender(0, event, EvtRenderEventXml, (text.len() * 2) as u32, text.as_mut_ptr().cast(), &mut used, &mut parts) };
    (good != 0).then(|| String::from_utf16_lossy(&text[..(used as usize / 2).min(text.len())]).trim_end_matches('\0').to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NVIDIAS: &str = "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='nvlddmkm'/><EventID Qualifiers='0'>13</EventID><Level>2</Level><TimeCreated SystemTime='2026-12-27T02:40:57.0231561Z'/><Computer>SOMEBODYS-PC</Computer><Security/></System><EventData><Data>\\Device\\0000016d</Data><Data>Graphics SM Warp Exception on (GPC 4, TPC 3, SM 0): MMU Fault</Data><Binary>00</Binary></EventData></Event>";

    #[test]
    fn a_driver_says_what_it_was_and_the_pcs_name_stays_out() {
        let fault = read(NVIDIAS).unwrap();
        assert_eq!(fault, Fault { when: "2026-12-27T02:40:57Z".into(), writer: "nvlddmkm".into(), id: 13, says: "Graphics SM Warp Exception on (GPC 4, TPC 3, SM 0): MMU Fault".into() });
        assert!(!format!("{fault:?}").contains("SOMEBODYS"));
        // With other quotes, without words, and what is no event at all.
        let other = NVIDIAS.replace('\'', "\"").replace("Graphics SM Warp Exception on (GPC 4, TPC 3, SM 0): MMU Fault", "");
        assert_eq!(read(&other).map(|f| (f.id, f.says)), Some((13, String::new())));
        assert_eq!(read("<Event/>"), None);
        let display = |id: &str| NVIDIAS.replace("nvlddmkm", "Display").replace(">13<", &format!(">{id}<"));
        assert_eq!([read(&display("4107")).is_none(), read(&display("4101")).is_none()], [true, false]);
        assert_eq!(read(""), None);
    }

    #[test]
    fn a_fault_of_the_pc_is_told_without_its_fields() {
        let xml = NVIDIAS.replace("nvlddmkm", "Microsoft-Windows-WHEA-Logger");
        assert!(read(&xml).unwrap().says.starts_with("a fault of the PC's own parts"));
    }

    #[test]
    fn one_loss_is_a_few_lines_and_two_are_told_apart() {
        let fault = |when: &str, says: &str| Fault { when: format!("2026-12-27T{when}Z"), writer: "nvlddmkm".into(), id: 13, says: says.into() };
        let esr = |at: &str, first: &str, place: &str| format!("Graphics Exception: ESR {at}730={first} {at}734=0x4 {at}728={place} {at}72c=0x1104");
        let all = vec![
            fault("09:00:01", "Graphics SM Warp Exception on (GPC 4, TPC 3, SM 0): MMU Fault"),
            fault("02:40:57", "Graphics SM Warp Exception on (GPC 4, TPC 3, SM 0): MMU Fault"),
            fault("02:40:57", &esr("0x548", "0x81b0017", "0x1c813b60")),
            fault("02:40:57", "Graphics SM Warp Exception on (GPC 1, TPC 0, SM 1): MMU Fault"),
            fault("02:40:56", &esr("0x545", "0x80e0017", "0x1c813b60")),
            fault("02:40:56", &esr("0x545", "0x80e0017", "0x2d000000")),
        ];
        let lines = together(all.clone());
        assert_eq!(lines, [(all[0].clone(), 1), (all[1].clone(), 2), (all[2].clone(), 2), (all[5].clone(), 1)]);
    }

    /// Windows takes the question (a wrong one finds nothing and says so), and whatever it has can be read.
    #[test]
    fn windows_understands_the_question() {
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (list, text) = (wide("System"), wide(&question()));
        // SAFETY: two texts with an end.
        let found = unsafe { EvtQuery(0, list.as_ptr(), text.as_ptr(), EvtQueryChannelPath | EvtQueryReverseDirection) };
        assert!(found != 0, "{}", std::io::Error::last_os_error());
        // SAFETY: ours.
        unsafe { EvtClose(found) };
        for fault in lately() {
            assert!(fault.when.starts_with("20") && WRITERS.contains(&fault.writer.as_str()), "{fault:?}");
        }
        for (fault, times) in together(lately()) {
            println!("{times}x {fault:?}");
        }
    }
}

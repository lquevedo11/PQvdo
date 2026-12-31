use super::*;

/// Figures as a game has them.
fn facts() -> Facts {
    let mut numbers = Figures::of_frames(&(0..3000).map(|i| if i % 97 == 0 { 31.0 } else { 16.4 + (i % 7) as f32 * 0.1 }).collect::<Vec<_>>());
    (numbers.card, numbers.processor, numbers.waiting) = (Some(97.0), Some([41.0, 55.0]), 12);
    let mut held = [0.0; KINDS];
    for (on, us) in [(On::Card, 5200.0), (On::Screen, 900.0), (On::Lists, 700.0), (On::Buffers, 610.0), (On::Pages, 90.0), (On::Heaps, 20.0)] {
        held[on as usize] = us;
    }
    let gb = |n: f64| (n * f64::from(1 << 30)) as u64;
    Facts {
        numbers,
        size: [2560, 1440],
        model: "Xbox Series X",
        build: "v2026.12.23.01",
        made: Made { output: [2560, 1440], upscaler: Some(("DLSS", [1704, 960])), fsr: None, hdr: true, reflex: 1, rays: true, reconstruction: State::Off },
        each: Some(Each { draws: 5312.0, late: 0.0, held }),
        reflex: Some(37.4),
        pipelines: 8421,
        card: Some([[gb(8.6), gb(11.0)], [gb(0.7), gb(15.6)]]),
        kept: Kept { files: gb(4.1), later: 0, free: gb(0.3), drawn: gb(1.7), buffers: gb(1.9) },
        memory: Some(Memory { game: gb(9.4), committed: gb(14.2), free: gb(12.6), all: gb(31.2), left: gb(30.1) }),
        warm: Some(("64 °C".into(), temps::Heat::Normal)),
        lanes: None,
        specs: ["CPU Ryzen 7 7800X3D 8-Core", "CPU 4.85 GHz  16 threads", "RAM 31 GB  6000 MT/s  2 sticks", "GPU GeForce RTX 5070  12 GB"].map(str::to_owned).to_vec(),
        graphs: std::array::from_fn(|g| (0..HISTORY).map(|i| 0.55 + 0.2 * ((i + g * 30) as f32 / 17.0).sin()).collect()),
        cost: 12.0,
    }
}

/// Every name with its number: the rows', and those of the parts of a bar.
fn values(rows: &[Row]) -> Vec<(&str, &str)> {
    rows.iter().filter_map(|r| if let Row::Metric { label, value, .. } | Row::Part { label, value, .. } = r { Some((*label, value.as_str())) } else { None }).collect()
}

#[test]
fn f3_shows_all_or_nothing() {
    assert_eq!([NOTHING, SMALL, MEDIUM, ALL].map(shown_or_not), [ALL, NOTHING, NOTHING, NOTHING]);
}

#[test]
fn f9_goes_through_every_size() {
    assert_eq!([NOTHING, SMALL, MEDIUM, ALL].map(next_size), [SMALL, MEDIUM, ALL, NOTHING]);
    // The menu's values, by their places in its row, and what a player may write.
    assert_eq!(["0", "mini", "1", "large"].map(size_named), [NOTHING, SMALL, MEDIUM, ALL]);
    assert_eq!(["", " Off ", "simple", "medium", "FULL"].map(size_named), [NOTHING, NOTHING, SMALL, MEDIUM, ALL]);
}

/// The medium panel is read while playing: how fast it runs, what is full, what makes the picture.
#[test]
fn the_medium_one_has_what_one_looks_at_most() {
    let mut facts = facts();
    let look = Look::default();
    let of = facts.glance(&look);
    let meters = |of: &Stats| -> Vec<_> {
        of.rows.iter().filter_map(|r| if let Row::Meter { label, value, part, colour } = r { Some((*label, value.clone(), (part * 100.0).round() as u32, *colour)) } else { None }).collect()
    };
    let said = |label, value: &str, part| (label, value.to_owned(), part, theme::TEXT_MAIN);
    assert_eq!(meters(&of), [said("GPU", "97%", 97), said("VRAM", "8.6/11.0 GB", 78), said("CPU", "55%", 55), said("RAM", "18.6/31 GB", 60)]);
    let names: Vec<_> = values(&of.rows).iter().map(|v| v.0).collect();
    assert_eq!(names, ["FPS", "Frame", "1% low", "Longest", "Upscaler", "Output", "Shaders"]);
    assert!(of.graphs.is_none() && of.below.is_empty());
    let gb = |n: f64| (n * f64::from(1 << 30)) as u64;
    facts.card = Some([[gb(10.8), gb(11.0)], [0, gb(8.0)]]);
    assert_eq!(meters(&facts.glance(&look))[1].3, theme::ERROR, "a full card");
    // Nothing known: no meters, no two lines after another.
    let none = Facts::default().glance(&look);
    assert!(meters(&none).is_empty() && none.rows.windows(2).all(|two| two != [Row::Divider, Row::Divider]));
}

#[test]
fn the_upscaler_s_line_says_what_ray_reconstruction_does() {
    let mut facts = facts();
    let mut line = |state, upscaler| {
        (facts.made.reconstruction, facts.made.upscaler) = (state, upscaler);
        let rows = facts.stats(&Look::default()).rows;
        rows.iter().find_map(|r| if let Row::Metric { label: "Upscaler", value, colour, .. } = r { Some((value.clone(), *colour == theme::WARNING)) } else { None }).unwrap()
    };
    let dlss = Some(("DLSS", [1704, 960]));
    for (state, want) in [
        (State::Off, ("DLSS", false)),
        (State::Waits, ("DLSS + RR waits", false)),
        (State::Makes, ("DLSS + RR", false)),
        (State::Filtered { next: true }, ("DLSS + RR (restart)", true)),
        (State::Filtered { next: false }, ("DLSS + RR (filtered)", true)),
        (State::Not("ray tracing is off".into()), ("DLSS, no RR", true)),
    ] {
        assert_eq!(line(state, dlss), (want.0.to_owned(), want.1));
    }
    assert_eq!(line(State::Not("DLSS is not the upscaler".into()), None), ("Title's own, no RR".to_owned(), true));
    // Which FSR it is, where AMD's library says so.
    let fsr = Some(("FSR", [1704, 960]));
    assert_eq!(line(State::Off, fsr).0, "FSR");
    facts.made.fsr = Some("4.1.2".into());
    let rows = facts.glance(&Look::default()).rows;
    assert!(values(&rows).contains(&("Upscaler", "FSR 4.1.2")), "{rows:?}");
}

#[test]
fn a_picture_larger_than_the_window_has_both_sizes() {
    let mut facts = facts();
    let line = |facts: &Facts, of: &str| values(&facts.stats(&Look::default()).rows).iter().find(|(label, _)| *label == of).map(|(_, v)| (*v).to_owned());
    assert_eq!(line(&facts, "Window"), None);
    facts.size = [1920, 1080];
    assert_eq!([line(&facts, "Output"), line(&facts, "Window")], [Some("2560×1440  HDR".into()), Some("1920×1080".into())]);
}

#[test]
fn generated_pictures_have_a_line_while_there_are_any() {
    let mut facts = facts();
    let line = |facts: &Facts| values(&facts.stats(&Look::default()).rows).iter().find(|(label, _)| *label == "With frame gen").map(|(_, v)| (*v).to_owned());
    assert_eq!(line(&facts), None);
    facts.numbers.shown = Some(118);
    assert_eq!(line(&facts), Some("118 FPS".into()));
}

#[test]
fn what_is_less_than_it_should_be_has_a_line() {
    let mut facts = facts();
    let line = |facts: &Facts, of: &str| values(&facts.stats(&Look::default()).rows).iter().find(|(label, _)| *label == of).map(|(_, v)| (*v).to_owned());
    assert_eq!([line(&facts, "Frame gen"), line(&facts, "PCIe lanes")], [None, None]);
    (facts.numbers.less, facts.lanes) = (Some([3, 2]), Some(2));
    assert_eq!([line(&facts, "Frame gen"), line(&facts, "PCIe lanes")], [Some("2x / 3x".into()), Some("x2".into())]);
}

#[test]
fn reflex_that_rests_for_xess_is_not_called_off() {
    let mut facts = facts();
    facts.made.reflex = render::reflex::RESTING;
    assert!(values(&facts.stats(&Look::default()).rows).contains(&("Reflex", "Rests (XeSS)")));
}

#[test]
fn only_what_is_known_has_a_line() {
    let look = Look::default();
    let all = facts().stats(&look);
    let said = values(&all.rows);
    for want in [
        ("Scene", "1704×960"),
        ("Output", "2560×1440  HDR"),
        ("Upscaler", "DLSS"),
        ("Reflex", "On"),
        ("Console", "Series X"),
        ("Draws", "5312"),
        ("Waits for GPU", "5.2 ms"),
        ("Reflex waits", "37.4 ms"),
        ("VRAM", "8.6/11.0 GB"),
        ("Shaders", "12 queued"),
    ] {
        assert!(said.contains(&want), "{want:?}: {said:?}");
    }
    assert!(!said.iter().any(|(name, _)| ["Frame gen", "This panel"].contains(name)), "{said:?}");
    let below = values(&all.below);
    assert_eq!(below[..2], [("Held up, all threads", "7.5 ms"), ("Waits for GPU", "5.2 ms")]);
    assert!(below.contains(&("Files' textures", "4.10 GB")) && below.contains(&("Named by no pool", "0.60 GB")), "{below:?}");
    // Before there is a frame or a card there is little to say, and nothing is divided by nought.
    let none = Facts::default().stats(&look);
    assert_eq!(values(&none.rows)[..3], [("FPS", "-"), ("Frame", "-"), ("Longest", "-")]);
    assert!(none.below.is_empty() && !values(&none.rows).iter().any(|v| ["VRAM", "Draws", "CPU PC"].contains(&v.0)));
    assert!(none.rows.windows(2).all(|two| two != [Row::Divider, Row::Divider]));
}

/// Textures that only stay while there is room fill a large card. That is no lack of memory, and the panel says what it is.
#[test]
fn a_card_filled_with_what_stays_for_later_is_not_called_full() {
    let gb = |n: f64| (n * f64::from(1 << 30)) as u64;
    let row = |later: f64| {
        let mut f = facts();
        f.card = Some([[gb(10.4), gb(11.0)], [0, gb(8.0)]]);
        f.kept.later = gb(later);
        let said = f.stats(&Look::default());
        let colour = said.rows.iter().find_map(|r| match r {
            Row::Metric { label: "VRAM", colour, .. } => Some(*colour),
            _ => None,
        });
        (colour.unwrap(), values(&said.below).iter().any(|v| *v == ("Kept for later", "2.00 GB")))
    };
    assert_eq!(row(2.0), (theme::TEXT_MAIN, true));
    assert_eq!(row(0.0), (theme::ERROR, false));
}

/// What the engine draws and what is generated on top of it are told apart, and the last frames' times are a line while there are graphs.
#[test]
fn the_frames_have_their_line_and_the_generated_ones_their_colour() {
    let mut facts = facts();
    facts.numbers.shown = Some(118);
    let rows = facts.stats(&Look::default()).rows;
    let colour = |of: &str| rows.iter().find_map(|r| if let Row::Metric { label, colour, .. } = r { (*label == of).then_some(*colour) } else { None });
    assert_eq!([colour("FPS"), colour("With frame gen")], [Some(theme::TEXT_MAIN), Some(theme::ACCENT)]);
    // The line follows how long a frame takes, with as many frames as the figures keep.
    assert!(matches!(&rows[..3], [Row::Metric { label: "FPS", bold: true, .. }, Row::Metric { label: "Frame", .. }, Row::Trace(frames)] if frames.len() == stats::FRAMES));
    let mut look = Look::default();
    assert!(look.set("stats_graphs", "0"));
    assert!(!facts.stats(&look).rows.iter().any(|r| matches!(r, Row::Trace(_))));
    assert!(!Facts::default().stats(&Look::default()).rows.iter().any(|r| matches!(r, Row::Trace(_))), "and none before the first frame");
    // The parts of a bar have no colours of their own: each line below has the tone of its part in the bar, the first the lightest.
    let below = facts.stats(&Look::default()).below;
    let Some(Row::Bar { pieces, .. }) = below.first() else { panic!("{below:?}") };
    let marks: Vec<_> = below.iter().filter_map(|r| if let Row::Part { label, colour, .. } = r { Some((*label, *colour)) } else { None }).collect();
    assert_eq!(marks[0], ("Waits for GPU", pieces[0].colour));
    assert_eq!(pieces[0].colour, theme::ACCENT);
    // (What is too small for a place of its own has the tone of the small ones together.)
    assert_eq!(marks.iter().find(|m| m.0 == "Pages").map(|m| m.1), Some(theme::TEXT_THIRD));
}

#[test]
fn what_is_counted_is_said_for_each_frame() {
    let before = Counted { frames: 100, draws: 1000, ..Default::default() };
    let mut now = Counted { frames: 110, draws: 51_000, late: 20, ..Default::default() };
    now.held[On::Mapping as usize] = 30_000_000;
    now.held[On::Heaps as usize] = 10_000_000;
    let each = Each::between(&before, &now).unwrap();
    assert_eq!((each.draws, each.late), (5000.0, 2.0));
    assert_eq!((each.held[On::Mapping as usize], each.held[On::Heaps as usize]), (2000.0, 1000.0), "microseconds, and none of them twice");
    assert_eq!(Each::between(&now, &now), None);
}

#[test]
fn what_says_the_same_is_not_painted_again() {
    let mut overlay = Overlay::default();
    let mut paint = |says: &Says, picture, scale, right| overlay.painted(says.clone(), Look::default(), picture, scale, right).unwrap();
    let all = Says::All(facts().stats(&Look::default()));
    let first = paint(&all, [2560, 1440], 1.0, false);
    assert!(Arc::ptr_eq(&first, &paint(&all, [2560, 1440], 1.0, false)));
    assert_eq!(first.at, [22, 22]);
    let right = paint(&all, [2560, 1440], 1.0, true);
    assert_eq!(right.at, [2560 - 22 - right.size[0], 22]);
    // However small the picture and however large the player wants it, it lies in it.
    for picture in [[1280, 720], [3840, 2160], [640, 360]] {
        let pane = paint(&all, picture, 2.5, true);
        assert!((0..2).all(|i| pane.at[i] + pane.size[i] <= picture[i]), "{picture:?}: {:?} at {:?}", pane.size, pane.at);
    }
    let little = Says::Little(Said::of(Some(16.7), None, None, true));
    assert!(paint(&little, [2560, 1440], 1.0, false).size[1] < 60);
    // Every size begins at the same place.
    let medium = paint(&Says::Medium(facts().glance(&Look::default())), [2560, 1440], 1.0, false);
    assert_eq!(medium.at, first.at);
    assert!(medium.size[0] >= first.size[0] && medium.size[1] < first.size[1]);
}

/// This PC and nothing drawn: every question has an answer or none, and the panel is there.
#[test]
fn it_is_there_before_the_first_frame() {
    let (mut overlay, now) = (Overlay::default(), Instant::now());
    let numbers = Figures::of_frames(&[]);
    for (i, how) in [ALL, MEDIUM, SMALL].into_iter().enumerate() {
        assert!(overlay.pane(&numbers, how, [1920, 1080], now + EVERY * i as u32).is_some());
    }
    assert_eq!(overlay.graphs[0].len(), 2);
}

/// How long painting takes (microseconds, the middle one of nine), said with `--nocapture`: the whole panel, the one line and the frame rate's
/// box, for a picture 1080 lines high and one of 2160. Painting happens twice a second at most, and only when the figures changed.
#[test]
fn what_painting_costs() {
    fn middle(mut paint: impl FnMut()) -> u128 {
        paint();
        let mut took: Vec<u128> = (0..9)
            .map(|_| {
                let began = Instant::now();
                paint();
                began.elapsed().as_micros()
            })
            .collect();
        took.sort_unstable();
        took[took.len() / 2]
    }
    let mut facts = facts();
    facts.numbers.shown = Some(118);
    let all = Says::All(facts.stats(&Look::default()));
    let little = Says::Little(Said::of(facts.numbers.frame, facts.numbers.slow.map(|s| s[0]), Some(118), true));
    let mut overlay = Overlay::default();
    for picture in [[1920, 1080], [3840, 2160]] {
        for (name, says) in [("all", &all), ("one line", &little)] {
            let us = middle(|| {
                overlay.before = None;
                overlay.painted(says.clone(), Look::default(), picture, 1.0, false).unwrap();
            });
            println!("painting {name} at {}: {us} us", picture[1]);
        }
        let us = middle(|| _ = line::Line::default().pane(Some(16.9), Some(118), picture).unwrap());
        println!("painting the frame rate at {}: {us} us", picture[1]);
    }
}

/// A picture that stands for the game, to judge the glass over: a bright day, or a night with lights; both with something on them to see.
fn game([w, h]: [u32; 2], light: bool) -> Vec<u8> {
    let mut texels = Vec::with_capacity((3 * w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let (down, stripe, block) = (y as f32 / h.max(1) as f32, (x + y) / 48 % 2 == 0, x / 96 % 3 == 1 && y / 64 % 2 == 1);
            let colour = match (light, block, stripe) {
                (true, true, _) => [60.0, 84.0, 70.0],
                (true, false, stripe) => [0, 1, 2].map(|c| [196.0, 218.0, 242.0][c] + ([238.0, 226.0, 198.0][c] - [196.0, 218.0, 242.0][c]) * down - if stripe { 14.0 } else { 0.0 }),
                (false, true, _) => [250.0, 214.0, 150.0],
                (false, false, stripe) => [0, 1, 2].map(|c| [6.0, 8.0, 14.0][c] + ([30.0, 24.0, 40.0][c] - [6.0, 8.0, 14.0][c]) * down + if stripe { 9.0 } else { 0.0 }),
            };
            texels.extend(colour.map(|c| c as u8));
        }
    }
    texels
}

/// Panels one below the other as the card lays them over the game, on a bright picture and beside it on a dark one: a file to look at.
fn shot(folder: &std::path::Path, name: &str, panes: &[Arc<Pane>]) {
    const ROOM: u32 = 28;
    let wide = panes.iter().map(|p| p.size[0]).max().unwrap_or(1) + 2 * ROOM;
    let size = [2 * wide, panes.iter().map(|p| p.size[1] + ROOM).sum::<u32>() + ROOM];
    let mut picture: Vec<u8> = game([wide, size[1]], true).chunks_exact(3 * wide as usize).zip(game([wide, size[1]], false).chunks_exact(3 * wide as usize)).flat_map(|(a, b)| [a, b].concat()).collect();
    for half in 0..2 {
        let mut top = ROOM;
        for pane in panes {
            for (i, &t) in pane.texels.iter().enumerate() {
                let at = (top + i as u32 / pane.size[0]) * size[0] + half * wide + ROOM + i as u32 % pane.size[0];
                let under = &mut picture[3 * at as usize..][..3];
                for (c, shift) in under.iter_mut().zip([16, 8, 0]) {
                    *c = (u32::from(*c) * (255 - (t >> 24)) / 255 + (t >> shift & 255)).min(255) as u8;
                }
            }
            top += pane.size[1] + ROOM;
        }
    }
    std::fs::write(folder.join(format!("{name}.png")), render::pictures::png(size, &picture)).unwrap();
}

/// Every panel in every state worth a look, for pictures 720, 1080, 1440 and 2160 lines high, into the folder `PANELS_TEST_PICTURES` names.
/// Without that it does nothing. (No switch of the engine's: only this test reads it.)
#[test]
fn pictures_for_a_look() {
    let Some(folder) = std::env::var_os("PANELS_TEST_PICTURES").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let gb = |n: f64| (n * f64::from(1 << 30)) as u64;
    // A game with generated pictures in which much is wrong at once.
    let mut troubled = facts();
    troubled.numbers.shown = Some(118);
    troubled.numbers.waiting = 41;
    troubled.each.as_mut().unwrap().late = 3.0;
    troubled.each.as_mut().unwrap().held[On::Programs as usize] = 31_000.0;
    troubled.card = Some([[gb(10.7), gb(11.0)], [gb(0.7), gb(15.6)]]);
    troubled.kept.files = gb(6.0);
    troubled.memory.as_mut().unwrap().free = gb(2.1);
    troubled.warm = Some(("87 °C".into(), temps::Heat::Hot));
    troubled.made.reconstruction = State::Filtered { next: false };
    let mut every = Look::default();
    assert!(every.set("stats_gpu_temp", "1") && every.set("stats_cost", "1"));
    let mut through = Look::default();
    assert!(through.set("stats_see", "50"));
    let n = facts().numbers;
    let little = |shown, detail| Says::Little(Said::of(n.frame, n.slow.map(|s| s[0]), shown, detail));
    let mut overlay = Overlay::default();
    for picture in [[1280, 720], [1920, 1080], [2560, 1440], [3840, 2160]] {
        let mut paint = |says: Says, look: &Look| overlay.painted(says, look.clone(), picture, 1.0, false).unwrap();
        let rate = |shown| line::Line::default().pane(Some(16.9), shown, picture).unwrap();
        let mut thin = Look::default();
        thin.opacity = 0.0;
        let mut solid = Look::default();
        solid.opacity = 1.0;
        // (As Chinese has it: letters that Inter has not, on the same line as the figures.)
        let far = [("帧率：", "59.2"), ("输出：", "118")].map(|(name, number)| (name.to_string(), number.to_string()));
        let (size, texels) = line::paint(&far, draw::scale_for(picture[1])).unwrap();
        let small = [
            rate(None),
            rate(Some(118)),
            Arc::new(Pane { at: [0, 0], size, texels }),
            paint(little(None, true), &Look::default()),
            paint(little(Some(118), true), &Look::default()),
            paint(little(None, false), &Look::default()),
            paint(little(Some(118), true), &solid),
            paint(little(Some(118), true), &thin),
        ];
        shot(&folder, &format!("small-{}", picture[1]), &small);
        shot(&folder, &format!("medium-{}", picture[1]), &[paint(Says::Medium(facts().glance(&Look::default())), &Look::default()), paint(Says::Medium(troubled.glance(&every)), &every)]);
        shot(&folder, &format!("full-{}", picture[1]), &[paint(Says::All(facts().stats(&Look::default())), &Look::default())]);
        shot(&folder, &format!("full-fg-alerts-{}", picture[1]), &[paint(Says::All(troubled.stats(&every)), &every)]);
        shot(&folder, &format!("full-see-{}", picture[1]), &[paint(Says::All(troubled.stats(&through)), &through)]);
        if picture[1] == 1080 {
            for tag in ["es", "de", "pt-BR"] {
                fruki_core::i18n::set_language(Some(tag));
                shot(&folder, &format!("full-fg-alerts-{tag}-1080"), &[Overlay::default().painted(Says::All(troubled.stats(&every)), every.clone(), picture, 1.0, false).unwrap()]);
            }
            fruki_core::i18n::set_language(Some("en"));
        }
    }
}

/// Every size over a picture, as files to look at: in the folder `pictures` of the folder that was built in.
#[test]
fn pictures_of_every_size() {
    let folder = std::env::current_exe().unwrap().ancestors().nth(3).unwrap().join("pictures");
    std::fs::create_dir_all(&folder).unwrap();
    let mut overlay = Overlay::default();
    let n = facts().numbers;
    let little = Says::Little(Said::of(n.frame, n.slow.map(|s| s[0]), None, true));
    for (name, says) in [("small", little), ("medium", Says::Medium(facts().glance(&Look::default()))), ("full", Says::All(facts().stats(&Look::default())))] {
        for picture in [[1920, 1080], [2560, 1440], [3840, 2160]] {
            let pane = overlay.painted(says.clone(), Look::default(), picture, 1.0, false).unwrap();
            // (Of the picture only the corner.)
            let size = [0, 1].map(|i| (pane.at[i] * 2 + pane.size[i]).min(picture[i]));
            let mut texels: Vec<u8> = (0..size[0] * size[1]).flat_map(|i| [70 + (i % size[0] * 120 / size[0]) as u8, 110, 90 + (i / size[0] * 100 / size[1]) as u8]).collect();
            for (i, &t) in pane.texels.iter().enumerate() {
                let at = (pane.at[1] + i as u32 / pane.size[0]) * size[0] + pane.at[0] + i as u32 % pane.size[0];
                let under = &mut texels[3 * at as usize..][..3];
                for (c, shift) in under.iter_mut().zip([16, 8, 0]) {
                    *c = (u32::from(*c) * (255 - (t >> 24)) / 255 + (t >> shift & 255)).min(255) as u8;
                }
            }
            std::fs::write(folder.join(format!("{name}-{}.png", picture[1])), render::pictures::png(size, &texels)).unwrap();
        }
    }
}
